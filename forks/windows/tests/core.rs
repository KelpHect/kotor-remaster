//! The hand-written part, on an object that counts what is done to it.
#![expect(non_snake_case, reason = "the names of COM")]

use std::ffi::c_void;
use std::ptr::null_mut;
use std::sync::atomic::{AtomicU32, Ordering};

use windows::core::{BOOL, Error, GUID, HRESULT, HSTRING, IUnknown, IUnknown_Vtbl, Interface, Param, Result};
use windows::core::{from_abi, written};

const E_NOINTERFACE: HRESULT = HRESULT(0x8000_4002_u32 as i32);

/// An object with no interface but `IUnknown`. It lives on the stack, so its last release frees nothing.
#[repr(C)]
struct Object {
    table: &'static IUnknown_Vtbl,
    references: AtomicU32,
}

static TABLE: IUnknown_Vtbl = IUnknown_Vtbl { QueryInterface, AddRef, Release };

impl Object {
    /// The object with one reference, which the caller hands to an interface.
    fn new() -> Self {
        Self { table: &TABLE, references: AtomicU32::new(1) }
    }

    fn raw(&self) -> *mut c_void {
        std::ptr::from_ref(self).cast_mut().cast()
    }

    fn references(&self) -> u32 {
        self.references.load(Ordering::SeqCst)
    }
}

unsafe extern "system" fn QueryInterface(this: *mut c_void, id: *const GUID, result: *mut *mut c_void) -> HRESULT {
    // SAFETY: the crate passes the object, an id and a place for one pointer.
    unsafe {
        if *id != IUnknown::IID {
            // Some objects leave rubbish behind when they refuse.
            *result = this;
            return E_NOINTERFACE;
        }
        AddRef(this);
        *result = this;
    }
    HRESULT(0)
}

unsafe extern "system" fn AddRef(this: *mut c_void) -> u32 {
    // SAFETY: `this` is the object of the test, which outlives its interfaces.
    unsafe { &*this.cast::<Object>() }.references.fetch_add(1, Ordering::SeqCst) + 1
}

unsafe extern "system" fn Release(this: *mut c_void) -> u32 {
    // SAFETY: as above.
    unsafe { &*this.cast::<Object>() }.references.fetch_sub(1, Ordering::SeqCst) - 1
}

/// An interface the object doesn't have.
#[repr(transparent)]
#[derive(Clone, Debug)]
struct Other(IUnknown);

// SAFETY: a wrapper of `IUnknown`, which has the table named here. No object of these tests has the id.
unsafe impl Interface for Other {
    type Vtable = IUnknown_Vtbl;
    const IID: GUID = GUID::from_u128(0x12345678_9abc_def0_0123_456789abcdef);
}

#[test]
fn clones_count_and_drops_give_back() {
    let object = Object::new();
    // SAFETY: the object's first reference belongs to nobody else.
    let first: IUnknown = unsafe { from_abi(object.raw()) }.expect("not null");
    assert_eq!(object.references(), 1, "taking a reference over doesn't count it again");
    let second = first.clone();
    assert_eq!(object.references(), 2);
    assert_eq!(second.as_raw(), object.raw());
    drop(first);
    assert_eq!(object.references(), 1);
    drop(second);
    assert_eq!(object.references(), 0);
}

#[test]
fn a_cast_is_a_reference_of_its_own() {
    let object = Object::new();
    // SAFETY: as above.
    let first: IUnknown = unsafe { from_abi(object.raw()) }.expect("not null");
    let second: IUnknown = first.cast().expect("every object has IUnknown");
    assert_eq!(object.references(), 2);
    drop((first, second));
    assert_eq!(object.references(), 0);
}

#[test]
fn a_refused_cast_takes_nothing() {
    let object = Object::new();
    // SAFETY: as above.
    let first: IUnknown = unsafe { from_abi(object.raw()) }.expect("not null");
    let error = first.cast::<Other>().expect_err("the object doesn't have it");
    assert_eq!(error.code(), E_NOINTERFACE);
    drop(first);
    assert_eq!(object.references(), 0, "what the object wrote beside the error is not a reference");
}

#[test]
fn success_without_an_object_is_an_error() {
    // SAFETY: null is allowed.
    let error = unsafe { from_abi::<IUnknown>(null_mut()) }.expect_err("nothing was written");
    assert_eq!(error.code(), HRESULT(0x8000_4003_u32 as i32));
}

#[test]
fn what_a_failed_call_leaves_is_not_released() {
    let object = Object::new();
    // SAFETY: as above.
    let mut result: Option<IUnknown> = unsafe { from_abi(object.raw()) }.ok();
    // SAFETY: `result` can be written.
    assert!(unsafe { written(HRESULT(1), &mut result) }.is_ok());
    assert!(result.is_some(), "a success keeps what the call wrote");
    // SAFETY: as above.
    assert!(unsafe { written(E_NOINTERFACE, &mut result) }.is_err());
    assert!(result.is_none());
    assert_eq!(object.references(), 1, "nobody owns what was left there");
    // SAFETY: null is allowed: the caller only wanted to know whether the call works.
    assert!(unsafe { written::<IUnknown>(E_NOINTERFACE, null_mut()) }.is_err());
}

#[test]
fn a_parameter_is_the_address_or_null() {
    let object = Object::new();
    // SAFETY: as above.
    let interface: IUnknown = unsafe { from_abi(object.raw()) }.expect("not null");
    assert_eq!(Param::<IUnknown>::abi(&&interface), object.raw());
    assert_eq!(Param::<IUnknown>::abi(&Some(&interface)), object.raw());
    assert_eq!(Param::<IUnknown>::abi(&None), null_mut());
    assert_eq!(object.references(), 1, "a call borrows its parameters");
}

#[test]
fn errors_print_what_windows_says_and_the_code() {
    let denied = Error::from_hresult(HRESULT(0x8007_0005_u32 as i32));
    assert!(!denied.message().is_empty() && denied.message().trim() == denied.message(), "{denied}");
    assert_eq!(denied.to_string(), format!("{} (0x80070005)", denied.message()));
    let unknown = Error::from_hresult(HRESULT(0x8f12_3456_u32 as i32));
    assert_eq!(unknown.to_string(), "(0x8F123456)");
    assert_eq!(format!("{:?}", unknown.code()), "HRESULT(0x8F123456)");
    assert_eq!(format!("{:?}", HSTRING::from("a\"b")), r#""a\"b""#);
}

#[test]
fn a_false_call_reports_the_last_error() {
    #[link(name = "kernel32.dll", kind = "raw-dylib", modifiers = "+verbatim")]
    unsafe extern "system" {
        safe fn SetLastError(code: u32);
    }
    SetLastError(5);
    assert_eq!(BOOL(0).ok().map_err(|error| error.code()), Err(HRESULT(0x8007_0005_u32 as i32)));
    assert_eq!(BOOL(-1).ok(), Ok(()), "anything but zero is true");
    // A call that fails without a reason must not look like a success.
    SetLastError(0);
    assert_eq!(BOOL(0).ok().map_err(|error| error.code()), Err(HRESULT(0x8000_4005_u32 as i32)));
}

#[test]
fn only_negative_codes_are_failures() {
    assert_eq!(HRESULT(0).ok(), Ok(()));
    assert_eq!(HRESULT(1).ok(), Ok(()), "S_FALSE is a kind of success");
    assert_eq!(HRESULT(-1).ok().map_err(|error| error.code()), Err(HRESULT(-1)));
}

#[test]
fn results_are_no_larger_than_what_windows_returns() {
    assert_eq!(size_of::<Result<()>>(), size_of::<HRESULT>());
    assert_eq!(size_of::<Option<IUnknown>>(), size_of::<*mut c_void>());
}
