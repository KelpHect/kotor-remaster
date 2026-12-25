// Written by tools/windows/bindings.py from Microsoft's crate windows 0.101.0 (MIT or Apache-2.0).
// Don't edit: use a new name in a crate and run the tool again.

use crate::core as windows_core;

#[inline]
pub unsafe fn CreateEventW<P3>(lpeventattributes: Option<*const super::super::Security::SECURITY_ATTRIBUTES>, bmanualreset: bool, binitialstate: bool, lpname: P3) -> windows_core::Result<super::super::Foundation::HANDLE>
where
    P3: windows_core::Param<windows_core::PCWSTR>,
{
    windows_core::import!("kernel32.dll" "system" fn CreateEventW(_: *const super::super::Security::SECURITY_ATTRIBUTES, _: windows_core::BOOL, _: windows_core::BOOL, _: windows_core::PCWSTR) -> super::super::Foundation::HANDLE);
    let result__ = unsafe { CreateEventW(lpeventattributes.unwrap_or_default(), bmanualreset.into(), binitialstate.into(), lpname.abi()) };
    if result__.is_invalid() { Err(windows_core::Error::from_thread()) } else { Ok(result__) }
}
#[inline]
pub unsafe fn GetCurrentThreadId() -> u32 {
    windows_core::import!("kernel32.dll" "system" fn GetCurrentThreadId() -> u32);
    unsafe { GetCurrentThreadId() }
}
#[inline]
pub unsafe fn WaitForSingleObject(hhandle: super::super::Foundation::HANDLE, dwmilliseconds: u32) -> super::super::Foundation::WAIT_EVENT {
    windows_core::import!("kernel32.dll" "system" fn WaitForSingleObject(_: super::super::Foundation::HANDLE, _: u32) -> super::super::Foundation::WAIT_EVENT);
    unsafe { WaitForSingleObject(hhandle, dwmilliseconds) }
}
pub const INFINITE: u32 = 4294967295;
