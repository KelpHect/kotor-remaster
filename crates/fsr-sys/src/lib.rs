//! AMD's upscaler FSR for Direct3D 12.
//!
//! AMD offers it only as signed libraries. `cargo xtask fsr` fetches the two that we use, pinned by version and hash. They
//! aren't part of the repository, and without them [`Library::load`] says so and everything else works. README.md has their
//! licence.
//!
//! `ke-gpu` wraps this in an interface without `unsafe`; nobody else should need the crate.

mod raw;

use std::error::Error;
use std::ffi::{CStr, c_void};
use std::fmt;
use std::os::windows::ffi::OsStrExt as _;
use std::path::{Path, PathBuf};
use std::ptr::null_mut;

use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::core::{PCSTR, PCWSTR};

/// Why FSR can't be used.
#[derive(Debug)]
pub enum FsrError {
    /// One of AMD's libraries can't be loaded.
    Library {
        /// Its file.
        path: PathBuf,
        /// The system's error.
        source: windows::core::Error,
    },
    /// The library lacks a function that its header names.
    Function(&'static str),
    /// The library has no version for this graphics card.
    NoVersion,
    /// A call failed. The number is one of `FfxApiReturnCodes`.
    Call {
        /// The function.
        name: &'static str,
        /// What it returned.
        code: u32,
    },
}

impl fmt::Display for FsrError {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Library { path, source } => write!(f, "{} can't be loaded: {source}", path.display()),
            Self::Function(name) => write!(f, "AMD's library has no function {name}"),
            Self::NoVersion => write!(f, "FSR has no version for this graphics card"),
            Self::Call { name, code } => write!(f, "{name} failed with code {code}"),
        }
    }
}

impl Error for FsrError {
    fn source(&self) -> Option<&(dyn Error + 'static)> {
        match self {
            Self::Library { source, .. } => Some(source),
            Self::Function(_) | Self::NoVersion | Self::Call { .. } => None,
        }
    }
}

/// AMD's libraries. Once loaded, they stay until the program ends.
#[derive(Clone, Copy, Debug)]
pub struct Library {
    create: raw::Create,
    destroy: raw::Destroy,
    query: raw::Query,
    dispatch: raw::Dispatch,
}

/// A version of FSR that runs on a card.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Version {
    id: u64,
    /// Such as `4.1.2`.
    pub name: String,
}

impl Library {
    /// Loads them from a folder.
    ///
    /// # Safety
    ///
    /// The code of the files in the folder runs in this program, so they have to be AMD's.
    ///
    /// # Errors
    ///
    /// Fails when they aren't there.
    pub unsafe fn load(folder: &Path) -> Result<Self, FsrError> {
        // The first one looks for the second by its name alone, and finds the one that is loaded already.
        // SAFETY: the caller vouches for the files.
        unsafe { load(&folder.join("amd_fidelityfx_upscaler_dx12.dll")) }?;
        // SAFETY: as above.
        let loader = unsafe { load(&folder.join("amd_fidelityfx_loader_dx12.dll")) }?;
        // SAFETY: these are the types of the functions in AMD's header.
        unsafe {
            Ok(Self {
                create: std::mem::transmute::<Function, raw::Create>(function(loader, c"ffxCreateContext")?),
                destroy: std::mem::transmute::<Function, raw::Destroy>(function(loader, c"ffxDestroyContext")?),
                query: std::mem::transmute::<Function, raw::Query>(function(loader, c"ffxQuery")?),
                dispatch: std::mem::transmute::<Function, raw::Dispatch>(function(loader, c"ffxDispatch")?),
            })
        }
    }

    /// The versions that run on a card, the newest first.
    ///
    /// # Safety
    ///
    /// `device` is an `ID3D12Device`.
    ///
    /// # Errors
    ///
    /// Fails when the library does.
    pub unsafe fn versions(&self, device: *mut c_void) -> Result<Vec<Version>, FsrError> {
        let mut count = 0;
        let mut query = raw::GetVersions {
            header: raw::Header { kind: raw::GET_VERSIONS, next: null_mut() },
            created: raw::CREATE_UPSCALE,
            device,
            count: &raw mut count,
            ids: null_mut(),
            names: null_mut(),
        };
        // SAFETY: the query is of the kind that its header says, and without lists only the count is written.
        check("ffxQuery", unsafe { (self.query)(null_mut(), &raw mut query.header) })?;
        let mut ids = vec![0; count as usize];
        let mut names = vec![std::ptr::null(); count as usize];
        (query.ids, query.names) = (ids.as_mut_ptr(), names.as_mut_ptr());
        // SAFETY: both lists have as many places as `count` says.
        check("ffxQuery", unsafe { (self.query)(null_mut(), &raw mut query.header) })?;
        let found = ids.into_iter().zip(names).take(count as usize).filter(|(_, name)| !name.is_null());
        // SAFETY: the names are texts that belong to the library, which stays loaded.
        let name = |name| unsafe { CStr::from_ptr(name) }.to_string_lossy().into_owned();
        let mut versions: Vec<Version> = found.map(|(id, text)| Version { id, name: name(text) }).collect();
        let numbers = |version: &Version| -> Vec<u32> {
            version.name.split('.').map(|number| number.parse().unwrap_or(0)).collect()
        };
        versions.sort_by_key(|version| std::cmp::Reverse(numbers(version)));
        Ok(versions)
    }
}

type Function = unsafe extern "system" fn() -> isize;

/// # Safety
///
/// The library's code runs.
unsafe fn load(path: &Path) -> Result<HMODULE, FsrError> {
    let wide: Vec<u16> = path.as_os_str().encode_wide().chain([0]).collect();
    // SAFETY: the text ends with a zero, and the caller vouches for the file.
    unsafe { LoadLibraryW(PCWSTR(wide.as_ptr())) }.map_err(|source| FsrError::Library { path: path.into(), source })
}

fn function(library: HMODULE, name: &'static CStr) -> Result<Function, FsrError> {
    // SAFETY: the library is loaded, and the name ends with a zero.
    unsafe { GetProcAddress(library, PCSTR(name.as_ptr().cast())) }
        .ok_or(FsrError::Function(name.to_str().unwrap_or_default()))
}

fn check(name: &'static str, code: u32) -> Result<(), FsrError> {
    if code == 0 { Ok(()) } else { Err(FsrError::Call { name, code }) }
}

/// What the library has to say goes into our log.
unsafe extern "C" fn message(_kind: u32, text: *const u16) {
    if text.is_null() {
        return;
    }
    let text = PCWSTR(text);
    // SAFETY: the library hands over a text that ends with a zero.
    let text = String::from_utf16_lossy(unsafe { text.as_wide() });
    ke_log::warn!("FSR: {}", text.trim_end());
}

/// An upscaler with what it remembers of the frames before.
#[derive(Debug)]
pub struct Context {
    library: Library,
    raw: *mut c_void,
    /// The library may read what the context was made of as long as it lives.
    _made_of: Box<(raw::CreateUpscale, raw::HeaderVersion, raw::Backend, raw::WantedVersion)>,
}

// SAFETY: a context isn't bound to a thread; `dispatch` takes it alone, and the pointers inside point to memory that it owns.
unsafe impl Send for Context {}

/// A texture for a dispatch.
#[derive(Clone, Copy, Debug)]
pub struct Texture {
    /// An `ID3D12Resource`.
    pub resource: *mut c_void,
    /// Its format.
    pub format: TextureFormat,
    /// Its width and height.
    pub size: [u32; 2],
}

/// The formats of the textures that we hand over, as `FfxApiSurfaceFormat` numbers them.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum TextureFormat {
    /// Four half-floats.
    Rgba16Float = 4,
    /// Two half-floats.
    Rg16Float = 18,
    /// 8 bits.
    R8Unorm = 25,
    /// Depth in a typeless texture.
    Depth = 37,
}

/// What an upscaler gets for a frame.
#[derive(Clone, Copy, Debug)]
pub struct Dispatch {
    /// The picture as light.
    pub color: Texture,
    /// Its depth, 1 near and 0 far.
    pub depth: Texture,
    /// How far everything has moved since the last frame.
    pub motion: Texture,
    /// How little the last frame says about a pixel.
    pub mask: Texture,
    /// Gets the result.
    pub output: Texture,
    /// The part of the textures that was drawn.
    pub drawing: [u32; 2],
    /// The size of the result.
    pub display: [u32; 2],
    /// How far the picture is moved, in its pixels to the right and down.
    pub jitter: [f32; 2],
    /// Turns motion into pixels of the drawing, from where a thing is to where it was.
    pub motion_scale: [f32; 2],
    /// The time since the last frame.
    pub milliseconds: f32,
    /// Whether the last frame has shown something else.
    pub reset: bool,
    /// The nearest and the farthest distance that is drawn, in metres.
    pub range: [f32; 2],
    /// The camera's opening angle from top to bottom, in radians.
    pub field_of_view: f32,
}

impl Context {
    /// Makes an upscaler for drawings and displays up to these sizes. With `checks`, the library looks for mistakes.
    ///
    /// # Safety
    ///
    /// `device` is an `ID3D12Device` that outlives the context.
    ///
    /// # Errors
    ///
    /// Fails when the library does, such as when memory runs out.
    pub unsafe fn new(
        library: Library,
        device: *mut c_void,
        version: &Version,
        largest_drawing: [u32; 2],
        largest_display: [u32; 2],
        checks: bool,
    ) -> Result<Self, FsrError> {
        let header = |kind| raw::Header { kind, next: null_mut() };
        let flags = raw::HIGH_DYNAMIC_RANGE | raw::DEPTH_INVERTED | raw::AUTO_EXPOSURE | raw::DYNAMIC_RESOLUTION;
        let mut made_of = Box::new((
            raw::CreateUpscale {
                header: header(raw::CREATE_UPSCALE),
                flags: if checks { flags | raw::DEBUG_CHECKING } else { flags },
                largest_drawing,
                largest_display,
                message: Some(message),
            },
            raw::HeaderVersion { header: header(raw::HEADER_VERSION), version: raw::OUR_HEADERS },
            raw::Backend { header: header(raw::BACKEND), device },
            raw::WantedVersion { header: header(raw::WANTED_VERSION), id: version.id },
        ));
        let (upscale, headers, backend, wanted) = &mut *made_of;
        backend.header.next = &raw mut wanted.header;
        headers.header.next = &raw mut backend.header;
        upscale.header.next = &raw mut headers.header;
        let mut raw = null_mut();
        // SAFETY: the descriptions are linked as the header asks for and stay where they are as long as the context.
        check("ffxCreateContext", unsafe {
            (library.create)(&raw mut raw, &raw mut upscale.header, std::ptr::null())
        })?;
        Ok(Self { library, raw, _made_of: made_of })
    }

    /// Records the commands that upscale a frame.
    ///
    /// # Safety
    ///
    /// `list` is an `ID3D12GraphicsCommandList` that is recording. The textures live until the graphics card is done with it;
    /// the output can be written by compute shaders then and the others can be read by them. Afterwards the descriptor heaps,
    /// root signatures and pipeline of the list are others.
    ///
    /// # Errors
    ///
    /// Fails when the library does.
    pub unsafe fn dispatch(&mut self, list: *mut c_void, frame: &Dispatch) -> Result<(), FsrError> {
        let resource = |texture: Texture, usage, state| raw::Resource {
            resource: texture.resource,
            kind: raw::TEXTURE,
            format: texture.format as u32,
            size: texture.size,
            depth: 1,
            mips: 1,
            flags: 0,
            usage,
            state,
        };
        let none = raw::Resource {
            resource: null_mut(),
            kind: 0,
            format: 0,
            size: [0; 2],
            depth: 0,
            mips: 0,
            flags: 0,
            usage: 0,
            state: raw::READ,
        };
        let [near, far] = frame.range;
        let dispatch = raw::DispatchUpscale {
            header: raw::Header { kind: raw::DISPATCH_UPSCALE, next: null_mut() },
            list,
            color: resource(frame.color, 0, raw::READ),
            depth: resource(frame.depth, raw::DEPTH_TARGET, raw::READ),
            motion: resource(frame.motion, 0, raw::READ),
            exposure: none,
            reactive: resource(frame.mask, 0, raw::READ),
            composition: none,
            output: resource(frame.output, raw::WRITABLE, raw::WRITTEN),
            jitter: frame.jitter,
            motion_scale: frame.motion_scale,
            drawing: frame.drawing,
            display: frame.display,
            sharpens: false,
            sharpness: 0.0,
            milliseconds: frame.milliseconds,
            exposed: 1.0,
            reset: frame.reset,
            near,
            far,
            field_of_view: frame.field_of_view,
            metres: 1.0,
            flags: 0,
        };
        // SAFETY: the description is of the kind that its header says; the caller vouches for the pointers in it.
        check("ffxDispatch", unsafe { (self.library.dispatch)(&raw mut self.raw, &raw const dispatch.header) })
    }
}

/// The graphics card has to be done with everything that was dispatched.
impl Drop for Context {
    fn drop(&mut self) {
        // SAFETY: the context came from the same library with its own allocator, and nobody uses it any more.
        let code = unsafe { (self.library.destroy)(&raw mut self.raw, std::ptr::null()) };
        if let Err(error) = check("ffxDestroyContext", code) {
            ke_log::error!("{error}");
        }
    }
}
