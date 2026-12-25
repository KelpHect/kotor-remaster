// Written by tools/windows/bindings.py from Microsoft's crate windows 0.101.0 (MIT or Apache-2.0).
// Don't edit: use a new name in a crate and run the tool again.
// Each `unsafe` block is the call itself: the caller promises what Microsoft's documentation of it asks for.

use crate::core as windows_core;

#[inline]
pub unsafe fn ConvertStringSecurityDescriptorToSecurityDescriptorW<P0>(stringsecuritydescriptor: P0, stringsdrevision: u32, securitydescriptor: *mut super::PSECURITY_DESCRIPTOR, securitydescriptorsize: Option<*mut u32>) -> windows_core::Result<()>
where
    P0: windows_core::Param<windows_core::PCWSTR>,
{
    windows_core::import!("advapi32.dll" "system" fn ConvertStringSecurityDescriptorToSecurityDescriptorW(_: windows_core::PCWSTR, _: u32, _: *mut super::PSECURITY_DESCRIPTOR, _: *mut u32) -> windows_core::BOOL);
    unsafe { ConvertStringSecurityDescriptorToSecurityDescriptorW(stringsecuritydescriptor.abi(), stringsdrevision, securitydescriptor, securitydescriptorsize.unwrap_or_default()) }.ok()
}
pub const SDDL_REVISION_1: u32 = 1;
