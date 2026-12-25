// Items of Direct3D 12 that extend or replace those of the published crate, in the crate's own shape.
// tools/windows/bindings.py reads them after the crate. tools/windows/headers.py compares them with d3d12.h of our runtime
// like everything else.

// The crate describes SDK version 614. Version 621 lets a buffer view start at any byte, and the new member makes the record
// larger.
#[repr(C)]
#[derive(Clone, Copy)]
pub union D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
    pub Buffer: D3D12_BUFFER_UAV,
    pub Texture1D: D3D12_TEX1D_UAV,
    pub Texture1DArray: D3D12_TEX1D_ARRAY_UAV,
    pub Texture2D: D3D12_TEX2D_UAV,
    pub Texture2DArray: D3D12_TEX2D_ARRAY_UAV,
    pub Texture2DMS: D3D12_TEX2DMS_UAV,
    pub Texture2DMSArray: D3D12_TEX2DMS_ARRAY_UAV,
    pub Texture3D: D3D12_TEX3D_UAV,
    pub BufferByteOffset: D3D12_BUFFER_UAV_BYTE_OFFSET,
}
impl Default for D3D12_UNORDERED_ACCESS_VIEW_DESC_0 {
    fn default() -> Self {
        unsafe { core::mem::zeroed() }
    }
}
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct D3D12_BUFFER_UAV_BYTE_OFFSET {
    pub Offset: u64,
    pub Size: u64,
    pub StructureByteStride: u32,
    pub CounterOffsetInBytes: u64,
    pub Flags: D3D12_BUFFER_UAV_FLAGS,
}

// The crate gives `pObject` the type of an owned interface, which safe code can clone. In the list of freed allocations it is
// the address of an object that is gone.
#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct D3D12_DRED_ALLOCATION_NODE1 {
    pub ObjectNameA: *const u8,
    pub ObjectNameW: windows_core::PCWSTR,
    pub AllocationType: D3D12_DRED_ALLOCATION_TYPE,
    pub pNext: *const Self,
    pub pObject: *const core::ffi::c_void,
}
impl Default for D3D12_DRED_ALLOCATION_NODE1 {
    fn default() -> Self {
        unsafe { core::mem::zeroed() }
    }
}

// The crate gives `pCommandList` and `pCommandQueue` the type of owned interfaces, which safe code can clone. The program may
// have released both by the time it reads this.
#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct D3D12_AUTO_BREADCRUMB_NODE1 {
    pub pCommandListDebugNameA: *const u8,
    pub pCommandListDebugNameW: windows_core::PCWSTR,
    pub pCommandQueueDebugNameA: *const u8,
    pub pCommandQueueDebugNameW: windows_core::PCWSTR,
    pub pCommandList: *mut core::ffi::c_void,
    pub pCommandQueue: *mut core::ffi::c_void,
    pub BreadcrumbCount: u32,
    pub pLastBreadcrumbValue: *const u32,
    pub pCommandHistory: *const D3D12_AUTO_BREADCRUMB_OP,
    pub pNext: *const Self,
    pub BreadcrumbContextsCount: u32,
    pub pBreadcrumbContexts: *mut D3D12_DRED_BREADCRUMB_CONTEXT,
}
impl Default for D3D12_AUTO_BREADCRUMB_NODE1 {
    fn default() -> Self {
        unsafe { core::mem::zeroed() }
    }
}

// The files that Direct3D writes when a GPU hangs are newer than the crate.
pub const D3D12_FEATURE_DUMP_FILE: D3D12_FEATURE = D3D12_FEATURE(71);
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct D3D12_DUMP_FILE_DRIVER_TIER(pub i32);
pub const D3D12_DUMP_FILE_DRIVER_TIER_NOT_SUPPORTED: D3D12_DUMP_FILE_DRIVER_TIER = D3D12_DUMP_FILE_DRIVER_TIER(0);
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct D3D12_FEATURE_DATA_DUMP_FILE {
    pub SupportedByOS: windows_core::BOOL,
    pub DumpFileDriverTier: D3D12_DUMP_FILE_DRIVER_TIER,
    pub DumpFileDriverOptionsMask: u32,
}
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct D3D12_DEVICE_ERROR_CODE(pub i32);
pub const D3D12_DEVICE_ERROR_NONE: D3D12_DEVICE_ERROR_CODE = D3D12_DEVICE_ERROR_CODE(0);
pub type D3D12_DUMPFILEBEGINCALLBACK = Option<unsafe extern "system" fn(flags: u64) -> u32>;
pub type D3D12_DUMPFILEENDCALLBACK = Option<unsafe extern "system" fn(pdumppath: windows_core::PCWSTR)>;
windows_core::imp::define_interface!(ID3D12DeviceDumpFile, ID3D12DeviceDumpFile_Vtbl, 0xdb82bfed_784d_40ea_aebf_08bcd7f0a9e4);
windows_core::imp::interface_hierarchy!(ID3D12DeviceDumpFile, windows_core::IUnknown);
impl ID3D12DeviceDumpFile {
    pub unsafe fn SetDumpFileCallbacks(&self, pbegincallback: D3D12_DUMPFILEBEGINCALLBACK, pendcallback: D3D12_DUMPFILEENDCALLBACK) {
        unsafe { (windows_core::Interface::vtable(self).SetDumpFileCallbacks)(windows_core::Interface::as_raw(self), pbegincallback, pendcallback) }
    }
    pub unsafe fn GetDeviceErrorCode(&self) -> D3D12_DEVICE_ERROR_CODE {
        unsafe { (windows_core::Interface::vtable(self).GetDeviceErrorCode)(windows_core::Interface::as_raw(self)) }
    }
}
#[repr(C)]
#[doc(hidden)]
pub struct ID3D12DeviceDumpFile_Vtbl {
    pub base__: windows_core::IUnknown_Vtbl,
    pub ConfigureDumpFile: usize,
    pub SetDumpFileCallbacks: unsafe extern "system" fn(*mut core::ffi::c_void, D3D12_DUMPFILEBEGINCALLBACK, D3D12_DUMPFILEENDCALLBACK),
    pub AddBlobToDumpFile: usize,
    pub RetainDumpFile: usize,
    pub GetDeviceErrorCode: unsafe extern "system" fn(*mut core::ffi::c_void) -> D3D12_DEVICE_ERROR_CODE,
}
unsafe impl Send for ID3D12DeviceDumpFile {}
unsafe impl Sync for ID3D12DeviceDumpFile {}
