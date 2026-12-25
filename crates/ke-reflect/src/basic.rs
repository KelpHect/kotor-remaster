use std::array;
use std::collections::{BTreeMap, BTreeSet, VecDeque};
use std::sync::Arc;

use ke_math::{Quat, Vec2, Vec3, Vec4};

use crate::{DecodeError, Decoder, Encoder, Field, Fields, Kind, Limits, Reflect, Type};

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

                fn replace(&mut self, path: &[usize], input: &mut Decoder<'_>) -> Result<()> {
                    let mut parts = [$(self.$part),+];
                    parts.replace(path, input)?;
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

    fn replace(&mut self, path: &[usize], input: &mut Decoder<'_>) -> Result<()> {
        T::replace(self, path, input)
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

    fn replace(&mut self, path: &[usize], input: &mut Decoder<'_>) -> Result<()> {
        match self {
            _ if path.is_empty() => *self = Self::decode(input)?,
            Some(value) => value.replace(path, input)?,
            None => return Err(input.no_part()),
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

    fn replace(&mut self, path: &[usize], input: &mut Decoder<'_>) -> Result<()> {
        replace_item(self, path, input, |items, position| items.get_mut(position))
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

                fn replace(&mut self, path: &[usize], input: &mut Decoder<'_>) -> Result<()> {
                    replace_item(self, path, input, |items, position| items.get_mut(position))
                }
            }
        )+
    };
}

lists! { Vec VecDeque }

impl<T: Reflect + Ord> Reflect for BTreeSet<T> {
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
        let start = input.offset();
        let items: Vec<T> = items(input)?;
        let count = items.len();
        let set = Self::from_iter(items);
        if set.len() == count { Ok(set) } else { Err(input.error(start, "the same value is in the set twice")) }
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

    fn replace(&mut self, path: &[usize], input: &mut Decoder<'_>) -> Result<()> {
        replace_item(self, path, input, |map, position| map.values_mut().nth(position))
    }
}

/// The items of a list with its length before them.
fn items<T: Reflect>(input: &mut Decoder<'_>) -> Result<Vec<T>> {
    let count = input.count()?;
    input.inside(|input| {
        let mut items = Vec::with_capacity(count.min(RESERVE / size_of::<T>().max(1)));
        for _ in 0..count {
            items.push(T::decode(input)?);
        }
        Ok(items)
    })
}

fn replace_item<C: Reflect, T: Reflect>(
    items: &mut C,
    path: &[usize],
    input: &mut Decoder<'_>,
    find: impl FnOnce(&mut C, usize) -> Option<&mut T>,
) -> Result<()> {
    let [position, rest @ ..] = path else {
        *items = C::decode(input)?;
        return Ok(());
    };
    find(items, *position).ok_or_else(|| input.no_part())?.replace(rest, input)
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

                fn replace(&mut self, path: &[usize], input: &mut Decoder<'_>) -> Result<()> {
                    match path {
                        [] => *self = Self::decode(input)?,
                        $([$position, rest @ ..] => self.$position.replace(rest, input)?,)+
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
