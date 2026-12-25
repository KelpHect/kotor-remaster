// Written by tools/windows/bindings.py from Microsoft's crate windows 0.101.0 (MIT or Apache-2.0).
// Don't edit: use a new name in a crate and run the tool again.

use crate::core as windows_core;

#[inline]
pub unsafe fn GetModuleHandleW<P0>(lpmodulename: P0) -> windows_core::Result<super::super::Foundation::HMODULE>
where
    P0: windows_core::Param<windows_core::PCWSTR>,
{
    windows_core::import!("kernel32.dll" "system" fn GetModuleHandleW(_: windows_core::PCWSTR) -> super::super::Foundation::HMODULE);
    let result__ = unsafe { GetModuleHandleW(lpmodulename.abi()) };
    if result__.is_invalid() { Err(windows_core::Error::from_thread()) } else { Ok(result__) }
}
#[inline]
pub unsafe fn LoadLibraryW<P0>(lplibfilename: P0) -> windows_core::Result<super::super::Foundation::HMODULE>
where
    P0: windows_core::Param<windows_core::PCWSTR>,
{
    windows_core::import!("kernel32.dll" "system" fn LoadLibraryW(_: windows_core::PCWSTR) -> super::super::Foundation::HMODULE);
    let result__ = unsafe { LoadLibraryW(lplibfilename.abi()) };
    if result__.is_invalid() { Err(windows_core::Error::from_thread()) } else { Ok(result__) }
}
