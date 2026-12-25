use std::collections::HashSet;
use std::fs;
use std::hash::{Hash, Hasher};
use std::path::PathBuf;
use std::sync::Mutex;

use windows::Win32::Graphics::Direct3D12::*;
use windows::core::{HSTRING, Interface};

use crate::error::Context;
use crate::{GpuError, Result};

/// Compiled pipelines on disk. The driver only compiles a pipeline the first time a machine needs it.
///
/// The file belongs to one adapter, driver and Direct3D version; after an update the driver refuses it and the cache
/// starts empty.
pub(crate) struct PipelineCache {
    path: PathBuf,
    state: Mutex<State>,
}

struct State {
    library: ID3D12PipelineLibrary1,
    /// The library reads from these bytes of the file as long as it lives.
    _bytes: Box<[u8]>,
    /// What the library holds. It has no question for that, and treats asking for a missing name as a mistake.
    keys: HashSet<PipelineKey>,
    changed: bool,
}

/// Identifies a pipeline by its shaders and fixed state.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub(crate) struct PipelineKey(u128);

impl PipelineKey {
    pub(crate) fn of(state: &impl Hash, shaders: &[&[u8]]) -> Self {
        let mut hasher = Fnv128::default();
        state.hash(&mut hasher);
        for shader in shaders {
            hasher.write_usize(shader.len());
            hasher.write(shader);
        }
        Self(hasher.0)
    }
}

/// 128-bit FNV-1a: the same key for the same input in every build, which the standard hasher doesn't promise.
struct Fnv128(u128);

impl Default for Fnv128 {
    fn default() -> Self {
        Self(0x6c62_272e_07bb_0142_62b8_2175_6295_c58d)
    }
}

impl Hasher for Fnv128 {
    fn write(&mut self, bytes: &[u8]) {
        for byte in bytes {
            self.0 = (self.0 ^ u128::from(*byte)).wrapping_mul(0x0000_0000_0100_0000_0000_0000_0000_013b);
        }
    }

    fn finish(&self) -> u64 {
        self.0 as u64
    }
}

impl PipelineCache {
    pub(crate) fn open(device: &ID3D12Device10, path: PathBuf) -> Result<Self> {
        let file = fs::read(&path).unwrap_or_default();
        let (keys, stored) = split(&file).unwrap_or_default();
        let stored: Box<[u8]> = stored.into();
        // SAFETY: the bytes move into `State` beside the library and are dropped after it.
        let loaded = unsafe { device.CreatePipelineLibrary(&stored) };
        let (library, bytes, keys) = match loaded {
            Ok(library) => (library, stored, keys),
            Err(error) => {
                ke_log::info!("the pipeline cache is from another driver; starting a new one ({error})");
                // SAFETY: an empty blob asks for an empty library.
                let empty = unsafe { device.CreatePipelineLibrary(&[]) };
                (empty.during("ID3D12Device1::CreatePipelineLibrary")?, Box::default(), HashSet::new())
            }
        };
        Ok(Self { path, state: Mutex::new(State { library, _bytes: bytes, keys, changed: false }) })
    }

    pub(crate) fn load(
        &self,
        key: PipelineKey,
        desc: &D3D12_PIPELINE_STATE_STREAM_DESC,
    ) -> Option<ID3D12PipelineState> {
        let state = self.state.lock().expect("pipeline cache lock is never poisoned");
        if !state.keys.contains(&key) {
            return None;
        }
        // SAFETY: the caller's stream is valid for the call. An error means "compile it after all".
        unsafe { state.library.LoadPipeline(&HSTRING::from(key.name()), desc) }.ok()
    }

    pub(crate) fn store(&self, key: PipelineKey, pipeline: &ID3D12PipelineState) {
        let mut state = self.state.lock().expect("pipeline cache lock is never poisoned");
        // Two threads may have compiled the same pipeline; the library takes each name once.
        if !state.keys.insert(key) {
            return;
        }
        // SAFETY: the pipeline belongs to the library's device.
        match unsafe { state.library.StorePipeline(&HSTRING::from(key.name()), pipeline) } {
            Ok(()) => state.changed = true,
            Err(error) => {
                ke_log::warn!("a pipeline could not be cached: {error}");
                state.keys.remove(&key);
            }
        }
    }

    pub(crate) fn save(&self) -> Result<()> {
        let mut state = self.state.lock().expect("pipeline cache lock is never poisoned");
        if !state.changed {
            return Ok(());
        }
        // SAFETY: the buffer has exactly the size the library asks for.
        let bytes = unsafe {
            let mut bytes = vec![0; state.library.GetSerializedSize()];
            state.library.Serialize(&mut bytes).during("ID3D12PipelineLibrary::Serialize")?;
            bytes
        };
        let bytes = join(&state.keys, &bytes);
        // Written beside the old file and then moved over it, so a crash never leaves half a cache.
        let beside = self.path.with_extension("new");
        fs::write(&beside, bytes)
            .and_then(|()| fs::rename(&beside, &self.path))
            .map_err(|source| GpuError::File { path: self.path.clone(), source })?;
        state.changed = false;
        Ok(())
    }
}

impl PipelineKey {
    fn name(self) -> String {
        format!("{:032x}", self.0)
    }
}

/// First bytes of a cache file; the last one counts format changes.
const MAGIC: [u8; 4] = *b"KEP1";

/// Puts the keys in front of the library: magic, count, 16 bytes per key, library.
fn join(keys: &HashSet<PipelineKey>, library: &[u8]) -> Vec<u8> {
    let mut file = Vec::with_capacity(8 + keys.len() * 16 + library.len());
    file.extend(MAGIC);
    file.extend((keys.len() as u32).to_le_bytes());
    file.extend(keys.iter().flat_map(|key| key.0.to_le_bytes()));
    file.extend(library);
    file
}

/// Takes a file apart again; `None` when it isn't one of ours or is cut short.
fn split(file: &[u8]) -> Option<(HashSet<PipelineKey>, &[u8])> {
    let (count, rest) = file.strip_prefix(&MAGIC)?.split_first_chunk::<4>()?;
    let (names, library) = rest.split_at_checked((u32::from_le_bytes(*count) as usize).checked_mul(16)?)?;
    let (names, _) = names.as_chunks::<16>();
    Some((names.iter().map(|name| PipelineKey(u128::from_le_bytes(*name))).collect(), library))
}

/// Whether the driver can store pipelines at all.
pub(crate) fn is_supported(device: &ID3D12Device10) -> bool {
    let mut data = D3D12_FEATURE_DATA_SHADER_CACHE::default();
    // SAFETY: the struct is the one documented for this feature.
    let asked = unsafe {
        device.CheckFeatureSupport(D3D12_FEATURE_SHADER_CACHE, (&raw mut data).cast(), size_of_val(&data) as u32)
    };
    asked.is_ok()
        && data.SupportFlags.0 & D3D12_SHADER_CACHE_SUPPORT_LIBRARY.0 != 0
        && device.cast::<ID3D12Device1>().is_ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keys_depend_on_state_and_on_every_shader() {
        let key = |state: u32, shaders: &[&[u8]]| PipelineKey::of(&state, shaders);
        assert_eq!(key(1, &[b"ab", b"c"]), key(1, &[b"ab", b"c"]));
        assert_ne!(key(1, &[b"ab", b"c"]), key(2, &[b"ab", b"c"]));
        assert_ne!(key(1, &[b"ab", b"c"]), key(1, &[b"a", b"bc"]), "where one shader ends and the next begins counts");
    }

    #[test]
    fn a_file_comes_apart_as_it_was_put_together() {
        let keys: HashSet<_> = [PipelineKey(1), PipelineKey(u128::MAX)].into();
        let file = join(&keys, b"library");
        assert_eq!(split(&file), Some((keys, &b"library"[..])));
        for cut in 0..8 + 32 {
            assert_eq!(split(&file[..cut]), None, "{cut} bytes are not a whole file");
        }
        assert_eq!(split(b"not a pipeline library"), None);
    }

    #[test]
    fn hash_matches_the_published_test_vector() {
        let mut hasher = Fnv128::default();
        hasher.write(b"foobar");
        assert_eq!(hasher.0, 0x343e_1662_793c_64bf_6f0d_3597_ba44_6f18);
    }
}
