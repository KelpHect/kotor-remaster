//! The types of AMD's headers `ffx_api.h`, `ffx_api_types.h`, `ffx_upscale.h` and `ffx_api_dx12.h` (FidelityFX SDK 2.4.0, MIT
//! licence), as far as we use them. Sizes and places were compared with those of the headers in a C compiler.

use std::ffi::{c_char, c_void};

/// Every description starts with it and may point to another one.
#[repr(C)]
#[derive(Debug)]
pub(crate) struct Header {
    pub(crate) kind: u64,
    pub(crate) next: *mut Header,
}

/// `ffxQueryDescGetVersions`
#[repr(C)]
pub(crate) struct GetVersions {
    pub(crate) header: Header,
    pub(crate) created: u64,
    pub(crate) device: *mut c_void,
    pub(crate) count: *mut u64,
    pub(crate) ids: *mut u64,
    pub(crate) names: *mut *const c_char,
}

/// `ffxOverrideVersion`
#[repr(C)]
#[derive(Debug)]
pub(crate) struct WantedVersion {
    pub(crate) header: Header,
    pub(crate) id: u64,
}

/// `ffxCreateBackendDX12Desc`
#[repr(C)]
#[derive(Debug)]
pub(crate) struct Backend {
    pub(crate) header: Header,
    pub(crate) device: *mut c_void,
}

/// `ffxCreateContextDescUpscaleVersion`
#[repr(C)]
#[derive(Debug)]
pub(crate) struct HeaderVersion {
    pub(crate) header: Header,
    pub(crate) version: u32,
}

/// `ffxCreateContextDescUpscale`
#[repr(C)]
#[derive(Debug)]
pub(crate) struct CreateUpscale {
    pub(crate) header: Header,
    pub(crate) flags: u32,
    pub(crate) largest_drawing: [u32; 2],
    pub(crate) largest_display: [u32; 2],
    pub(crate) message: Option<unsafe extern "C" fn(u32, *const u16)>,
}

/// `FfxApiResource`
#[repr(C)]
#[derive(Clone, Copy, Debug)]
pub(crate) struct Resource {
    pub(crate) resource: *mut c_void,
    pub(crate) kind: u32,
    pub(crate) format: u32,
    pub(crate) size: [u32; 2],
    pub(crate) depth: u32,
    pub(crate) mips: u32,
    pub(crate) flags: u32,
    pub(crate) usage: u32,
    pub(crate) state: u32,
}

/// `ffxDispatchDescUpscale`
#[repr(C)]
pub(crate) struct DispatchUpscale {
    pub(crate) header: Header,
    pub(crate) list: *mut c_void,
    pub(crate) color: Resource,
    pub(crate) depth: Resource,
    pub(crate) motion: Resource,
    pub(crate) exposure: Resource,
    pub(crate) reactive: Resource,
    pub(crate) composition: Resource,
    pub(crate) output: Resource,
    pub(crate) jitter: [f32; 2],
    pub(crate) motion_scale: [f32; 2],
    pub(crate) drawing: [u32; 2],
    pub(crate) display: [u32; 2],
    pub(crate) sharpens: bool,
    pub(crate) sharpness: f32,
    pub(crate) milliseconds: f32,
    pub(crate) exposed: f32,
    pub(crate) reset: bool,
    pub(crate) near: f32,
    pub(crate) far: f32,
    pub(crate) field_of_view: f32,
    pub(crate) metres: f32,
    pub(crate) flags: u32,
}

const _: () = {
    assert!(size_of::<GetVersions>() == 56);
    assert!(size_of::<WantedVersion>() == 24);
    assert!(size_of::<HeaderVersion>() == 24);
    assert!(size_of::<CreateUpscale>() == 48 && std::mem::offset_of!(CreateUpscale, message) == 40);
    assert!(size_of::<Resource>() == 48);
    assert!(size_of::<DispatchUpscale>() == 432);
    assert!(std::mem::offset_of!(DispatchUpscale, output) == 312);
    assert!(std::mem::offset_of!(DispatchUpscale, jitter) == 360);
    assert!(std::mem::offset_of!(DispatchUpscale, sharpens) == 392);
    assert!(std::mem::offset_of!(DispatchUpscale, reset) == 408);
    assert!(std::mem::offset_of!(DispatchUpscale, flags) == 428);
};

/// `FFX_API_QUERY_DESC_TYPE_GET_VERSIONS`
pub(crate) const GET_VERSIONS: u64 = 4;
/// `FFX_API_DESC_TYPE_OVERRIDE_VERSION`
pub(crate) const WANTED_VERSION: u64 = 5;
/// `FFX_API_CREATE_CONTEXT_DESC_TYPE_BACKEND_DX12`
pub(crate) const BACKEND: u64 = 2;
/// `FFX_API_CREATE_CONTEXT_DESC_TYPE_UPSCALE`
pub(crate) const CREATE_UPSCALE: u64 = 0x1_0000;
/// `FFX_API_DISPATCH_DESC_TYPE_UPSCALE`
pub(crate) const DISPATCH_UPSCALE: u64 = 0x1_0001;
/// `FFX_API_CREATE_CONTEXT_DESC_TYPE_UPSCALE_VERSION`
pub(crate) const HEADER_VERSION: u64 = 0x1_000b;
/// `FFX_UPSCALER_VERSION`: 4.1.2, that of the headers.
pub(crate) const OUR_HEADERS: u32 = 4 << 22 | 1 << 12 | 2;

/// Flags of `FfxApiCreateContextUpscaleFlags`.
pub(crate) const HIGH_DYNAMIC_RANGE: u32 = 1;
pub(crate) const DEPTH_INVERTED: u32 = 1 << 3;
pub(crate) const AUTO_EXPOSURE: u32 = 1 << 5;
pub(crate) const DYNAMIC_RESOLUTION: u32 = 1 << 6;
pub(crate) const DEBUG_CHECKING: u32 = 1 << 7;

/// `FFX_API_RESOURCE_TYPE_TEXTURE2D`
pub(crate) const TEXTURE: u32 = 2;
/// `FFX_API_RESOURCE_USAGE_UAV` and `FFX_API_RESOURCE_USAGE_DEPTHTARGET`
pub(crate) const WRITABLE: u32 = 1 << 1;
pub(crate) const DEPTH_TARGET: u32 = 1 << 2;
/// `FFX_API_RESOURCE_STATE_UNORDERED_ACCESS` and `FFX_API_RESOURCE_STATE_COMPUTE_READ`
pub(crate) const WRITTEN: u32 = 1 << 1;
pub(crate) const READ: u32 = 1 << 2;

pub(crate) type Create = unsafe extern "C" fn(*mut *mut c_void, *mut Header, *const c_void) -> u32;
pub(crate) type Destroy = unsafe extern "C" fn(*mut *mut c_void, *const c_void) -> u32;
pub(crate) type Query = unsafe extern "C" fn(*mut *mut c_void, *mut Header) -> u32;
pub(crate) type Dispatch = unsafe extern "C" fn(*mut *mut c_void, *const Header) -> u32;
