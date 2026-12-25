//! What the views of GFF files are made of: plain structs whose fields say themselves how they are read.
//!
//! A field that is missing or has another type gets the value it has in the original in that case. That is a constant in
//! the call that reads it, or else what the constructor of the object has set.

use ke_math::{Vec2, Vec3};

use crate::gff::{LocString, Struct};
use crate::{CodePage, ResRef};

/// A type that a field of a GFF file can have.
pub(crate) trait Field: Sized {
    fn get(from: &Struct, label: &str, page: CodePage) -> Option<Self>;
}

/// A struct that is read from a struct of a GFF file.
pub(crate) trait View: Sized {
    fn view(from: &Struct, page: CodePage) -> Self;
}

macro_rules! view {
    ($($(#[$meta:meta])* pub struct $name:ident {
        $($(#[$doc:meta])* $field:ident: $type:ty = $read:expr,)+
    })+) => {
        $(
            $(#[$meta])*
            #[derive(Clone, Debug, PartialEq)]
            pub struct $name {
                $($(#[$doc])* pub $field: $type,)+
            }

            impl $name {
                /// Reads the fields from a struct of a file whose texts are in this code page.
                pub fn read(from: &$crate::gff::Struct, page: $crate::CodePage) -> Self {
                    Self { $($field: $read(from, page),)+ }
                }
            }

            impl $crate::view::View for $name {
                fn view(from: &$crate::gff::Struct, page: $crate::CodePage) -> Self {
                    Self::read(from, page)
                }
            }
        )+
    };
}

pub(crate) use view;

macro_rules! numbers {
    ($($name:ident)+) => {
        $(
            impl Field for $name {
                fn get(from: &Struct, label: &str, _: CodePage) -> Option<Self> {
                    from.$name(label)
                }
            }
        )+
    };
}

numbers! { u8 i8 u16 i16 u32 i32 u64 f32 }

impl Field for bool {
    fn get(from: &Struct, label: &str, _: CodePage) -> Option<Self> {
        from.u8(label).map(|flag| flag != 0)
    }
}

impl Field for String {
    fn get(from: &Struct, label: &str, page: CodePage) -> Option<Self> {
        let text = from.string(label)?;
        let length = text.iter().position(|byte| *byte == 0).unwrap_or(text.len());
        Some(page.decode(&text[..length]))
    }
}

impl Field for ResRef {
    fn get(from: &Struct, label: &str, _: CodePage) -> Option<Self> {
        from.resref(label)
    }
}

impl Field for LocString {
    fn get(from: &Struct, label: &str, _: CodePage) -> Option<Self> {
        from.loc_string(label).cloned()
    }
}

impl Field for Vec3 {
    fn get(from: &Struct, label: &str, _: CodePage) -> Option<Self> {
        from.vec3(label)
    }
}

/// A colour: red, green and blue.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct Rgb(pub [u8; 3]);

impl Field for Rgb {
    fn get(from: &Struct, label: &str, _: CodePage) -> Option<Self> {
        let [red, green, blue, _] = from.u32(label)?.to_le_bytes();
        Some(Self([red, green, blue]))
    }
}

/// The field, or the default of its type.
pub(crate) fn field<T: Field + Default>(label: &str) -> impl Fn(&Struct, CodePage) -> T {
    move |from, page| T::get(from, label, page).unwrap_or_default()
}

/// The field, or `default`.
pub(crate) fn field_or<T: Field + Clone>(label: &str, default: T) -> impl Fn(&Struct, CodePage) -> T {
    move |from, page| T::get(from, label, page).unwrap_or_else(|| default.clone())
}

/// The field, if it is there.
pub(crate) fn optional<T: Field>(label: &str) -> impl Fn(&Struct, CodePage) -> Option<T> {
    move |from, page| T::get(from, label, page)
}

/// A number that stands for nothing when it is `none` or missing.
pub(crate) fn unless<T: Field + PartialEq>(label: &str, none: T) -> impl Fn(&Struct, CodePage) -> Option<T> {
    move |from, page| T::get(from, label, page).filter(|value| *value != none)
}

/// A yes or no that is stored as a number of the type `T`.
pub(crate) fn flag<T: Field + Default + PartialEq>(label: &str) -> impl Fn(&Struct, CodePage) -> bool {
    move |from, page| field::<T>(label)(from, page) != T::default()
}

/// Several fields that belong together, each with the default of its type.
pub(crate) fn fields<T: Field + Default, const N: usize>(labels: [&str; N]) -> impl Fn(&Struct, CodePage) -> [T; N] {
    move |from, page| labels.map(|label| T::get(from, label, page).unwrap_or_default())
}

pub(crate) fn vec2(labels: [&str; 2]) -> impl Fn(&Struct, CodePage) -> Vec2 {
    move |from, page| Vec2::from_array(fields(labels)(from, page))
}

pub(crate) fn vec3(labels: [&str; 3]) -> impl Fn(&Struct, CodePage) -> Vec3 {
    move |from, page| Vec3::from_array(fields(labels)(from, page))
}

/// A direction of length 1. The original has `without` where a file gives none.
pub(crate) fn direction(labels: [&str; 3], without: Vec3) -> impl Fn(&Struct, CodePage) -> Vec3 {
    move |from, page| vec3(labels)(from, page).try_normalize().unwrap_or(without)
}

/// The structs of a list.
pub(crate) fn list<T: View>(label: &str) -> impl Fn(&Struct, CodePage) -> Vec<T> {
    move |from, page| from.list(label).iter().map(|item| T::view(item, page)).collect()
}

/// The structs of a list that have this number. The original skips all others.
pub(crate) fn numbered<T: View>(label: &str, id: u32) -> impl Fn(&Struct, CodePage) -> Vec<T> {
    move |from, page| from.list(label).iter().filter(|item| item.id == id).map(|item| T::view(item, page)).collect()
}

/// The one field of every struct in a list. A struct without it counts as well, so that the others keep their places.
pub(crate) fn list_of<T: Field + Default>(label: &str, field: &str) -> impl Fn(&Struct, CodePage) -> Vec<T> {
    move |from, page| from.list(label).iter().map(|item| T::get(item, field, page).unwrap_or_default()).collect()
}

/// The struct in a field, if there is one.
pub(crate) fn inner<T: View>(label: &str) -> impl Fn(&Struct, CodePage) -> Option<T> {
    move |from, page| from.structure(label).map(|inner| T::view(inner, page))
}

/// The struct in a field, with nothing but defaults when there is none.
pub(crate) fn inner_or_default<T: View>(label: &str) -> impl Fn(&Struct, CodePage) -> T {
    move |from, page| {
        from.structure(label).map_or_else(|| T::view(&Struct::default(), page), |inner| T::view(inner, page))
    }
}

/// Fields of the same struct that belong together.
pub(crate) fn part<T: View>() -> impl Fn(&Struct, CodePage) -> T {
    T::view
}
