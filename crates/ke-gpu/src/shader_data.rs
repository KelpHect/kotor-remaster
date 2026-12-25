use ke_math::{Mat4, Quat, Vec2, Vec3, Vec4};

use crate::{SamplerIndex, ViewIndex};

/// Values a shader reads from constants.
///
/// They lie the way HLSL lays out a constant buffer: rows of 16 bytes, and nothing crosses from one row into the next
/// unless it starts one. Structs get this trait from [`shader_data!`](crate::shader_data).
///
/// `[f32; 2]` to `[f32; 4]`, and the same of `u32` and `i32`, are HLSL's vectors such as `float2`.
pub trait ShaderData {
    /// Bytes from its first value to the end of its last.
    const SIZE: usize;
    /// Whether it always starts a row, as structs, matrices and arrays do.
    const STARTS_ROW: bool = false;

    /// Writes the values to `bytes`, which are [`SIZE`](Self::SIZE) long. Gaps between values are left as they are.
    fn write(&self, bytes: &mut [u8]);
}

/// Where a value goes when the one before it ends at `end`.
#[doc(hidden)]
pub const fn place<T: ShaderData>(end: usize) -> usize {
    if T::STARTS_ROW || end % 16 + T::SIZE > 16 { end.next_multiple_of(16) } else { end }
}

/// Defines structs that shaders read as constants, with the layout of the HLSL struct with the same members.
///
/// ```
/// ke_gpu::shader_data! {
///     /// What `blur.cs.hlsl` calls `Push`.
///     pub struct Blur {
///         /// `uint2 size;`
///         pub size: [u32; 2],
///         /// `float3 tint;` doesn't fit into the rest of the row, so it starts the next one.
///         pub tint: [f32; 3],
///     }
/// }
/// assert_eq!(<Blur as ke_gpu::ShaderData>::SIZE, 28);
/// ```
#[macro_export]
macro_rules! shader_data {
    ($($(#[$doc:meta])* $visible:vis struct $name:ident {
        $($(#[$field_doc:meta])* $field_visible:vis $field:ident: $type:ty),* $(,)?
    })*) => {$(
        $(#[$doc])*
        #[derive(Clone, Copy, Debug)]
        $visible struct $name { $($(#[$field_doc])* $field_visible $field: $type),* }

        impl $crate::ShaderData for $name {
            const SIZE: usize = {
                let end = 0;
                $(let end = $crate::place::<$type>(end) + <$type as $crate::ShaderData>::SIZE;)*
                end
            };
            const STARTS_ROW: bool = true;

            fn write(&self, bytes: &mut [u8]) {
                let end = 0;
                $(
                    let start = $crate::place::<$type>(end);
                    let end = start + <$type as $crate::ShaderData>::SIZE;
                    $crate::ShaderData::write(&self.$field, &mut bytes[start..end]);
                )*
                let _ = end;
            }
        }
    )*};
}

macro_rules! numbers {
    ($($type:ty),*) => {$(
        impl ShaderData for $type {
            const SIZE: usize = 4;

            fn write(&self, bytes: &mut [u8]) {
                bytes.copy_from_slice(&self.to_le_bytes());
            }
        }

        vectors!($type: 2, 3, 4);
    )*};
}

macro_rules! vectors {
    ($type:ty: $($length:literal),*) => {$(
        impl ShaderData for [$type; $length] {
            const SIZE: usize = 4 * $length;

            fn write(&self, bytes: &mut [u8]) {
                for (bytes, value) in bytes.as_chunks_mut().0.iter_mut().zip(self) {
                    *bytes = value.to_le_bytes();
                }
            }
        }
    )*};
}

numbers!(f32, u32, i32);

/// Types that are written as another one.
macro_rules! same_as {
    ($($type:ty as $plain:ty, |$value:ident| $convert:expr;)*) => {$(
        impl ShaderData for $type {
            const SIZE: usize = <$plain>::SIZE;

            fn write(&self, bytes: &mut [u8]) {
                let $value = self;
                <$plain as ShaderData>::write(&$convert, bytes);
            }
        }
    )*};
}

same_as! {
    ViewIndex as u32, |index| index.raw();
    SamplerIndex as u32, |index| index.raw();
    bool as u32, |value| u32::from(*value);
    Vec2 as [f32; 2], |v| v.to_array();
    Vec3 as [f32; 3], |v| v.to_array();
    Vec4 as [f32; 4], |v| v.to_array();
    Quat as [f32; 4], |q| [q.x, q.y, q.z, q.w];
}

/// `float4x4`, for `mul(matrix, column_vector)`.
impl ShaderData for Mat4 {
    const SIZE: usize = 64;
    const STARTS_ROW: bool = true;

    fn write(&self, bytes: &mut [u8]) {
        for (bytes, value) in bytes.as_chunks_mut().0.iter_mut().zip(self.to_cols_array()) {
            *bytes = value.to_le_bytes();
        }
    }
}

/// Every element of an array starts a row, whatever its size.
impl<const LENGTH: usize> ShaderData for [Vec4; LENGTH] {
    const SIZE: usize = 16 * LENGTH;
    const STARTS_ROW: bool = true;

    fn write(&self, bytes: &mut [u8]) {
        for (bytes, value) in bytes.as_chunks_mut::<16>().0.iter_mut().zip(self) {
            value.write(bytes);
        }
    }
}

/// Nothing: for shaders without constants.
impl ShaderData for () {
    const SIZE: usize = 0;

    fn write(&self, _: &mut [u8]) {}
}

#[cfg(test)]
mod tests {
    use super::*;

    crate::shader_data! {
        struct Inner {
            a: f32,
            b: f32,
        }

        struct Outer {
            size: [f32; 2],
            tint: Vec3,
            after_tint: f32,
            inner: Inner,
            after_struct: u32,
            rows: [Vec4; 2],
            matrix: Mat4,
            flag: bool,
            last: [u32; 4],
        }
    }

    /// The offsets are those that dxc prints for the same struct.
    #[test]
    fn members_lie_where_the_shader_compiler_puts_them() {
        let value = Outer {
            size: [1.0, 2.0],
            tint: Vec3::new(3.0, 4.0, 5.0),
            after_tint: 6.0,
            inner: Inner { a: 7.0, b: 8.0 },
            after_struct: 9,
            rows: [Vec4::splat(10.0), Vec4::splat(11.0)],
            matrix: Mat4::from_cols(Vec4::splat(12.0), Vec4::splat(13.0), Vec4::splat(14.0), Vec4::splat(15.0)),
            flag: true,
            last: [16, 17, 18, 19],
        };
        let mut bytes = [0; Outer::SIZE];
        value.write(&mut bytes);
        let float = |at: usize| f32::from_le_bytes(bytes[at..at + 4].try_into().expect("four bytes"));
        let word = |at: usize| u32::from_le_bytes(bytes[at..at + 4].try_into().expect("four bytes"));
        assert_eq!([0, 4, 16, 20, 24, 28].map(float), [1.0, 2.0, 3.0, 4.0, 5.0, 6.0]);
        assert_eq!([8, 12].map(word), [0, 0], "the vector of three starts the next row");
        assert_eq!([32, 36].map(float), [7.0, 8.0]);
        assert_eq!(word(40), 9, "a struct doesn't fill its last row");
        assert_eq!([48, 64, 80, 96, 112, 128].map(float), [10.0, 11.0, 12.0, 13.0, 14.0, 15.0]);
        assert_eq!(word(144), 1);
        assert_eq!([160, 164, 168, 172].map(word), [16, 17, 18, 19]);
        assert_eq!(Outer::SIZE, 176);
    }
}
