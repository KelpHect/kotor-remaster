//! AMD Anti-Lag 2.
//!
//! The driver of AMD's cards offers it through an interface of its own, which this file describes after AMD's header
//! `ffx_antilag2_dx12.h` (Anti-Lag 2 SDK, MIT licence). No library is needed besides the driver itself.

use std::ffi::c_void;

use windows::Win32::System::LibraryLoader::{GetModuleHandleW, GetProcAddress};
use windows::core::{GUID, HRESULT, IUnknown, IUnknown_Vtbl, Interface, PCSTR, w};

use crate::Device;

/// Keeps frames from queueing up between the processor and the graphics card, so that input shows sooner.
#[derive(Debug)]
pub struct AntiLag {
    driver: DriverInterface,
    /// The interface has to go before the device does.
    _device: Device,
}

/// `IAmdExtAntiLagApi`
#[repr(transparent)]
#[derive(Clone, Debug)]
struct DriverInterface(IUnknown);

#[repr(C)]
struct Functions {
    unknown: IUnknown_Vtbl,
    update: unsafe extern "system" fn(*mut c_void, *const State) -> HRESULT,
}

// SAFETY: `IUnknown` is a pointer that is never null and counts its references. Id and table are those of AMD's header.
unsafe impl Interface for DriverInterface {
    type Vtable = Functions;
    const IID: GUID = GUID::from_u128(0x44085fbe_e839_40c5_bf38_0ebc5ab4d0a6);
}

/// `APIData_v1`
#[repr(C)]
struct State {
    size: u32,
    version: u32,
    /// 1 is on, 2 is off.
    mode: u32,
    control: *const u8,
    control_length: u32,
    /// Highest frame rate, 0 for none.
    limit: u32,
}

impl AntiLag {
    /// Switches it on. `None` when the driver doesn't have it.
    pub fn new(device: &Device) -> Option<Self> {
        type Create = unsafe extern "C" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT;
        let mut raw = std::ptr::null_mut();
        // SAFETY: the library is the driver, which stays loaded as long as the device is open. The function has the type that
        // AMD's header gives it, and on success `raw` is a new reference to the interface that was asked for.
        let driver: DriverInterface = unsafe {
            let library = GetModuleHandleW(w!("amdxc64.dll")).ok()?;
            let name = PCSTR(c"AmdExtD3DCreateInterface".as_ptr().cast());
            let create =
                std::mem::transmute::<unsafe extern "system" fn() -> isize, Create>(GetProcAddress(library, name)?);
            create(device.0.raw.as_raw(), &DriverInterface::IID, &mut raw).ok().ok()?;
            windows::core::from_abi(raw).ok()?
        };
        let on = State {
            size: size_of::<State>() as u32,
            version: 1,
            mode: 1,
            control: std::ptr::null(),
            control_length: 0,
            limit: 0,
        };
        let this = Self { driver, _device: device.clone() };
        this.update(&on).then_some(this)
    }

    /// Waits as long as the driver finds best. To be called right before the input for a frame is read.
    pub fn wait(&self) {
        self.update(std::ptr::null());
    }

    fn update(&self, state: *const State) -> bool {
        // SAFETY: `state` is null or valid for the call.
        unsafe { (self.driver.vtable().update)(self.driver.as_raw(), state) }.is_ok()
    }
}
