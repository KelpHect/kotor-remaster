// Written by tools/windows/bindings.py from Microsoft's crate windows 0.101.0 (MIT or Apache-2.0).
// Don't edit: use a new name in a crate and run the tool again.
// Each `unsafe` block is the call itself: the caller promises what Microsoft's documentation of it asks for.

use crate::core as windows_core;

#[inline]
pub unsafe fn ConnectNamedPipe(hnamedpipe: super::super::Foundation::HANDLE, lpoverlapped: Option<*mut super::IO::OVERLAPPED>) -> windows_core::Result<()> {
    windows_core::import!("kernel32.dll" "system" fn ConnectNamedPipe(_: super::super::Foundation::HANDLE, _: *mut super::IO::OVERLAPPED) -> windows_core::BOOL);
    unsafe { ConnectNamedPipe(hnamedpipe, lpoverlapped.unwrap_or_default()) }.ok()
}
#[inline]
pub unsafe fn CreateNamedPipeW<P0>(lpname: P0, dwopenmode: super::super::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES, dwpipemode: NAMED_PIPE_MODE, nmaxinstances: u32, noutbuffersize: u32, ninbuffersize: u32, ndefaulttimeout: u32, lpsecurityattributes: Option<*const super::super::Security::SECURITY_ATTRIBUTES>) -> super::super::Foundation::HANDLE
where
    P0: windows_core::Param<windows_core::PCWSTR>,
{
    windows_core::import!("kernel32.dll" "system" fn CreateNamedPipeW(_: windows_core::PCWSTR, _: super::super::Storage::FileSystem::FILE_FLAGS_AND_ATTRIBUTES, _: NAMED_PIPE_MODE, _: u32, _: u32, _: u32, _: u32, _: *const super::super::Security::SECURITY_ATTRIBUTES) -> super::super::Foundation::HANDLE);
    unsafe { CreateNamedPipeW(lpname.abi(), dwopenmode, dwpipemode, nmaxinstances, noutbuffersize, ninbuffersize, ndefaulttimeout, lpsecurityattributes.unwrap_or_default()) }
}
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct NAMED_PIPE_MODE(pub u32);
windows_core::flags!(NAMED_PIPE_MODE);
pub const PIPE_READMODE_BYTE: NAMED_PIPE_MODE = NAMED_PIPE_MODE(0);
pub const PIPE_REJECT_REMOTE_CLIENTS: NAMED_PIPE_MODE = NAMED_PIPE_MODE(8);
pub const PIPE_TYPE_BYTE: NAMED_PIPE_MODE = NAMED_PIPE_MODE(0);
pub const PIPE_UNLIMITED_INSTANCES: u32 = 255;
pub const PIPE_WAIT: NAMED_PIPE_MODE = NAMED_PIPE_MODE(0);
