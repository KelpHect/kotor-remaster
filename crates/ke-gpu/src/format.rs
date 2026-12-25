use windows::Win32::Graphics::Dxgi::Common::*;

macro_rules! formats {
    ($($(#[$doc:meta])* $name:ident = $dxgi:ident, $bytes:literal, $block:literal;)*) => {
        /// Texel formats the renderer uses.
        #[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
        #[non_exhaustive]
        pub enum Format { $($(#[$doc])* $name,)* }

        impl Format {
            /// The format of a view or render target.
            pub(crate) fn dxgi(self) -> DXGI_FORMAT {
                match self { $(Self::$name => $dxgi,)* }
            }

            /// Bytes of one texel, or of one block for block-compressed formats.
            pub fn block_bytes(self) -> u32 {
                match self { $(Self::$name => $bytes,)* }
            }

            /// Texels along one side of a block: 4 for block-compressed formats, otherwise 1.
            pub fn block_size(self) -> u32 {
                match self { $(Self::$name => $block,)* }
            }
        }
    };
}

formats! {
    /// 8-bit single channel.
    R8Unorm = DXGI_FORMAT_R8_UNORM, 1, 1;
    /// 8-bit two channels.
    Rg8Unorm = DXGI_FORMAT_R8G8_UNORM, 2, 1;
    /// 8-bit colour, linear.
    Rgba8Unorm = DXGI_FORMAT_R8G8B8A8_UNORM, 4, 1;
    /// 8-bit colour, sRGB.
    Rgba8Srgb = DXGI_FORMAT_R8G8B8A8_UNORM_SRGB, 4, 1;
    /// 8-bit colour in the swap chain's channel order.
    Bgra8Unorm = DXGI_FORMAT_B8G8R8A8_UNORM, 4, 1;
    /// 10-bit colour, 2-bit alpha.
    Rgb10A2Unorm = DXGI_FORMAT_R10G10B10A2_UNORM, 4, 1;
    /// Packed positive HDR colour.
    Rg11B10Float = DXGI_FORMAT_R11G11B10_FLOAT, 4, 1;
    /// Half-float single channel.
    R16Float = DXGI_FORMAT_R16_FLOAT, 2, 1;
    /// Half-float two channels.
    Rg16Float = DXGI_FORMAT_R16G16_FLOAT, 4, 1;
    /// 16-bit normalised two channels.
    Rg16Unorm = DXGI_FORMAT_R16G16_UNORM, 4, 1;
    /// Half-float colour.
    Rgba16Float = DXGI_FORMAT_R16G16B16A16_FLOAT, 8, 1;
    /// 32-bit float.
    R32Float = DXGI_FORMAT_R32_FLOAT, 4, 1;
    /// 32-bit unsigned integer.
    R32Uint = DXGI_FORMAT_R32_UINT, 4, 1;
    /// 32-bit float colour.
    Rgba32Float = DXGI_FORMAT_R32G32B32A32_FLOAT, 16, 1;
    /// 8-bit unsigned integer, used by shading rate images.
    R8Uint = DXGI_FORMAT_R8_UINT, 1, 1;
    /// 32-bit float depth.
    D32Float = DXGI_FORMAT_D32_FLOAT, 4, 1;
    /// 32-bit float depth with an 8-bit stencil.
    D32FloatS8 = DXGI_FORMAT_D32_FLOAT_S8X24_UINT, 8, 1;
    /// Block-compressed colour with 1-bit alpha (DXT1).
    Bc1Unorm = DXGI_FORMAT_BC1_UNORM, 8, 4;
    /// [`Bc1Unorm`](Self::Bc1Unorm) in sRGB.
    Bc1Srgb = DXGI_FORMAT_BC1_UNORM_SRGB, 8, 4;
    /// Block-compressed colour with smooth alpha (DXT5).
    Bc3Unorm = DXGI_FORMAT_BC3_UNORM, 16, 4;
    /// [`Bc3Unorm`](Self::Bc3Unorm) in sRGB.
    Bc3Srgb = DXGI_FORMAT_BC3_UNORM_SRGB, 16, 4;
    /// Block-compressed single channel.
    Bc4Unorm = DXGI_FORMAT_BC4_UNORM, 8, 4;
    /// Block-compressed two channels, for normal maps.
    Bc5Unorm = DXGI_FORMAT_BC5_UNORM, 16, 4;
    /// Block-compressed HDR colour.
    Bc6hFloat = DXGI_FORMAT_BC6H_UF16, 16, 4;
    /// High-quality block-compressed colour.
    Bc7Unorm = DXGI_FORMAT_BC7_UNORM, 16, 4;
    /// [`Bc7Unorm`](Self::Bc7Unorm) in sRGB.
    Bc7Srgb = DXGI_FORMAT_BC7_UNORM_SRGB, 16, 4;
}

impl Format {
    /// Whether this is a depth format.
    pub fn is_depth(self) -> bool {
        matches!(self, Self::D32Float | Self::D32FloatS8)
    }

    /// The format a texture is created with: typeless for depth, so shaders can read it too.
    pub(crate) fn resource_dxgi(self) -> DXGI_FORMAT {
        match self {
            Self::D32Float => DXGI_FORMAT_R32_TYPELESS,
            Self::D32FloatS8 => DXGI_FORMAT_R32G8X24_TYPELESS,
            other => other.dxgi(),
        }
    }

    /// The format of a texture's texels in a buffer: of depth with a stencil, only the depth.
    pub(crate) fn copied_dxgi(self) -> DXGI_FORMAT {
        if self.is_depth() { DXGI_FORMAT_R32_TYPELESS } else { self.dxgi() }
    }

    /// The format shaders read a texture with: depth reads as a float.
    pub(crate) fn sampled_dxgi(self) -> DXGI_FORMAT {
        match self {
            Self::D32Float => DXGI_FORMAT_R32_FLOAT,
            Self::D32FloatS8 => DXGI_FORMAT_R32_FLOAT_X8X24_TYPELESS,
            other => other.dxgi(),
        }
    }
}
