use std::ffi::c_void;
use std::fmt;
use std::mem::transmute_copy;
use std::ptr::{NonNull, null_mut};

use super::{Error, HRESULT, PCSTR, PCWSTR, Result};

/// The id of an interface or class.
#[repr(C)]
#[derive(Clone, Copy, Debug, Default, Eq, PartialEq)]
pub struct GUID {
    /// The first 8 digits.
    pub data1: u32,
    /// The next 4 digits.
    pub data2: u16,
    /// The next 4 digits.
    pub data3: u16,
    /// The last 16 digits, in the order they are written.
    pub data4: [u8; 8],
}

impl GUID {
    /// The id with these 32 hexadecimal digits.
    #[inline]
    pub const fn from_u128(digits: u128) -> Self {
        Self {
            data1: (digits >> 96) as u32,
            data2: (digits >> 80) as u16,
            data3: (digits >> 64) as u16,
            data4: (digits as u64).to_be_bytes(),
        }
    }
}

/// An interface of a COM object. The value holds one of the references that keep the object alive.
///
/// # Safety
///
/// - The type is a transparent wrapper of a [`NonNull`], perhaps through other wrappers such as [`IUnknown`], so `Option` of it
///   is a pointer that may be null.
/// - It points to a live object with the interface `IID`. Every object with that interface begins with a pointer to a table
///   that begins with `Vtable`, and that table begins with the one of `IUnknown`.
/// - Cloning adds a reference and dropping gives it back.
pub unsafe trait Interface: Clone {
    #[doc(hidden)]
    type Vtable;

    /// The id of the interface.
    const IID: GUID;

    /// The object's functions.
    #[doc(hidden)]
    #[inline(always)]
    fn vtable(&self) -> &Self::Vtable {
        // SAFETY: a live object begins with the address of this table, which stays where it is as long as the object lives.
        // The object may lie at any address, even an odd one.
        unsafe { self.as_raw().cast::<&Self::Vtable>().read_unaligned() }
    }

    /// The object's address. It adds no reference, so it is good for as long as this value lives.
    #[inline(always)]
    fn as_raw(&self) -> *mut c_void {
        // SAFETY: the type has the layout of a pointer.
        unsafe { transmute_copy(self) }
    }

    /// Another interface of the same object.
    ///
    /// # Errors
    ///
    /// Fails with `E_NOINTERFACE` when the object doesn't have it.
    #[inline]
    fn cast<T: Interface>(&self) -> Result<T> {
        let mut result = null_mut();
        // SAFETY: the table of every interface begins with that of `IUnknown`. The call reads the id and writes one pointer,
        // which on success is a new reference to the interface that was asked for.
        unsafe {
            let table = self.as_raw().cast::<&IUnknown_Vtbl>().read_unaligned();
            (table.QueryInterface)(self.as_raw(), &T::IID, &mut result).and_then(|| from_abi(result))
        }
    }
}

/// Takes over the reference that a successful call wrote.
///
/// # Errors
///
/// Fails with `E_POINTER` when the call wrote none after all.
///
/// # Safety
///
/// `raw` is null or a reference to an object with the interface `T` that nobody else gives back.
#[inline]
pub unsafe fn from_abi<T: Interface>(raw: *mut c_void) -> Result<T> {
    const E_POINTER: HRESULT = HRESULT(0x8000_4003_u32 as i32);
    const { assert!(size_of::<Option<T>>() == size_of::<*mut c_void>(), "an interface wraps a NonNull") };
    // SAFETY: `T` wraps a pointer that is not null, so `Option<T>` is one that may be. The caller hands over the reference.
    unsafe { transmute_copy::<*mut c_void, Option<T>>(&raw) }.ok_or(Error::from_hresult(E_POINTER))
}

/// Ends a call that writes an interface to `result`.
///
/// What a failed call leaves there is no reference, so it is overwritten and not released.
///
/// # Errors
///
/// Fails when the call did.
///
/// # Safety
///
/// `result` is null or can be written.
#[inline]
pub unsafe fn written<T: Interface>(code: HRESULT, result: *mut Option<T>) -> Result<()> {
    if !code.is_ok() && !result.is_null() {
        // SAFETY: the caller promises it.
        unsafe { result.write(None) };
    }
    code.ok()
}

/// What every COM object has: a count of its references and a way to its other interfaces.
#[repr(transparent)]
pub struct IUnknown(NonNull<c_void>);

#[doc(hidden)]
#[repr(C)]
#[expect(non_snake_case, reason = "the names the written bindings use")]
pub struct IUnknown_Vtbl {
    pub QueryInterface: unsafe extern "system" fn(*mut c_void, *const GUID, *mut *mut c_void) -> HRESULT,
    pub AddRef: unsafe extern "system" fn(*mut c_void) -> u32,
    pub Release: unsafe extern "system" fn(*mut c_void) -> u32,
}

// SAFETY: a transparent pointer that is not null. The fields above are the three functions in the order of unknwn.h, and
// `Clone` and `Drop` below count.
unsafe impl Interface for IUnknown {
    type Vtable = IUnknown_Vtbl;
    const IID: GUID = GUID::from_u128(0x00000000_0000_0000_c000_000000000046);
}

impl Clone for IUnknown {
    #[inline]
    fn clone(&self) -> Self {
        // SAFETY: the object is alive because `self` holds a reference. The new one belongs to the result.
        unsafe { (self.vtable().AddRef)(self.as_raw()) };
        Self(self.0)
    }
}

impl Drop for IUnknown {
    #[inline]
    fn drop(&mut self) {
        // SAFETY: gives back the one reference this value holds. Nothing uses the pointer after it.
        unsafe { (self.vtable().Release)(self.as_raw()) };
    }
}

impl fmt::Debug for IUnknown {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        self.0.fmt(f)
    }
}

/// Says that every object with the interface `Self` has the interface `T` at the same address.
///
/// # Safety
///
/// `Self`'s table begins with the whole table of `T`.
pub unsafe trait Extends<T: Interface>: Interface {}

// SAFETY: a table begins with itself.
unsafe impl<T: Interface> Extends<T> for T {}

/// Compiles only if `T` extends `U`.
pub(crate) const fn extends<T: Extends<U>, U: Interface>() {}

/// The types a call takes through [`Param`]: interfaces and strings.
///
/// # Safety
///
/// `NULL` is null, and `abi` gives what `self` points to, for as long as `self` lives.
pub unsafe trait Pass {
    /// How Windows takes the value.
    type Abi;
    /// None at all.
    const NULL: Self::Abi;
    /// The value for the time of a call.
    fn abi(&self) -> Self::Abi;
}

// SAFETY: the address of the object, which this reference keeps alive.
unsafe impl<T: Interface> Pass for T {
    type Abi = *mut c_void;
    const NULL: *mut c_void = null_mut();

    #[inline(always)]
    fn abi(&self) -> *mut c_void {
        self.as_raw()
    }
}

// SAFETY: the pointer itself.
unsafe impl Pass for PCWSTR {
    type Abi = Self;
    const NULL: Self = Self::null();

    #[inline(always)]
    fn abi(&self) -> Self {
        *self
    }
}

// SAFETY: as above.
unsafe impl Pass for PCSTR {
    type Abi = Self;
    const NULL: Self = Self::null();

    #[inline(always)]
    fn abi(&self) -> Self {
        *self
    }
}

/// What can be given where a call wants a `T`: a reference to it or to something that extends it, or `None`.
///
/// # Safety
///
/// `abi` gives null or a `T` that is good for as long as `self` lives.
pub unsafe trait Param<T: Pass> {
    /// The value for the time of a call.
    fn abi(&self) -> T::Abi;
}

// SAFETY: null, or what the reference inside gives.
unsafe impl<T: Pass> Param<T> for Option<&T> {
    #[inline(always)]
    fn abi(&self) -> T::Abi {
        self.map_or(T::NULL, T::abi)
    }
}

// SAFETY: `U` extends `T`, so its object is a `T` at the same address, and the reference keeps it alive.
unsafe impl<T: Interface, U: Extends<T>> Param<T> for &U {
    #[inline(always)]
    fn abi(&self) -> *mut c_void {
        self.as_raw()
    }
}

/// The length of a slice as the type a call counts in.
///
/// # Panics
///
/// Panics when that type is too small.
#[inline]
pub fn count<T: TryFrom<usize>>(length: usize) -> T {
    #[cold]
    fn too_long(length: usize) -> ! {
        panic!("{length} elements are too many for one Windows call");
    }
    T::try_from(length).unwrap_or_else(|_| too_long(length))
}
