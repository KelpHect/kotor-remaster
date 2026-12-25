// Written by tools/windows/bindings.py from Microsoft's crate windows 0.101.0 (MIT or Apache-2.0).
// Don't edit: use a new name in a crate and run the tool again.
// Each `unsafe` block is the call itself: the caller promises what Microsoft's documentation of it asks for.

use crate::core as windows_core;

#[inline]
pub unsafe fn AvRevertMmThreadCharacteristics(avrthandle: super::super::Foundation::HANDLE) -> windows_core::Result<()> {
    windows_core::import!("avrt.dll" "system" fn AvRevertMmThreadCharacteristics(_: super::super::Foundation::HANDLE) -> windows_core::BOOL);
    unsafe { AvRevertMmThreadCharacteristics(avrthandle) }.ok()
}
#[inline]
pub unsafe fn AvSetMmThreadCharacteristicsW<P0>(taskname: P0, taskindex: *mut u32) -> windows_core::Result<super::super::Foundation::HANDLE>
where
    P0: windows_core::Param<windows_core::PCWSTR>,
{
    windows_core::import!("avrt.dll" "system" fn AvSetMmThreadCharacteristicsW(_: windows_core::PCWSTR, _: *mut u32) -> super::super::Foundation::HANDLE);
    let result__ = unsafe { AvSetMmThreadCharacteristicsW(taskname.abi(), taskindex) };
    if result__.is_invalid() { Err(windows_core::Error::from_thread()) } else { Ok(result__) }
}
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
pub unsafe fn GetCurrentProcess() -> super::super::Foundation::HANDLE {
    windows_core::import!("kernel32.dll" "system" fn GetCurrentProcess() -> super::super::Foundation::HANDLE);
    unsafe { GetCurrentProcess() }
}
#[inline]
pub unsafe fn GetCurrentProcessId() -> u32 {
    windows_core::import!("kernel32.dll" "system" fn GetCurrentProcessId() -> u32);
    unsafe { GetCurrentProcessId() }
}
#[inline]
pub unsafe fn GetCurrentThread() -> super::super::Foundation::HANDLE {
    windows_core::import!("kernel32.dll" "system" fn GetCurrentThread() -> super::super::Foundation::HANDLE);
    unsafe { GetCurrentThread() }
}
#[inline]
pub unsafe fn GetCurrentThreadId() -> u32 {
    windows_core::import!("kernel32.dll" "system" fn GetCurrentThreadId() -> u32);
    unsafe { GetCurrentThreadId() }
}
#[inline]
pub unsafe fn OpenProcessToken(processhandle: super::super::Foundation::HANDLE, desiredaccess: super::super::Security::TOKEN_ACCESS_MASK, tokenhandle: *mut super::super::Foundation::HANDLE) -> windows_core::Result<()> {
    windows_core::import!("advapi32.dll" "system" fn OpenProcessToken(_: super::super::Foundation::HANDLE, _: super::super::Security::TOKEN_ACCESS_MASK, _: *mut super::super::Foundation::HANDLE) -> windows_core::BOOL);
    unsafe { OpenProcessToken(processhandle, desiredaccess, tokenhandle) }.ok()
}
#[inline]
pub unsafe fn ResumeThread(hthread: super::super::Foundation::HANDLE) -> u32 {
    windows_core::import!("kernel32.dll" "system" fn ResumeThread(_: super::super::Foundation::HANDLE) -> u32);
    unsafe { ResumeThread(hthread) }
}
#[inline]
pub unsafe fn SetEvent(hevent: super::super::Foundation::HANDLE) -> windows_core::Result<()> {
    windows_core::import!("kernel32.dll" "system" fn SetEvent(_: super::super::Foundation::HANDLE) -> windows_core::BOOL);
    unsafe { SetEvent(hevent) }.ok()
}
#[inline]
pub unsafe fn SuspendThread(hthread: super::super::Foundation::HANDLE) -> u32 {
    windows_core::import!("kernel32.dll" "system" fn SuspendThread(_: super::super::Foundation::HANDLE) -> u32);
    unsafe { SuspendThread(hthread) }
}
#[inline]
pub unsafe fn WaitForMultipleObjects(lphandles: &[super::super::Foundation::HANDLE], bwaitall: bool, dwmilliseconds: u32) -> super::super::Foundation::WAIT_EVENT {
    windows_core::import!("kernel32.dll" "system" fn WaitForMultipleObjects(_: u32, _: *const super::super::Foundation::HANDLE, _: windows_core::BOOL, _: u32) -> super::super::Foundation::WAIT_EVENT);
    unsafe { WaitForMultipleObjects(windows_core::count(lphandles.len()), lphandles.as_ptr(), bwaitall.into(), dwmilliseconds) }
}
#[inline]
pub unsafe fn WaitForSingleObject(hhandle: super::super::Foundation::HANDLE, dwmilliseconds: u32) -> super::super::Foundation::WAIT_EVENT {
    windows_core::import!("kernel32.dll" "system" fn WaitForSingleObject(_: super::super::Foundation::HANDLE, _: u32) -> super::super::Foundation::WAIT_EVENT);
    unsafe { WaitForSingleObject(hhandle, dwmilliseconds) }
}
pub const INFINITE: u32 = 4294967295;
