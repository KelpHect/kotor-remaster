// Written by tools/windows/bindings.py from Microsoft's crate windows 0.101.0 (MIT or Apache-2.0).
// Don't edit: use a new name in a crate and run the tool again.
// Each `unsafe` block is the call itself: the caller promises what Microsoft's documentation of it asks for.

use crate::core as windows_core;

#[inline]
pub unsafe fn MiniDumpWriteDump(hprocess: super::super::super::Foundation::HANDLE, processid: u32, hfile: super::super::super::Foundation::HANDLE, dumptype: MINIDUMP_TYPE, exceptionparam: Option<*const MINIDUMP_EXCEPTION_INFORMATION>, userstreamparam: Option<*const MINIDUMP_USER_STREAM_INFORMATION>, callbackparam: Option<*const MINIDUMP_CALLBACK_INFORMATION>) -> windows_core::Result<()> {
    windows_core::import!("dbghelp.dll" "system" fn MiniDumpWriteDump(_: super::super::super::Foundation::HANDLE, _: u32, _: super::super::super::Foundation::HANDLE, _: MINIDUMP_TYPE, _: *const MINIDUMP_EXCEPTION_INFORMATION, _: *const MINIDUMP_USER_STREAM_INFORMATION, _: *const MINIDUMP_CALLBACK_INFORMATION) -> windows_core::BOOL);
    unsafe { MiniDumpWriteDump(hprocess, processid, hfile, dumptype, exceptionparam.unwrap_or_default(), userstreamparam.unwrap_or_default(), callbackparam.unwrap_or_default()) }.ok()
}
#[inline]
pub unsafe fn RaiseException(dwexceptioncode: u32, dwexceptionflags: u32, lparguments: Option<&[usize]>) {
    windows_core::import!("kernel32.dll" "system" fn RaiseException(_: u32, _: u32, _: u32, _: *const usize));
    unsafe { RaiseException(dwexceptioncode, dwexceptionflags, windows_core::count(lparguments.as_deref().map_or(0, <[_]>::len)), lparguments.map_or(core::ptr::null(), |slice| slice.as_ptr())) }
}
#[inline]
pub unsafe fn SetUnhandledExceptionFilter(lptoplevelexceptionfilter: LPTOP_LEVEL_EXCEPTION_FILTER) -> LPTOP_LEVEL_EXCEPTION_FILTER {
    windows_core::import!("kernel32.dll" "system" fn SetUnhandledExceptionFilter(_: LPTOP_LEVEL_EXCEPTION_FILTER) -> LPTOP_LEVEL_EXCEPTION_FILTER);
    unsafe { SetUnhandledExceptionFilter(lptoplevelexceptionfilter) }
}
#[repr(C)]
pub struct CONTEXT {
    opaque: [u8; 0],
}
pub const EXCEPTION_CONTINUE_SEARCH: i32 = 0;
pub const EXCEPTION_EXECUTE_HANDLER: i32 = 1;
#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EXCEPTION_POINTERS {
    pub ExceptionRecord: *mut EXCEPTION_RECORD,
    pub ContextRecord: *mut CONTEXT,
}
windows_core::zeroed!(EXCEPTION_POINTERS);
#[repr(C)]
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub struct EXCEPTION_RECORD {
    pub ExceptionCode: super::super::super::Foundation::NTSTATUS,
    pub ExceptionFlags: u32,
    pub ExceptionRecord: *mut EXCEPTION_RECORD,
    pub ExceptionAddress: *mut core::ffi::c_void,
    pub NumberParameters: u32,
    pub ExceptionInformation: [usize; 15],
}
windows_core::zeroed!(EXCEPTION_RECORD);
pub type LPTOP_LEVEL_EXCEPTION_FILTER = Option<unsafe extern "system" fn(exceptioninfo: *const EXCEPTION_POINTERS) -> i32>;
#[repr(C)]
pub struct MINIDUMP_CALLBACK_INFORMATION {
    opaque: [u8; 0],
}
#[repr(C, packed(4))]
#[derive(Clone, Copy)]
pub struct MINIDUMP_EXCEPTION_INFORMATION {
    pub ThreadId: u32,
    pub ExceptionPointers: *mut EXCEPTION_POINTERS,
    pub ClientPointers: windows_core::BOOL,
}
windows_core::zeroed!(MINIDUMP_EXCEPTION_INFORMATION);
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct MINIDUMP_TYPE(pub i32);
windows_core::flags!(MINIDUMP_TYPE);
#[repr(C)]
pub struct MINIDUMP_USER_STREAM_INFORMATION {
    opaque: [u8; 0],
}
pub const MiniDumpWithIndirectlyReferencedMemory: MINIDUMP_TYPE = MINIDUMP_TYPE(64);
pub const MiniDumpWithThreadInfo: MINIDUMP_TYPE = MINIDUMP_TYPE(4096);
pub const MiniDumpWithUnloadedModules: MINIDUMP_TYPE = MINIDUMP_TYPE(32);
