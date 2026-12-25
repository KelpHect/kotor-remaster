// Written by tools/windows/bindings.py from Microsoft's crate windows 0.101.0 (MIT or Apache-2.0).
// Don't edit: use a new name in a crate and run the tool again.
// Each `unsafe` block is the call itself: the caller promises what Microsoft's documentation of it asks for.

use crate::core as windows_core;

pub mod StructuredStorage;
#[inline]
pub unsafe fn CoCreateInstance<P1, T>(rclsid: *const windows_core::GUID, punkouter: P1, dwclscontext: CLSCTX) -> windows_core::Result<T>
where
    P1: windows_core::Param<windows_core::IUnknown>,
    T: windows_core::Interface,
{
    windows_core::import!("ole32.dll" "system" fn CoCreateInstance(_: *const windows_core::GUID, _: *mut core::ffi::c_void, _: CLSCTX, _: *const windows_core::GUID, _: *mut *mut core::ffi::c_void) -> windows_core::HRESULT);
    let mut result__ = core::ptr::null_mut();
    unsafe { CoCreateInstance(rclsid, punkouter.abi(), dwclscontext, &T::IID, &mut result__).and_then(|| windows_core::from_abi(result__)) }
}
#[inline]
pub unsafe fn CoInitializeEx(pvreserved: Option<*const core::ffi::c_void>, dwcoinit: COINIT) -> windows_core::HRESULT {
    windows_core::import!("ole32.dll" "system" fn CoInitializeEx(_: *const core::ffi::c_void, _: u32) -> windows_core::HRESULT);
    unsafe { CoInitializeEx(pvreserved.unwrap_or_default(), dwcoinit.0 as u32) }
}
#[inline]
pub unsafe fn CoTaskMemFree(pv: Option<*const core::ffi::c_void>) {
    windows_core::import!("combase.dll" "system" fn CoTaskMemFree(_: *const core::ffi::c_void));
    unsafe { CoTaskMemFree(pv.unwrap_or_default()) }
}
#[inline]
pub unsafe fn CoUninitialize() {
    windows_core::import!("ole32.dll" "system" fn CoUninitialize());
    unsafe { CoUninitialize() }
}
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct CLSCTX(pub u32);
windows_core::flags!(CLSCTX);
pub const CLSCTX_ALL: CLSCTX = CLSCTX(23);
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct COINIT(pub i32);
windows_core::flags!(COINIT);
pub const COINIT_MULTITHREADED: COINIT = COINIT(0);
