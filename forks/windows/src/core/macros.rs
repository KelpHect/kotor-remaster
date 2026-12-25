//! The shapes the written bindings are made of. Each `unsafe` that every binding needs stands here once.

/// Declares a function of a system library.
///
/// The compiler writes the import itself (`raw-dylib`), so no import library of the Windows SDK is needed.
macro_rules! import {
    ($library:literal $abi:literal fn $name:ident($($parameters:tt)*) $(-> $result:ty)?) => {
        #[link(name = $library, kind = "raw-dylib", modifiers = "+verbatim")]
        unsafe extern $abi {
            fn $name($($parameters)*) $(-> $result)?;
        }
    };
}

/// Declares a COM interface with its table, its id and what it extends, from the root down to its parent.
macro_rules! interface {
    ($name:ident, $table:ident, $id:literal $(, $($parents:ty),+)?) => {
        #[repr(transparent)]
        #[derive(Clone)]
        pub struct $name(windows_core::IUnknown);

        // SAFETY: `IUnknown` is a pointer that is never null and counts its references. `tools/windows/headers.py` compares
        // the id and the table, slot by slot, with Microsoft's headers.
        unsafe impl windows_core::Interface for $name {
            type Vtable = $table;
            const IID: windows_core::GUID = windows_core::GUID::from_u128($id);
        }

        // SAFETY: every table begins with that of `IUnknown`, through the field `base__`.
        unsafe impl windows_core::Extends<windows_core::IUnknown> for $name {}

        impl ::std::fmt::Debug for $name {
            #[inline]
            fn fmt(&self, f: &mut ::std::fmt::Formatter<'_>) -> ::std::fmt::Result {
                f.debug_tuple(stringify!($name)).field(&self.0).finish()
            }
        }
        $(windows_core::interface!(@extends $name, $($parents),+);)?
    };
    (@extends $name:ident, $parent:ty) => {
        windows_core::interface!(@one $name, $parent);

        impl ::std::ops::Deref for $name {
            type Target = $parent;

            #[inline(always)]
            fn deref(&self) -> &$parent {
                // SAFETY: both are transparent pointers to an object, and this one's table begins with the parent's.
                unsafe { &*::std::ptr::from_ref(self).cast() }
            }
        }
    };
    (@extends $name:ident, $grandparent:ty, $($parents:ty),+) => {
        windows_core::interface!(@one $name, $grandparent);
        windows_core::interface!(@extends $name, $($parents),+);
    };
    (@one $name:ident, $parent:ty) => {
        // SAFETY: the table begins with the field `base__`, which is the parent's table and begins with those of its parents.
        unsafe impl windows_core::Extends<$parent> for $name {}
    };
}

/// Lets any thread hold an interface.
macro_rules! free_threaded {
    ($name:ident) => {
        // SAFETY: Microsoft documents the objects of Direct3D 12 and DXGI as free-threaded: any thread may use them, and their
        // reference counts are atomic. The few functions that two threads may not call at once, such as recording into one
        // command list, are `unsafe`, and that rule is part of what their caller promises.
        unsafe impl Send for $name {}
        // SAFETY: as above.
        unsafe impl Sync for $name {}
    };
}

/// The operators of a set of flags.
macro_rules! flags {
    ($name:ident) => {
        impl $name {
            /// Whether all of `other` is set.
            #[inline]
            pub const fn contains(self, other: Self) -> bool {
                self.0 & other.0 == other.0
            }
        }

        impl ::std::ops::BitOr for $name {
            type Output = Self;

            #[inline]
            fn bitor(self, other: Self) -> Self {
                Self(self.0 | other.0)
            }
        }

        impl ::std::ops::BitAnd for $name {
            type Output = Self;

            #[inline]
            fn bitand(self, other: Self) -> Self {
                Self(self.0 & other.0)
            }
        }

        impl ::std::ops::BitOrAssign for $name {
            #[inline]
            fn bitor_assign(&mut self, other: Self) {
                self.0 |= other.0;
            }
        }

        impl ::std::ops::BitAndAssign for $name {
            #[inline]
            fn bitand_assign(&mut self, other: Self) {
                self.0 &= other.0;
            }
        }

        impl ::std::ops::Not for $name {
            type Output = Self;

            #[inline]
            fn not(self) -> Self {
                Self(!self.0)
            }
        }
    };
}

/// Gives a struct or union with every byte zero as its default.
macro_rules! zeroed {
    ($name:ident) => {
        impl Default for $name {
            #[inline]
            fn default() -> Self {
                // SAFETY: `tools/windows/bindings.py` writes this only for types whose fields all allow zero: numbers, raw
                // pointers, optional interfaces and functions, and records of these.
                unsafe { ::std::mem::zeroed() }
            }
        }
    };
}

pub(crate) use {flags, free_threaded, import, interface, zeroed};
