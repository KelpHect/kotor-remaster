// Written by tools/windows/bindings.py from Microsoft's crate windows 0.101.0 (MIT or Apache-2.0).
// Don't edit: use a new name in a crate and run the tool again.
// Each `unsafe` block is the call itself: the caller promises what Microsoft's documentation of it asks for.

use crate::core as windows_core;

#[inline]
pub unsafe fn RegGetValueW<P1, P2>(hkey: HKEY, lpsubkey: P1, lpvalue: P2, dwflags: REG_ROUTINE_FLAGS, pdwtype: Option<*mut REG_VALUE_TYPE>, pvdata: Option<*mut core::ffi::c_void>, pcbdata: Option<*mut u32>) -> super::super::Foundation::WIN32_ERROR
where
    P1: windows_core::Param<windows_core::PCWSTR>,
    P2: windows_core::Param<windows_core::PCWSTR>,
{
    windows_core::import!("advapi32.dll" "system" fn RegGetValueW(_: HKEY, _: windows_core::PCWSTR, _: windows_core::PCWSTR, _: REG_ROUTINE_FLAGS, _: *mut REG_VALUE_TYPE, _: *mut core::ffi::c_void, _: *mut u32) -> super::super::Foundation::WIN32_ERROR);
    unsafe { RegGetValueW(hkey, lpsubkey.abi(), lpvalue.abi(), dwflags, pdwtype.unwrap_or_default(), pvdata.unwrap_or_default(), pcbdata.unwrap_or_default()) }
}
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct HKEY(pub *mut core::ffi::c_void);
impl HKEY {
    #[inline]
    pub fn is_invalid(&self) -> bool { self.0 == -1 as _ || self.0 == 0 as _ }
}
pub const HKEY_CURRENT_USER: HKEY = HKEY(-2147483647 as _);
pub const HKEY_LOCAL_MACHINE: HKEY = HKEY(-2147483646 as _);
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct REG_ROUTINE_FLAGS(pub u32);
windows_core::flags!(REG_ROUTINE_FLAGS);
#[repr(transparent)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct REG_VALUE_TYPE(pub u32);
pub const RRF_RT_REG_SZ: REG_ROUTINE_FLAGS = REG_ROUTINE_FLAGS(2);
pub const RRF_SUBKEY_WOW6432KEY: REG_ROUTINE_FLAGS = REG_ROUTINE_FLAGS(131072);
