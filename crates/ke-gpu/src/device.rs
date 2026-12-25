use std::ffi::{CString, c_void};
use std::os::windows::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

use windows::Win32::Graphics::Direct3D::D3D_FEATURE_LEVEL_12_2;
use windows::Win32::Graphics::Direct3D12::*;
use windows::Win32::Graphics::Dxgi::*;
use windows::Win32::System::LibraryLoader::LoadLibraryW;
use windows::core::{Interface, PCSTR, PCWSTR};

use crate::command::ListPool;
use crate::descriptor::Descriptors;
use crate::error::Context;
use crate::memory::{Allocation, Memory};
use crate::pipeline_cache::{self, PipelineCache};
use crate::queue::{Queue, QueueKind, SyncPoint};
use crate::{CommandList, GpuError, Result};

/// Version of the Direct3D runtime that ships beside the program.
const AGILITY_VERSION: u32 = 621;

/// Compiled from `hlsl/root.hlsli`; every shader and pipeline uses it.
const ROOT_SIGNATURE: &[u8] = include_bytes!(concat!(env!("OUT_DIR"), "/root.rootsig"));

/// Which graphics adapter to open.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum AdapterChoice {
    /// The fastest card that meets the requirements.
    Fastest,
    /// The software adapter, for tests: the one in this `d3d10warp.dll`, or the one of the Windows install, which may be
    /// too old to meet the requirements.
    Software(Option<PathBuf>),
}

/// How much checking the runtime does on every call.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Validation {
    /// None.
    Off,
    /// The debug layer checks each call.
    Calls,
    /// The debug layer also instruments shaders and checks what the GPU does. Very slow.
    CallsAndShaders,
}

/// What to open and how.
#[derive(Clone, Debug)]
pub struct DeviceDesc {
    /// The adapter.
    pub adapter: AdapterChoice,
    /// The checks.
    pub validation: Validation,
    /// File that keeps compiled pipelines between runs.
    pub pipeline_cache: Option<PathBuf>,
    /// Folder with the Agility SDK's `D3D12Core.dll`. Without it the runtime of the Windows install is used.
    pub agility: Option<PathBuf>,
}

/// What the adapter can do beyond the required minimum.
#[derive(Clone, Debug)]
pub struct Caps {
    /// The adapter's name.
    pub adapter: String,
    /// The CPU can write video memory directly (resizable BAR).
    pub gpu_upload_heap: bool,
    /// Tile size in pixels of a shading rate image.
    pub shading_rate_tile: u32,
    /// Video memory of the adapter in bytes.
    pub video_memory: u64,
}

/// A message of the debug layer.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Message {
    /// Corruption, an error or a warning; not mere information.
    pub is_problem: bool,
    /// The layer's text.
    pub text: String,
}

/// An open graphics adapter. Clones share it.
#[derive(Clone)]
pub struct Device(pub(crate) Arc<Shared>);

// Recording, uploads and resource creation happen on many threads.
const _: () = {
    const fn shared_between_threads<T: Send + Sync>() {}
    shared_between_threads::<Device>();
};

/// Messages arrive on whichever thread makes the call.
#[derive(Default)]
struct MessageSink(Mutex<Vec<Message>>);

pub(crate) struct Shared {
    pub(crate) raw: ID3D12Device10,
    pub(crate) dxgi: IDXGIFactory7,
    pub(crate) root_signature: ID3D12RootSignature,
    pub(crate) descriptors: Descriptors,
    pub(crate) memory: Mutex<Memory>,
    pub(crate) lists: ListPool,
    pub(crate) pipelines: Option<PipelineCache>,
    queues: [Queue; 3],
    caps: Caps,
    trash: Mutex<Trash>,
    messages: Option<(ID3D12InfoQueue1, u32, Arc<MessageSink>)>,
}

/// GPU objects that were dropped by the program while the GPU may still use them.
#[derive(Default)]
struct Trash {
    /// Dropped since the last [`Device::end_frame`].
    fresh: Vec<Dropped>,
    /// Waiting for the queues to pass these values.
    waiting: Vec<([u64; 3], Vec<Dropped>)>,
}

/// One dropped GPU object with everything it occupied.
pub(crate) struct Dropped {
    pub(crate) object: ID3D12Pageable,
    pub(crate) allocation: Option<Allocation>,
    pub(crate) views: Vec<u32>,
    pub(crate) targets: Vec<u32>,
    pub(crate) depths: Vec<u32>,
}

impl std::fmt::Debug for Device {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_tuple("Device").field(&self.0.caps.adapter).finish()
    }
}

impl Device {
    /// Opens an adapter.
    ///
    /// # Errors
    ///
    /// Fails when no adapter supports feature level 12_2 with mesh shaders, sampler feedback, enhanced barriers and
    /// direct descriptor heap indexing, or when the runtime cannot be loaded.
    pub fn new(desc: &DeviceDesc) -> Result<Self> {
        // SAFETY: plain creation call; the result owns its reference.
        let dxgi: IDXGIFactory7 =
            unsafe { CreateDXGIFactory2(DXGI_CREATE_FACTORY_FLAGS(0)) }.during("CreateDXGIFactory2")?;
        let runtime = Runtime::load(desc.agility.as_deref(), desc.validation)?;
        let (raw, adapter) = runtime.open(&dxgi, &desc.adapter)?;
        let caps = read_caps(&raw, &adapter)?;
        let pipelines = match &desc.pipeline_cache {
            Some(path) if pipeline_cache::is_supported(&raw) => Some(PipelineCache::open(&raw, path.clone())?),
            Some(_) | None => None,
        };
        let messages = match desc.validation {
            Validation::Off => None,
            Validation::Calls | Validation::CallsAndShaders => listen(&raw)?,
        };
        // SAFETY: the blob is a serialized root signature made at build time.
        let root_signature =
            unsafe { raw.CreateRootSignature(0, ROOT_SIGNATURE) }.during("ID3D12Device::CreateRootSignature")?;
        let queues = [
            Queue::new(&raw, QueueKind::Direct)?,
            Queue::new(&raw, QueueKind::Compute)?,
            Queue::new(&raw, QueueKind::Copy)?,
        ];
        tracing::info!(adapter = %caps.adapter, gpu_upload_heap = caps.gpu_upload_heap, "opened graphics adapter");
        Ok(Self(Arc::new(Shared {
            descriptors: Descriptors::new(&raw)?,
            memory: Mutex::new(Memory::default()),
            lists: ListPool::default(),
            pipelines,
            raw,
            dxgi,
            root_signature,
            queues,
            caps,
            trash: Mutex::default(),
            messages,
        })))
    }

    /// What the adapter can do.
    pub fn caps(&self) -> &Caps {
        &self.0.caps
    }

    /// One of the three queues.
    pub fn queue(&self, kind: QueueKind) -> &Queue {
        &self.0.queues[kind as usize]
    }

    /// Starts recording commands for a queue of the given kind.
    ///
    /// # Errors
    ///
    /// Fails when the device was removed or memory ran out.
    pub fn command_list(&self, kind: QueueKind) -> Result<CommandList> {
        CommandList::begin(self, kind)
    }

    /// Blocks until the GPU has passed `point`.
    ///
    /// # Errors
    ///
    /// Fails when the device was removed.
    pub fn wait(&self, point: SyncPoint) -> Result<()> {
        self.queue(point.queue).block_until(point.value)?;
        self.check()
    }

    /// Blocks until the GPU has finished everything submitted so far.
    ///
    /// # Errors
    ///
    /// Fails when the device was removed.
    pub fn wait_idle(&self) -> Result<()> {
        for queue in &self.0.queues {
            queue.block_until(queue.submitted())?;
        }
        self.check()
    }

    /// Marks the end of a frame, after its work was submitted.
    ///
    /// Resources dropped during the frame are freed once the GPU has passed this point, so a resource may be dropped as
    /// soon as the commands that use it are recorded, as long as they are submitted before the next call.
    pub fn end_frame(&self) {
        let submitted = std::array::from_fn(|i| self.0.queues[i].submitted());
        let completed: [u64; 3] = std::array::from_fn(|i| self.0.queues[i].completed());
        let done: Vec<Dropped> = {
            let mut trash = self.0.trash.lock().expect("trash lock is never poisoned");
            if !trash.fresh.is_empty() {
                let fresh = std::mem::take(&mut trash.fresh);
                trash.waiting.push((submitted, fresh));
            }
            let passed = |stamp: &[u64; 3]| stamp.iter().zip(&completed).all(|(want, have)| have >= want);
            trash.waiting.extract_if(.., |(stamp, _)| passed(stamp)).flat_map(|(_, dropped)| dropped).collect()
        };
        self.0.free(done);
        self.0.lists.collect(&completed);
    }

    /// Writes pipelines compiled since the last call to the cache file, if there is one.
    ///
    /// # Errors
    ///
    /// Fails when the file can't be written.
    pub fn save_pipelines(&self) -> Result<()> {
        self.0.pipelines.as_ref().map_or(Ok(()), PipelineCache::save)
    }

    /// Messages of the debug layer since the last call. Empty without [`Validation`].
    pub fn take_messages(&self) -> Vec<Message> {
        match &self.0.messages {
            Some((_, _, sink)) => std::mem::take(&mut *sink.0.lock().expect("message lock is never poisoned")),
            None => Vec::new(),
        }
    }

    /// Reports a removed device, with the driver's reason.
    ///
    /// # Errors
    ///
    /// Fails when the device was removed.
    pub fn check(&self) -> Result<()> {
        // SAFETY: a query without arguments.
        unsafe { self.0.raw.GetDeviceRemovedReason() }
            .map_err(|reason| GpuError::DeviceRemoved { during: "waiting for the GPU", reason })
    }

    pub(crate) fn discard(&self, dropped: Dropped) {
        self.0.trash.lock().expect("trash lock is never poisoned").fresh.push(dropped);
    }
}

impl Shared {
    fn free(&self, dropped: Vec<Dropped>) {
        if dropped.is_empty() {
            return;
        }
        let mut memory = self.memory.lock().expect("memory lock is never poisoned");
        for item in dropped {
            self.descriptors.release(&item);
            drop(item.object);
            if let Some(allocation) = item.allocation {
                memory.release(allocation);
            }
        }
    }
}

impl Drop for Shared {
    fn drop(&mut self) {
        for queue in &self.queues {
            if let Err(error) = queue.block_until(queue.submitted()) {
                tracing::error!(%error, "waiting for the GPU at shutdown");
            }
        }
        let trash = std::mem::take(self.trash.get_mut().expect("trash lock is never poisoned"));
        self.free(trash.fresh);
        self.free(trash.waiting.into_iter().flat_map(|(_, dropped)| dropped).collect());
        if let Some((queue, cookie, _)) = &self.messages {
            // SAFETY: the cookie came from registering on this queue. After this the layer no longer holds the sink.
            if let Err(error) = unsafe { queue.UnregisterMessageCallback(*cookie) } {
                tracing::error!(%error, "unregistering the message callback");
            }
        }
    }
}

/// The Direct3D runtime: the one in the Agility folder, or the Windows one.
struct Runtime(Option<ID3D12DeviceFactory>);

impl Runtime {
    fn load(agility: Option<&Path>, validation: Validation) -> Result<Self> {
        let factory = agility.map(Self::factory).transpose()?;
        if validation != Validation::Off {
            let debug: ID3D12Debug1 = match &factory {
                // SAFETY: the class id names the debug interface that is asked for.
                Some(factory) => unsafe { factory.GetConfigurationInterface(&CLSID_D3D12Debug) }
                    .during("ID3D12DeviceFactory::GetConfigurationInterface")?,
                None => {
                    let mut debug = None;
                    // SAFETY: `debug` receives an owned interface or stays empty.
                    unsafe { D3D12GetDebugInterface(&mut debug) }.during("D3D12GetDebugInterface")?;
                    debug.ok_or(GpuError::Unsupported("the Direct3D debug layer"))?
                }
            };
            // SAFETY: both calls only set switches, before any device exists.
            unsafe {
                debug.EnableDebugLayer();
                debug.SetEnableGPUBasedValidation(validation == Validation::CallsAndShaders);
            }
        }
        Ok(Self(factory))
    }

    fn factory(folder: &Path) -> Result<ID3D12DeviceFactory> {
        let mut configuration: Option<ID3D12SDKConfiguration1> = None;
        // SAFETY: the class id names the interface that is asked for; the result owns its reference.
        unsafe { D3D12GetInterface(&CLSID_D3D12SDKConfiguration, &mut configuration) }
            .during("D3D12GetInterface(SDKConfiguration)")?;
        let configuration = configuration.ok_or(GpuError::Unsupported("a loadable Direct3D runtime"))?;
        let mut path = folder.to_string_lossy().into_owned();
        if !path.ends_with(['\\', '/']) {
            path.push('\\');
        }
        let path = CString::new(path).map_err(|_| GpuError::Unsupported("a Direct3D runtime folder with that name"))?;
        // SAFETY: `path` is a terminated string that lives until the call returns.
        unsafe { configuration.CreateDeviceFactory(AGILITY_VERSION, PCSTR(path.as_ptr().cast())) }
            .during("ID3D12SDKConfiguration1::CreateDeviceFactory")
    }

    /// Opens the first adapter that meets the requirements.
    fn open(&self, dxgi: &IDXGIFactory7, choice: &AdapterChoice) -> Result<(ID3D12Device10, IDXGIAdapter4)> {
        let mut refused = Vec::new();
        for adapter in candidates(dxgi, choice)? {
            match self.create(&adapter).and_then(|device| require_features(&device).map(|()| device)) {
                Ok(device) => return Ok((device, adapter)),
                Err(error) => refused.push(format!("{}: {error}", name_of(&adapter))),
            }
        }
        Err(GpuError::NoAdapter(if refused.is_empty() { "none found".into() } else { refused.join("; ") }))
    }

    fn create(&self, adapter: &IDXGIAdapter4) -> Result<ID3D12Device10> {
        let mut device = None;
        // SAFETY: `device` receives an owned interface or stays empty.
        let made = unsafe {
            match &self.0 {
                Some(factory) => factory.CreateDevice(adapter, D3D_FEATURE_LEVEL_12_2, &mut device),
                None => D3D12CreateDevice(adapter, D3D_FEATURE_LEVEL_12_2, &mut device),
            }
        };
        made.during("D3D12CreateDevice")?;
        device.ok_or(GpuError::Unsupported("a Direct3D 12 device"))
    }
}

/// The adapters to try, best first.
fn candidates(dxgi: &IDXGIFactory7, choice: &AdapterChoice) -> Result<Vec<IDXGIAdapter4>> {
    match choice {
        AdapterChoice::Software(library) => {
            library.as_deref().map(preload).transpose()?;
            // SAFETY: plain query; the result owns its reference.
            unsafe { dxgi.EnumWarpAdapter() }.during("IDXGIFactory4::EnumWarpAdapter").map(|adapter| vec![adapter])
        }
        AdapterChoice::Fastest => Ok((0..)
            // SAFETY: as above. The list ends with an error.
            .map_while(|i| unsafe { dxgi.EnumAdapterByGpuPreference(i, DXGI_GPU_PREFERENCE_HIGH_PERFORMANCE) }.ok())
            .collect()),
    }
}

/// Loads a library by its full path. Windows then hands out the same one when DXGI asks for that file name.
fn preload(library: &Path) -> Result<()> {
    let wide: Vec<u16> = library.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: `wide` is terminated and lives for the call. The library stays loaded until the process ends.
    unsafe { LoadLibraryW(PCWSTR(wide.as_ptr())) }.during("LoadLibraryW").map(|_| ())
}

/// Reads one feature struct; `None` when the runtime or driver doesn't know it.
fn feature<T: Default>(device: &ID3D12Device10, which: D3D12_FEATURE, mut data: T) -> Option<T> {
    // SAFETY: every caller pairs `which` with the struct documented for it, and the size is that struct's size.
    unsafe { device.CheckFeatureSupport(which, (&raw mut data).cast::<c_void>(), size_of::<T>() as u32) }
        .is_ok()
        .then_some(data)
}

fn require_features(device: &ID3D12Device10) -> Result<()> {
    let model = D3D12_FEATURE_DATA_SHADER_MODEL { HighestShaderModel: D3D_SHADER_MODEL_6_6 };
    let model = feature(device, D3D12_FEATURE_SHADER_MODEL, model).map(|data| data.HighestShaderModel.0);
    let options = feature(device, D3D12_FEATURE_D3D12_OPTIONS, D3D12_FEATURE_DATA_D3D12_OPTIONS::default());
    let options6 = feature(device, D3D12_FEATURE_D3D12_OPTIONS6, D3D12_FEATURE_DATA_D3D12_OPTIONS6::default());
    let options7 = feature(device, D3D12_FEATURE_D3D12_OPTIONS7, D3D12_FEATURE_DATA_D3D12_OPTIONS7::default());
    let options12 = feature(device, D3D12_FEATURE_D3D12_OPTIONS12, D3D12_FEATURE_DATA_D3D12_OPTIONS12::default());
    let needs = [
        (model.is_some_and(|m| m >= D3D_SHADER_MODEL_6_6.0), "Shader Model 6.6"),
        (
            options.is_some_and(|o| o.ResourceBindingTier.0 >= D3D12_RESOURCE_BINDING_TIER_3.0),
            "resource binding tier 3",
        ),
        (options.is_some_and(|o| o.ResourceHeapTier.0 >= D3D12_RESOURCE_HEAP_TIER_2.0), "resource heap tier 2"),
        (
            options6.is_some_and(|o| o.VariableShadingRateTier.0 >= D3D12_VARIABLE_SHADING_RATE_TIER_2.0),
            "variable rate shading tier 2",
        ),
        (options7.is_some_and(|o| o.MeshShaderTier.0 >= D3D12_MESH_SHADER_TIER_1.0), "mesh shaders"),
        (options7.is_some_and(|o| o.SamplerFeedbackTier.0 >= D3D12_SAMPLER_FEEDBACK_TIER_0_9.0), "sampler feedback"),
        (options12.is_some_and(|o| o.EnhancedBarriersSupported.as_bool()), "enhanced barriers"),
    ];
    match needs.iter().find(|(met, _)| !met) {
        Some((_, name)) => Err(GpuError::Unsupported(name)),
        None => Ok(()),
    }
}

fn read_caps(device: &ID3D12Device10, adapter: &IDXGIAdapter4) -> Result<Caps> {
    // SAFETY: plain query.
    let desc = unsafe { adapter.GetDesc3() }.during("IDXGIAdapter4::GetDesc3")?;
    let options6 = feature(device, D3D12_FEATURE_D3D12_OPTIONS6, D3D12_FEATURE_DATA_D3D12_OPTIONS6::default());
    let options16 = feature(device, D3D12_FEATURE_D3D12_OPTIONS16, D3D12_FEATURE_DATA_D3D12_OPTIONS16::default());
    Ok(Caps {
        adapter: name_of(adapter),
        gpu_upload_heap: options16.is_some_and(|o| o.GPUUploadHeapSupported.as_bool()),
        shading_rate_tile: options6.map_or(0, |o| o.ShadingRateImageTileSize),
        video_memory: desc.DedicatedVideoMemory as u64,
    })
}

fn name_of(adapter: &IDXGIAdapter4) -> String {
    // SAFETY: plain query.
    match unsafe { adapter.GetDesc3() } {
        Ok(desc) => String::from_utf16_lossy(&desc.Description).trim_end_matches('\0').to_owned(),
        Err(_) => "unknown adapter".into(),
    }
}

type Listener = Option<(ID3D12InfoQueue1, u32, Arc<MessageSink>)>;

fn listen(device: &ID3D12Device10) -> Result<Listener> {
    let Ok(queue) = device.cast::<ID3D12InfoQueue1>() else {
        tracing::warn!("the debug layer is on, but this runtime can't report its messages");
        return Ok(None);
    };
    let sink = Arc::new(MessageSink::default());
    let mut cookie = 0;
    // SAFETY: the callback only uses the context as the `MessageSink` it points to. `Shared` keeps the sink alive until
    // it has unregistered the callback.
    unsafe {
        queue.RegisterMessageCallback(
            Some(on_message),
            D3D12_MESSAGE_CALLBACK_FLAG_NONE,
            Arc::as_ptr(&sink).cast_mut().cast(),
            &mut cookie,
        )
    }
    .during("ID3D12InfoQueue1::RegisterMessageCallback")?;
    Ok(Some((queue, cookie, sink)))
}

unsafe extern "system" fn on_message(
    _category: D3D12_MESSAGE_CATEGORY,
    severity: D3D12_MESSAGE_SEVERITY,
    _id: D3D12_MESSAGE_ID,
    description: PCSTR,
    context: *mut c_void,
) {
    // SAFETY: `listen` registered a live `MessageSink` as the context.
    let sink = unsafe { &*context.cast::<MessageSink>() };
    // SAFETY: the layer passes a terminated string that lives for this call.
    let text = String::from_utf8_lossy(unsafe { description.as_bytes() }).into_owned();
    let is_problem = severity.0 <= D3D12_MESSAGE_SEVERITY_WARNING.0;
    if is_problem {
        tracing::error!(target: "d3d12", "{text}");
    }
    if let Ok(mut messages) = sink.0.lock() {
        messages.push(Message { is_problem, text });
    }
}
