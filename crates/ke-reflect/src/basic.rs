use std::array;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

use ke_math::{Quat, Vec2, Vec3, Vec4};

use crate::{DecodeError, Decoder, Edit, Encoder, Field, Fields, Kind, Limits, Reflect, Type};

type Result<T> = std::result::Result<T, DecodeError>;

/// Memory to reserve for a list before its items are read, in bytes. The rest grows with what really arrives.
const RESERVE: usize = 1 << 16;

impl Reflect for bool {
    fn describe() -> &'static Type {
        const { &Type::unnamed(Kind::Bool) }
    }

    #[inline]
    fn encode(&self, out: &mut Encoder) {
        out.byte((*self).into());
    }

    #[inline]
    fn decode(input: &mut Decoder<'_>) -> Result<Self> {
        let start = input.offset();
        match input.byte()? {
            0 => Ok(false),
            1 => Ok(true),
            byte => Err(input.error(start, format!("{byte} is neither true nor false"))),
        }
    }
}

impl Reflect for u8 {
    const NUMBERS: bool = true;

    fn describe() -> &'static Type {
        const { &Type::unnamed(Kind::Unsigned { bits: 8 }) }
    }

    #[inline]
    fn encode(&self, out: &mut Encoder) {
        out.byte(*self);
    }

    #[inline]
    fn decode(input: &mut Decoder<'_>) -> Result<Self> {
        input.byte()
    }
}

impl Reflect for i8 {
    const NUMBERS: bool = true;

    fn describe() -> &'static Type {
        const { &Type::unnamed(Kind::Signed { bits: 8 }) }
    }

    #[inline]
    fn encode(&self, out: &mut Encoder) {
        out.byte(self.cast_unsigned());
    }

    #[inline]
    fn decode(input: &mut Decoder<'_>) -> Result<Self> {
        Ok(input.byte()?.cast_signed())
    }
}

macro_rules! whole_numbers {
    ($($kind:ident $method:ident: $($ty:ident)+;)+) => {
        $($(
            impl Reflect for $ty {
                const NUMBERS: bool = true;

                fn describe() -> &'static Type {
                    const { &Type::unnamed(Kind::$kind { bits: $ty::BITS }) }
                }

                #[inline]
                fn encode(&self, out: &mut Encoder) {
                    out.$method((*self).into());
                }

                #[inline]
                fn decode(input: &mut Decoder<'_>) -> Result<Self> {
                    let start = input.offset();
                    let value = input.$method()?;
                    Self::try_from(value).map_err(|_| {
                        input.error(start, format!("{value} is outside of {} to {}", Self::MIN, Self::MAX))
                    })
                }
            }
        )+)+
    };
}

whole_numbers! {
    Unsigned unsigned: u16 u32 u64;
    Signed signed: i16 i32 i64;
}

macro_rules! floats {
    ($($ty:ident $kind:ident)+) => {
        $(
            impl Reflect for $ty {
                const NUMBERS: bool = true;

                fn describe() -> &'static Type {
                    const { &Type::unnamed(Kind::$kind) }
                }

                #[inline]
                fn encode(&self, out: &mut Encoder) {
                    out.bytes(&self.to_le_bytes());
                }

                #[inline]
                fn decode(input: &mut Decoder<'_>) -> Result<Self> {
                    input.array().map(Self::from_le_bytes)
                }
            }
        )+
    };
}

floats! { f32 F32 f64 F64 }

macro_rules! vectors {
    ($($ty:ident($($part:ident),+) $length:literal)+) => {
        $(
            impl Reflect for $ty {
                const NUMBERS: bool = true;

                fn describe() -> &'static Type {
                    const { &Type::unnamed(Kind::Array { item: f32::describe, length: $length }) }
                }

                #[inline]
                fn encode(&self, out: &mut Encoder) {
                    [$(self.$part),+].encode(out);
                }

                #[inline]
                fn decode(input: &mut Decoder<'_>) -> Result<Self> {
                    let [$($part),+] = Reflect::decode(input)?;
                    Ok(Self { $($part),+ })
                }

                fn edit(&mut self, path: &[usize], edit: Edit, input: &mut Decoder<'_>) -> Result<()> {
                    let mut parts = [$(self.$part),+];
                    parts.edit(path, edit, input)?;
                    [$(self.$part),+] = parts;
                    Ok(())
                }
            }
        )+
    };
}

vectors! {
    Vec2(x, y) 2
    Vec3(x, y, z) 3
    Vec4(x, y, z, w) 4
    Quat(x, y, z, w) 4
}

macro_rules! texts {
    ($($ty:ty)+) => {
        $(
            impl Reflect for $ty {
                fn describe() -> &'static Type {
                    const { &Type::unnamed(Kind::Text) }
                }

                #[inline]
                fn encode(&self, out: &mut Encoder) {
                    out.text(self);
                }

                #[inline]
                fn decode(input: &mut Decoder<'_>) -> Result<Self> {
                    input.text().map(Self::from)
                }
            }
        )+
    };
}

texts! { String Box<str> Arc<str> }

/// Nothing: what a command answers that has nothing to say.
impl Reflect for () {
    fn describe() -> &'static Type {
        const { &Type::unnamed(Kind::Struct(Fields { named: true, stored: &[], rebuilt: &[] })) }
    }

    fn encode(&self, _: &mut Encoder) {}

    fn decode(_: &mut Decoder<'_>) -> Result<Self> {
        Ok(())
    }
}

impl<T: Reflect> Reflect for Box<T> {
    const NUMBERS: bool = T::NUMBERS;

    fn describe() -> &'static Type {
        T::describe()
    }

    #[inline]
    fn encode(&self, out: &mut Encoder) {
        T::encode(self, out);
    }

    #[inline]
    fn decode(input: &mut Decoder<'_>) -> Result<Self> {
        input.inside(T::decode).map(Self::new)
    }

    fn edit(&mut self, path: &[usize], edit: Edit, input: &mut Decoder<'_>) -> Result<()> {
        T::edit(self, path, edit, input)
    }
}

/// Stored like the value itself. What several places share comes back as one copy for each of them.
impl<T: Reflect> Reflect for Arc<T> {
    const NUMBERS: bool = T::NUMBERS;

    fn describe() -> &'static Type {
        T::describe()
    }

    #[inline]
    fn encode(&self, out: &mut Encoder) {
        T::encode(self, out);
    }

    #[inline]
    fn decode(input: &mut Decoder<'_>) -> Result<Self> {
        input.inside(T::decode).map(Self::new)
    }

    /// Gives this place a changed copy. The others keep the old value.
    fn edit(&mut self, path: &[usize], edit: Edit, input: &mut Decoder<'_>) -> Result<()> {
        let bytes = crate::binary::to_bytes(&**self);
        let mut copy = T::decode(&mut Decoder::new(&bytes))?;
        copy.edit(path, edit, input)?;
        *self = Self::new(copy);
        Ok(())
    }
}

impl<T: Reflect> Reflect for Option<T> {
    const NUMBERS: bool = T::NUMBERS;

    fn describe() -> &'static Type {
        const { &Type::unnamed(Kind::Option(T::describe)) }
    }

    #[inline]
    fn encode(&self, out: &mut Encoder) {
        out.byte(self.is_some().into());
        if let Some(value) = self {
            value.encode(out);
        }
    }

    #[inline]
    fn decode(input: &mut Decoder<'_>) -> Result<Self> {
        bool::decode(input)?.then(|| T::decode(input)).transpose()
    }

    fn edit(&mut self, path: &[usize], edit: Edit, input: &mut Decoder<'_>) -> Result<()> {
        match (path, self) {
            ([], this) if edit == Edit::Replace => *this = Self::decode(input)?,
            ([_, ..], Some(value)) => value.edit(path, edit, input)?,
            _ => return Err(input.no_part()),
        }
        Ok(())
    }
}

impl<T: Reflect, const N: usize> Reflect for [T; N] {
    const NUMBERS: bool = T::NUMBERS;

    fn describe() -> &'static Type {
        const { &Type::unnamed(Kind::Array { item: T::describe, length: N }) }
    }

    #[inline]
    fn encode(&self, out: &mut Encoder) {
        for item in self {
            item.encode(out);
        }
    }

    #[inline]
    fn decode(input: &mut Decoder<'_>) -> Result<Self> {
        let mut failure = None;
        let items = array::from_fn(|_| match failure {
            None => T::decode(input).map_err(|error| failure = Some(error)).ok(),
            Some(_) => None,
        });
        match failure {
            None => Ok(items.map(|item| item.expect("every item was read"))),
            Some(error) => Err(error),
        }
    }

    fn edit(&mut self, path: &[usize], edit: Edit, input: &mut Decoder<'_>) -> Result<()> {
        match path {
            [] if edit == Edit::Replace => *self = Self::decode(input)?,
            [position, rest @ ..] if !(rest.is_empty() && edit != Edit::Replace) => {
                self.get_mut(*position).ok_or_else(|| input.no_part())?.edit(rest, edit, input)?;
            }
            _ => return Err(input.no_part()),
        }
        Ok(())
    }
}

macro_rules! lists {
    ($($ty:ident)+) => {
        $(
            impl<T: Reflect> Reflect for $ty<T> {
                const NUMBERS: bool = T::NUMBERS;

                fn describe() -> &'static Type {
                    const { &Type::unnamed(Kind::List(T::describe)) }
                }

                #[inline]
                fn encode(&self, out: &mut Encoder) {
                    out.count(self.len());
                    for item in self {
                        item.encode(out);
                    }
                }

                #[inline]
                fn decode(input: &mut Decoder<'_>) -> Result<Self> {
                    items(input).map(Self::from)
                }

                fn edit(&mut self, path: &[usize], edit: Edit, input: &mut Decoder<'_>) -> Result<()> {
                    match (path, edit) {
                        ([], Edit::Replace) => *self = Self::decode(input)?,
                        ([position], Edit::Insert) if *position <= self.len() => {
                            self.insert(*position, T::decode(input)?);
                        }
                        ([position], Edit::Remove) if *position < self.len() => drop(self.remove(*position)),
                        ([position, rest @ ..], _) if *position < self.len() => {
                            self[*position].edit(rest, edit, input)?;
                        }
                        _ => return Err(input.no_part()),
                    }
                    Ok(())
                }
            }
        )+
    };
}

lists! { Vec VecDeque }

impl<T: Reflect + Ord> Reflect for BTreeSet<T> {
    fn describe() -> &'static Type {
        const { &Type::unnamed(Kind::Set(T::describe)) }
    }

    #[inline]
    fn encode(&self, out: &mut Encoder) {
        out.count(self.len());
        for item in self {
            item.encode(out);
        }
    }

    #[inline]
    fn decode(input: &mut Decoder<'_>) -> Result<Self> {
        let start = input.offset();
        let items: Vec<T> = items(input)?;
        let count = items.len();
        let set = Self::from_iter(items);
        if set.len() == count { Ok(set) } else { Err(input.error(start, "the same value is in the set twice")) }
    }

    fn edit(&mut self, path: &[usize], edit: Edit, input: &mut Decoder<'_>) -> Result<()> {
        let done = match (path, edit) {
            ([], Edit::Replace) => {
                *self = Self::decode(input)?;
                true
            }
            ([_], Edit::Insert) => self.insert(T::decode(input)?),
            ([_], Edit::Remove) => self.remove(&T::decode(input)?),
            _ => false,
        };
        if done { Ok(()) } else { Err(input.no_part()) }
    }
}

impl<K: Reflect + Ord, V: Reflect> Reflect for BTreeMap<K, V> {
    fn describe() -> &'static Type {
        const { &Type::unnamed(Kind::Map { key: K::describe, value: V::describe }) }
    }

    #[inline]
    fn encode(&self, out: &mut Encoder) {
        out.count(self.len());
        for (key, value) in self {
            key.encode(out);
            value.encode(out);
        }
    }

    #[inline]
    fn decode(input: &mut Decoder<'_>) -> Result<Self> {
        let start = input.offset();
        let entries: Vec<(K, V)> = items(input)?;
        let count = entries.len();
        let map = Self::from_iter(entries);
        if map.len() == count { Ok(map) } else { Err(input.error(start, "the same key is in the map twice")) }
    }

    fn edit(&mut self, path: &[usize], edit: Edit, input: &mut Decoder<'_>) -> Result<()> {
        match (path, edit) {
            ([], Edit::Replace) => *self = Self::decode(input)?,
            ([_], Edit::Insert) => {
                let (key, value) = Reflect::decode(input)?;
                if self.contains_key(&key) {
                    return Err(input.no_part());
                }
                self.insert(key, value);
            }
            ([_], Edit::Remove) => {
                self.remove(&K::decode(input)?).ok_or_else(|| input.no_part())?;
            }
            ([position, rest @ ..], _) => {
                self.values_mut().nth(*position).ok_or_else(|| input.no_part())?.edit(rest, edit, input)?;
            }
            _ => return Err(input.no_part()),
        }
        Ok(())
    }
}

/// The items of a list with its length before them.
fn items<T: Reflect>(input: &mut Decoder<'_>) -> Result<Vec<T>> {
    // The count of items is checked against the bytes that are left, so each item has to take some.
    const { assert!(size_of::<T>() > 0, "a list of values without content can't be stored; store their number") };
    let count = input.count()?;
    input.inside(|input| {
        let mut items = Vec::with_capacity(count.min(RESERVE / size_of::<T>().max(1)));
        for _ in 0..count {
            items.push(T::decode(input)?);
        }
        Ok(items)
    })
}

macro_rules! tuples {
    ($($($ty:ident $position:tt),+;)+) => {
        $(
            impl<$($ty: Reflect),+> Reflect for ($($ty,)+) {
                fn describe() -> &'static Type {
                    const {
                        &Type::unnamed(Kind::Struct(Fields {
                            named: false,
                            stored: &[$(Field {
                                name: stringify!($position),
                                docs: "",
                                describe: $ty::describe,
                                unit: "",
                                limits: Limits { min: None, max: None },
                                default: None,
                                since: 1,
                            }),+],
                            rebuilt: &[],
                        }))
                    }
                }

                #[inline]
                fn encode(&self, out: &mut Encoder) {
                    $(self.$position.encode(out);)+
                }

                #[inline]
                fn decode(input: &mut Decoder<'_>) -> Result<Self> {
                    Ok(($($ty::decode(input)?,)+))
                }

                fn edit(&mut self, path: &[usize], edit: Edit, input: &mut Decoder<'_>) -> Result<()> {
                    match path {
                        [] if edit == Edit::Replace => *self = Self::decode(input)?,
                        $([$position, rest @ ..] => self.$position.edit(rest, edit, input)?,)+
                        _ => return Err(input.no_part()),
                    }
                    Ok(())
                }
            }
        )+
    };
}

tuples! {
    A 0, B 1;
    A 0, B 1, C 2;
    A 0, B 1, C 2, D 3;
}
