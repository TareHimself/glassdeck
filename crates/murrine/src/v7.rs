//! Mali v7 (Bifrost) descriptors. genxml/generate.py writes this file: don't edit it.

mod pack;

use pack::{
    Bits, align, log2, minus, pack, padded, shr, signed, signed_lod, swizzle, unsigned_lod,
};

pub use pack::{PackError, PixelFormat, Problem};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum AttributeType {
    _1D = 1,
    _1DPotDivisor = 2,
    _1DModulus = 3,
    _1DNpotDivisor = 4,
    _3DLinear = 5,
    _3DInterleaved = 6,
    _1DPrimitiveIndexBuffer = 7,
    _1DPotDivisorWriteReduction = 10,
    _1DModulusWriteReduction = 11,
    _1DNpotDivisorWriteReduction = 12,
    Continuation = 32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum Channel {
    #[default]
    R = 0,
    G = 1,
    B = 2,
    A = 3,
    _0 = 4,
    _1 = 5,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum DepthSource {
    #[default]
    Minimum = 0,
    Maximum = 1,
    FixedFunction = 2,
    Shader = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum JobType {
    #[default]
    NotStarted = 0,
    Null = 1,
    WriteValue = 2,
    CacheFlush = 3,
    Compute = 4,
    Vertex = 5,
    Geometry = 6,
    Tiler = 7,
    Fused = 8,
    Fragment = 9,
    IndexedVertex = 10,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum DrawMode {
    #[default]
    None = 0,
    Points = 1,
    Lines = 2,
    LineStrip = 4,
    LineLoop = 6,
    Triangles = 8,
    TriangleStrip = 10,
    TriangleFan = 12,
    Polygon = 13,
    Quads = 14,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum ExceptionAccess {
    #[default]
    None = 0,
    Execute = 2,
    Read = 1,
    Write = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum Func {
    #[default]
    Never = 0,
    Less = 1,
    Equal = 2,
    Lequal = 3,
    Greater = 4,
    NotEqual = 5,
    Gequal = 6,
    Always = 7,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum Format {
    Etc2Rgb8 = 1,
    Etc2R11Unorm = 2,
    Etc2Rgba8 = 3,
    Etc2Rg11Unorm = 4,
    R4A4Unorm = 5,
    A4R4Unorm = 6,
    Bc1Unorm = 7,
    Bc2Unorm = 8,
    Bc3Unorm = 9,
    Bc4Unorm = 10,
    Bc4Snorm = 11,
    Bc5Unorm = 12,
    Bc5Snorm = 13,
    Bc6HUf16 = 14,
    Bc6HSf16 = 15,
    Bc7Unorm = 16,
    Etc2R11Snorm = 17,
    Etc2Rg11Snorm = 18,
    Etc2Rgb8A1 = 19,
    Astc3DLdr = 20,
    Astc3DHdr = 21,
    Astc2DLdr = 22,
    Astc2DHdr = 23,
    R8A8Unorm = 24,
    A8R8Unorm = 25,
    A8Unorm = 26,
    Raw10 = 28,
    Raw12 = 29,
    R8G8B8G8 = 30,
    G8R8G8B8 = 31,
    Yuv8 = 32,
    Yuva8 = 33,
    Yuyv8 = 34,
    Vyuy8 = 35,
    Y8Uv8_422 = 36,
    Y8U8V8_422 = 37,
    Y8Uv8_420 = 38,
    Y8U8V8_420 = 39,
    Yuv10A2 = 40,
    A2Yuv10 = 41,
    Yuyaayvyaa = 42,
    Yuyv10 = 44,
    Vyuy10 = 45,
    Y10Uv10_422 = 46,
    Y10Uv10_420 = 47,
    Yuv16 = 48,
    Yuva16 = 49,
    Yuyv16 = 50,
    Vyuy16 = 51,
    Y10X6U10X6V10X6_422 = 52,
    Y16Uv16_422 = 53,
    Y10X6U10X6V10X6_420 = 54,
    Y16Uv16_420 = 55,
    Y8Uv8Bl422 = 56,
    Y8Uv8Bl420 = 57,
    CustomYuv2 = 58,
    CustomYuv3 = 59,
    CustomYuv4 = 60,
    CustomYuv5 = 61,
    Astc2DNarrow = 62,
    Astc3DNarrow = 63,
    Rgb565 = 64,
    Rgb5A1Unorm = 65,
    A1Bgr5Unorm = 66,
    Rgb10A2Unorm = 67,
    A2Bgr10Unorm = 68,
    Rgb10A2Snorm = 69,
    A2Bgr10Snorm = 70,
    Rgb10A2Ui = 71,
    A2Bgr10Ui = 72,
    Rgb10A2I = 73,
    A2Bgr10I = 74,
    Z16Unorm = 75,
    Z32 = 76,
    Z24X8Unorm = 77,
    X8Z24 = 78,
    X32S8X24 = 79,
    X24S8X32 = 80,
    R32Fixed = 81,
    Rg32Fixed = 82,
    Rgb32Fixed = 83,
    Rgba32Fixed = 84,
    X24S8 = 85,
    S8X24 = 86,
    Z32X32 = 87,
    X32Z32 = 88,
    R11FG11FB10F = 89,
    B10FG11FR11F = 90,
    R9FG9FB9FE5F = 91,
    E5FB9FG9FR9F = 92,
    S8 = 93,
    Snap4 = 94,
    Constant = 95,
    R8Snorm = 99,
    R16Snorm = 100,
    R32Snorm = 101,
    Rg4Snorm = 106,
    Rg8Snorm = 107,
    Rg16Snorm = 108,
    Rg32Snorm = 109,
    Rgb8Snorm = 115,
    Rgb16Snorm = 116,
    Rgb32Snorm = 117,
    Rgba2Snorm = 121,
    Rgba4Snorm = 122,
    Rgba8Snorm = 123,
    Rgba16Snorm = 124,
    Rgba32Snorm = 125,
    R8Ui = 131,
    R16Ui = 132,
    R32Ui = 133,
    Rg4Ui = 138,
    Rg8Ui = 139,
    Rg16Ui = 140,
    Rg32Ui = 141,
    Rgb8Ui = 147,
    Rgb16Ui = 148,
    Rgb32Ui = 149,
    Rgba2Ui = 153,
    Rgba4Ui = 154,
    Rgba8Ui = 155,
    Rgba16Ui = 156,
    Rgba32Ui = 157,
    R8Unorm = 163,
    R16Unorm = 164,
    R32Unorm = 165,
    R32F = 167,
    Rg4Unorm = 170,
    Rg8Unorm = 171,
    Rg16Unorm = 172,
    Rg32Unorm = 173,
    Rg32F = 175,
    Rgb8Unorm = 179,
    Rgb16Unorm = 180,
    Rgb32Unorm = 181,
    Rgb32F = 183,
    Rgba2Unorm = 185,
    Rgba4Unorm = 186,
    Rgba8Unorm = 187,
    Rgba16Unorm = 188,
    Rgba32Unorm = 189,
    Rgba32F = 191,
    R8I = 195,
    R16I = 196,
    R32I = 197,
    R16F = 199,
    Rg4I = 202,
    Rg8I = 203,
    Rg16I = 204,
    Rg32I = 205,
    Rg16F = 207,
    Rgb8I = 211,
    Rgb16I = 212,
    Rgb32I = 213,
    Rgb16F = 215,
    Rgba2I = 217,
    Rgba4I = 218,
    Rgba8I = 219,
    Rgba16I = 220,
    Rgba32I = 221,
    Rgba16F = 223,
    Rgb5A1Au = 224,
    Rgb5A1Pu = 225,
    R5G6B5Au = 226,
    R5G6B5Pu = 227,
    Snap4V = 230,
    R32FRtz = 231,
    Rgba4Au = 232,
    Rgba4Pu = 233,
    Rgba8Tb = 237,
    Rgb10A2Tb = 238,
    Rg32FRtz = 239,
    TessVertexPack = 240,
    Rgb8A2Au = 241,
    Rgb8A2Pu = 242,
    Rgb32FRtz = 247,
    Rgba32FRtz = 255,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum RgbComponentOrder {
    #[default]
    Rgba = 0,
    Grba = 2,
    Bgra = 4,
    Argb = 8,
    Agrb = 10,
    Abgr = 12,
    Rgb1 = 16,
    Grb1 = 18,
    Bgr1 = 20,
    _1Rgb = 24,
    _1Grb = 26,
    _1Bgr = 28,
    Rrrr = 226,
    Rrr1 = 227,
    Rrra = 228,
    _000A = 229,
    _0001 = 230,
    _0000 = 231,
    Snap4V9 = 232,
    Snap4V10 = 233,
    Snap4V11 = 234,
    Snap4V12 = 235,
    Snap4V13 = 236,
    Snap4V14 = 237,
    Snap4V15 = 238,
    Snap4V16 = 239,
    R000 = 240,
    Rbga = 242,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum YuvSwizzle {
    #[default]
    Yuva = 0,
    Yvua = 1,
    Uyva = 2,
    Uvya = 3,
    Vuya = 4,
    Vyua = 5,
    Y00A = 6,
    Yxxa = 7,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum YuvConversionMode {
    #[default]
    NoConversion = 0,
    Bt601 = 3,
    Bt709 = 4,
    Bt2020 = 6,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum YuvCrSiting {
    #[default]
    CoSited = 0,
    CenterY = 1,
    CenterX = 2,
    Center = 3,
    OneQuarter = 4,
    ThreeQuarters = 5,
    Replicated = 7,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum Astc2DDimension {
    #[default]
    _4 = 0,
    _5 = 1,
    _6 = 2,
    _8 = 4,
    _10 = 6,
    _12 = 7,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum Astc3DDimension {
    #[default]
    _4 = 0,
    _5 = 1,
    _6 = 2,
    _3 = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum PixelKill {
    #[default]
    ForceEarly = 0,
    StrongEarly = 1,
    WeakEarly = 2,
    ForceLate = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum BlockFormat {
    #[default]
    NoWrite = 0,
    TiledUInterleaved = 1,
    Linear = 2,
    Afbc = 12,
    AfbcTiled = 13,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum MipmapMode {
    #[default]
    Nearest = 0,
    None = 1,
    PerformanceTrilinear = 2,
    Trilinear = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum LodAlgorithm {
    #[default]
    Isotropic = 0,
    Anisotropic = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum Msaa {
    #[default]
    Single = 0,
    Average = 1,
    Multiple = 2,
    Layered = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum IndexType {
    #[default]
    None = 0,
    Uint8 = 1,
    Uint16 = 2,
    Uint32 = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum OcclusionMode {
    #[default]
    Disabled = 0,
    Predicate = 1,
    Counter = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum StencilOp {
    #[default]
    Keep = 0,
    Replace = 1,
    Zero = 2,
    Invert = 3,
    IncrWrap = 4,
    DecrWrap = 5,
    IncrSat = 6,
    DecrSat = 7,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum TextureDimension {
    #[default]
    Cube = 0,
    _1D = 1,
    _2D = 2,
    _3D = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum TextureLayout {
    Tiled = 1,
    Linear = 2,
    Afbc = 12,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum AfbcSurfaceFlag {
    Ytr = 1,
    SplitBlock = 2,
    WideBlock = 4,
    TiledHeader = 8,
    Prefetch = 16,
    CheckPayloadRange = 32,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum WrapMode {
    Repeat = 8,
    ClampToEdge = 9,
    ClampToBorder = 11,
    MirroredRepeat = 12,
    MirroredClampToEdge = 13,
    MirroredClampToBorder = 15,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum BlendOperandA {
    Zero = 1,
    Src = 2,
    Dest = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum BlendOperandB {
    #[default]
    SrcMinusDest = 0,
    SrcPlusDest = 1,
    Src = 2,
    Dest = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum BlendOperandC {
    Zero = 1,
    Src = 2,
    Dest = 3,
    SrcX2 = 4,
    SrcAlpha = 5,
    DestAlpha = 6,
    Constant = 7,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum RegisterFileFormat {
    #[default]
    F16 = 0,
    F32 = 1,
    I32 = 2,
    U32 = 3,
    I16 = 4,
    U16 = 5,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum MessageType {
    #[default]
    Disabled = 0,
    LdVar = 1,
    VarTex = 2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum MessagePreloadRegisterFormat {
    #[default]
    F32 = 0,
    F16 = 1,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum BlendMode {
    #[default]
    Shader = 0,
    Opaque = 1,
    FixedFunction = 2,
    Off = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum PointSizeArrayFormat {
    #[default]
    None = 0,
    Fp16 = 2,
    Fp32 = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum PrimitiveRestart {
    #[default]
    None = 0,
    Implicit = 2,
    Explicit = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum ShaderRegisterAllocation {
    #[default]
    _64PerThread = 0,
    _32PerThread = 2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum WarpLimit {
    #[default]
    None = 0,
    _2 = 1,
    _4 = 2,
    _8 = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum ColorBufferInternalFormat {
    #[default]
    RawValue = 0,
    R8G8B8A8 = 1,
    R10G10B10A2 = 2,
    R8G8B8A2 = 3,
    R4G4B4A4 = 4,
    R5G6B5A0 = 5,
    R5G5B5A1 = 6,
    Raw8 = 32,
    Raw16 = 33,
    Raw32 = 34,
    Raw64 = 35,
    Raw128 = 36,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum ColorFormat {
    #[default]
    Raw8 = 0,
    Raw16 = 1,
    Raw24 = 2,
    Raw32 = 3,
    Raw48 = 4,
    Raw64 = 5,
    Raw96 = 6,
    Raw128 = 7,
    Raw192 = 8,
    Raw256 = 9,
    Raw384 = 10,
    Raw512 = 11,
    Raw768 = 12,
    Raw1024 = 13,
    Raw1536 = 14,
    Raw2048 = 15,
    R8 = 16,
    R8G8 = 17,
    R8G8B8 = 18,
    R8G8B8A8 = 19,
    R4G4B4A4 = 20,
    R5G6B5 = 21,
    R8G8B8FromR8G8B8A2 = 22,
    R10G10B10A2 = 24,
    A2B10G10R10 = 25,
    R5G5B5A1 = 28,
    A1B5G5R5 = 29,
    Native = 31,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum DownsamplingAccumulationMode {
    #[default]
    UnsignedNormalizedInteger = 0,
    SignedNormalizedInteger = 1,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum SampleLayout {
    #[default]
    Ordered4XGrid = 0,
    Rotated4XGrid = 1,
    D3D8XGrid = 2,
    D3D16XGrid = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum ZsFormat {
    D16 = 1,
    D24 = 2,
    D24X8 = 4,
    D24S8 = 5,
    X8D24 = 6,
    S8D24 = 7,
    D32X8X24 = 13,
    D32 = 14,
    D32S8X24 = 15,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum ZsPreloadFormat {
    D32S8X24 = 4,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum SFormat {
    S8 = 1,
    S8X8 = 2,
    S8X24 = 3,
    X24S8 = 4,
    X8S8 = 5,
    X32S8X24 = 6,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum TieBreakRule {
    #[default]
    _0In180Out = 0,
    _0Out180In = 1,
    Minus180In0Out = 2,
    Minus180Out0In = 3,
    _90In270Out = 4,
    _90Out270In = 5,
    Minus90In90Out = 6,
    Minus90Out90In = 7,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum SamplePattern {
    #[default]
    SingleSampled = 0,
    Ordered4XGrid = 1,
    Rotated4XGrid = 2,
    D3D8XGrid = 3,
    D3D16XGrid = 4,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum ZInternalFormat {
    #[default]
    D16 = 0,
    D24 = 1,
    D32 = 2,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum PrePostFrameShaderMode {
    #[default]
    Never = 0,
    Always = 1,
    Intersect = 2,
    EarlyZsAlways = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum YuvConvK6 {
    #[default]
    _0 = 0,
    _16 = 1,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum YuvConvK7Clamp {
    #[default]
    Minus128To127 = 0,
    Minus112To111 = 1,
    _0To255 = 2,
    _16To239 = 3,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Default)]
#[repr(u32)]
pub enum YuvConvK8 {
    #[default]
    _220 = 0,
    _256 = 1,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
#[repr(u32)]
pub enum WriteValueType {
    CycleCounter = 1,
    SystemTimestamp = 2,
    Zero = 3,
    Immediate8 = 4,
    Immediate16 = 5,
    Immediate32 = 6,
    Immediate64 = 7,
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Attribute {
    pub buffer_index: u32,
    pub offset_enable: bool,
    pub format: PixelFormat,
    pub offset: i32,
}
impl Attribute {
    pub const SIZE: usize = 8;
    pub const ALIGN: usize = 8;
    pub fn new(format: PixelFormat) -> Self {
        Self { buffer_index: 0, offset_enable: true, format, offset: 0 }
    }
    pub fn pack(&self) -> Result<[u32; 2], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put("Attribute: Buffer index", 0, 9, self.buffer_index)?;
        bits.put("Attribute: Offset enable", 9, 1, self.offset_enable)?;
        bits.put("Attribute: Format", 10, 22, self.format.bits())?;
        bits.put_encoded("Attribute: Offset", 32, 32, signed(self.offset, 32))?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AttributeBuffer {
    pub r#type: AttributeType,
    pub pointer: u64,
    pub stride: u32,
    pub size: u32,
    pub divisor: AttributeBufferDivisor,
}
impl Default for AttributeBuffer {
    fn default() -> Self {
        Self {
            r#type: AttributeType::_1D,
            pointer: 0,
            stride: 0,
            size: 0,
            divisor: AttributeBufferDivisor::default(),
        }
    }
}
impl AttributeBuffer {
    pub const SIZE: usize = 16;
    pub const ALIGN: usize = 32;
    pub fn pack(&self) -> Result<[u32; 4], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put("Attribute Buffer: Type", 0, 6, self.r#type as u32)?;
        bits.put_encoded("Attribute Buffer: Pointer", 6, 50, shr(self.pointer, 6))?;
        bits.put("Attribute Buffer: Stride", 64, 32, self.stride)?;
        bits.put("Attribute Buffer: Size", 96, 32, self.size)?;
        self.divisor.write(bits)?;
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum AttributeBufferDivisor {
    Padded(u32),
    Rp { divisor_r: u32, divisor_p: u32 },
    Re { divisor_r: u32, divisor_e: u32 },
}
impl Default for AttributeBufferDivisor {
    fn default() -> Self {
        Self::Padded(1)
    }
}
impl AttributeBufferDivisor {
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        match *self {
            Self::Padded(divisor) => {
                bits.put_encoded("Attribute Buffer: Divisor", 56, 8, padded(divisor))?;
            }
            Self::Rp { divisor_r, divisor_p } => {
                bits.put("Attribute Buffer: Divisor R", 56, 5, divisor_r)?;
                bits.put("Attribute Buffer: Divisor P", 61, 3, divisor_p)?;
            }
            Self::Re { divisor_r, divisor_e } => {
                bits.put("Attribute Buffer: Divisor R", 56, 5, divisor_r)?;
                bits.put("Attribute Buffer: Divisor E", 61, 1, divisor_e)?;
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AttributeBufferContinuationNpot {
    pub r#type: AttributeType,
    pub divisor_numerator: u32,
    pub divisor: u32,
}
impl Default for AttributeBufferContinuationNpot {
    fn default() -> Self {
        Self { r#type: AttributeType::Continuation, divisor_numerator: 0, divisor: 0 }
    }
}
impl AttributeBufferContinuationNpot {
    pub const SIZE: usize = 16;
    pub fn pack(&self) -> Result<[u32; 4], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put("Attribute Buffer Continuation NPOT: Type", 0, 6, self.r#type as u32)?;
        bits.put(
            "Attribute Buffer Continuation NPOT: Divisor Numerator",
            32,
            32,
            self.divisor_numerator,
        )?;
        bits.put("Attribute Buffer Continuation NPOT: Divisor", 96, 32, self.divisor)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AttributeBufferContinuation3D {
    pub r#type: AttributeType,
    pub s_dimension: u32,
    pub t_dimension: u32,
    pub r_dimension: u32,
    pub row_stride: u32,
    pub slice_stride: u32,
}
impl Default for AttributeBufferContinuation3D {
    fn default() -> Self {
        Self {
            r#type: AttributeType::Continuation,
            s_dimension: 0,
            t_dimension: 0,
            r_dimension: 0,
            row_stride: 0,
            slice_stride: 0,
        }
    }
}
impl AttributeBufferContinuation3D {
    pub const SIZE: usize = 16;
    pub fn pack(&self) -> Result<[u32; 4], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put("Attribute Buffer Continuation 3D: Type", 0, 6, self.r#type as u32)?;
        bits.put_encoded(
            "Attribute Buffer Continuation 3D: S dimension",
            16,
            16,
            minus(self.s_dimension, 1),
        )?;
        bits.put_encoded(
            "Attribute Buffer Continuation 3D: T dimension",
            32,
            16,
            minus(self.t_dimension, 1),
        )?;
        bits.put_encoded(
            "Attribute Buffer Continuation 3D: R dimension",
            48,
            16,
            minus(self.r_dimension, 1),
        )?;
        bits.put("Attribute Buffer Continuation 3D: Row Stride", 64, 32, self.row_stride)?;
        bits.put("Attribute Buffer Continuation 3D: Slice Stride", 96, 32, self.slice_stride)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct BlendFunction {
    pub a: Option<BlendOperandA>,
    pub negate_a: bool,
    pub b: BlendOperandB,
    pub negate_b: bool,
    pub c: Option<BlendOperandC>,
    pub invert_c: bool,
}
impl BlendFunction {
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put("Blend Function: A", 0, 2, self.a.map_or(0, |value| value as u32))?;
        bits.put("Blend Function: Negate A", 3, 1, self.negate_a)?;
        bits.put("Blend Function: B", 4, 2, self.b as u32)?;
        bits.put("Blend Function: Negate B", 7, 1, self.negate_b)?;
        bits.put("Blend Function: C", 8, 3, self.c.map_or(0, |value| value as u32))?;
        bits.put("Blend Function: Invert C", 11, 1, self.invert_c)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct BlendEquation {
    pub rgb: BlendFunction,
    pub alpha: BlendFunction,
    pub color_mask: u32,
}
impl BlendEquation {
    pub const SIZE: usize = 4;
    pub fn pack(&self) -> Result<[u32; 1], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        self.rgb.write(bits)?;
        self.alpha.write(&mut bits.at(12))?;
        bits.put("Blend Equation: Color Mask", 28, 4, self.color_mask)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct BlendShader {
    pub return_value: u32,
    pub pc: u32,
}
impl BlendShader {
    pub const SIZE: usize = 8;
    pub fn pack(&self) -> Result<[u32; 2], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put_encoded("Blend Shader: Return Value", 3, 29, shr(self.return_value, 3))?;
        bits.put_encoded("Blend Shader: PC", 36, 28, shr(self.pc, 4))?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct InternalConversion {
    pub memory_format: PixelFormat,
    pub raw: bool,
    pub register_format: RegisterFileFormat,
}
impl InternalConversion {
    pub const SIZE: usize = 4;
    pub fn new(memory_format: PixelFormat) -> Self {
        Self { memory_format, raw: false, register_format: RegisterFileFormat::F16 }
    }
    pub fn pack(&self) -> Result<[u32; 1], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put("Internal Conversion: Memory Format", 0, 22, self.memory_format.bits())?;
        bits.put("Internal Conversion: Raw", 22, 1, self.raw)?;
        bits.put("Internal Conversion: Register Format", 24, 3, self.register_format as u32)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BlendFixedFunction {
    pub num_comps: u32,
    pub alpha_zero_nop: bool,
    pub alpha_one_store: bool,
    pub rt: u32,
    pub conversion: InternalConversion,
}
impl BlendFixedFunction {
    pub const RT_MALI_BIFROST_BLEND_MAX_RT: u32 = 8;
    pub const SIZE: usize = 8;
    pub fn new(conversion: InternalConversion) -> Self {
        Self { num_comps: 1, alpha_zero_nop: false, alpha_one_store: false, rt: 0, conversion }
    }
    pub fn pack(&self) -> Result<[u32; 2], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put_encoded("Blend Fixed-Function: Num Comps", 3, 2, minus(self.num_comps, 1))?;
        bits.put("Blend Fixed-Function: Alpha Zero NOP", 5, 1, self.alpha_zero_nop)?;
        bits.put("Blend Fixed-Function: Alpha One Store", 6, 1, self.alpha_one_store)?;
        bits.put("Blend Fixed-Function: RT", 16, 4, self.rt)?;
        self.conversion.write(&mut bits.at(32))?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum InternalBlend {
    Shader(BlendShader),
    Opaque(BlendFixedFunction),
    FixedFunction(BlendFixedFunction),
    Off,
}
impl InternalBlend {
    pub const SIZE: usize = 8;
    pub fn pack(&self) -> Result<[u32; 2], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        match *self {
            Self::Shader(shader) => {
                bits.put("Internal Blend: Mode", 0, 2, BlendMode::Shader as u32)?;
                shader.write(bits)?;
            }
            Self::Opaque(fixed_function) => {
                bits.put("Internal Blend: Mode", 0, 2, BlendMode::Opaque as u32)?;
                fixed_function.write(bits)?;
            }
            Self::FixedFunction(fixed_function) => {
                bits.put("Internal Blend: Mode", 0, 2, BlendMode::FixedFunction as u32)?;
                fixed_function.write(bits)?;
            }
            Self::Off => {
                bits.put("Internal Blend: Mode", 0, 2, BlendMode::Off as u32)?;
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Blend {
    pub load_destination: bool,
    pub alpha_to_one: bool,
    pub enable: bool,
    pub srgb: bool,
    pub round_to_fb_precision: bool,
    pub blend_constant: u32,
    pub equation: BlendEquation,
    pub internal: InternalBlend,
}
impl Blend {
    pub const SIZE: usize = 16;
    pub const ALIGN: usize = 16;
    pub fn new(internal: InternalBlend) -> Self {
        Self {
            load_destination: false,
            alpha_to_one: false,
            enable: true,
            srgb: false,
            round_to_fb_precision: false,
            blend_constant: 0,
            equation: BlendEquation::default(),
            internal,
        }
    }
    pub fn pack(&self) -> Result<[u32; 4], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put("Blend: Load Destination", 0, 1, self.load_destination)?;
        bits.put("Blend: Alpha To One", 8, 1, self.alpha_to_one)?;
        bits.put("Blend: Enable", 9, 1, self.enable)?;
        bits.put("Blend: sRGB", 10, 1, self.srgb)?;
        bits.put("Blend: Round to FB precision", 11, 1, self.round_to_fb_precision)?;
        bits.put("Blend: Blend Constant", 16, 16, self.blend_constant)?;
        self.equation.write(&mut bits.at(32))?;
        self.internal.write(&mut bits.at(64))?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Invocation {
    pub invocations: u32,
    pub size_y_shift: u32,
    pub size_z_shift: u32,
    pub workgroups_x_shift: u32,
    pub workgroups_y_shift: u32,
    pub workgroups_z_shift: u32,
    pub thread_group_split: u32,
}
impl Invocation {
    pub const THREAD_GROUP_SPLIT_MIN_EFFICIENT: u32 = 2;
    pub const SIZE: usize = 8;
    pub fn pack(&self) -> Result<[u32; 2], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put("Invocation: Invocations", 0, 32, self.invocations)?;
        bits.put("Invocation: Size Y shift", 32, 5, self.size_y_shift)?;
        bits.put("Invocation: Size Z shift", 37, 5, self.size_z_shift)?;
        bits.put("Invocation: Workgroups X shift", 42, 6, self.workgroups_x_shift)?;
        bits.put("Invocation: Workgroups Y shift", 48, 6, self.workgroups_y_shift)?;
        bits.put("Invocation: Workgroups Z shift", 54, 6, self.workgroups_z_shift)?;
        bits.put("Invocation: Thread group split", 60, 4, self.thread_group_split)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Primitive {
    pub draw_mode: DrawMode,
    pub index_type: IndexType,
    pub point_size_array_format: PointSizeArrayFormat,
    pub primitive_index_enable: bool,
    pub primitive_index_writeback: bool,
    pub first_provoking_vertex: bool,
    pub low_depth_cull: bool,
    pub high_depth_cull: bool,
    pub secondary_shader: bool,
    pub primitive_restart: PrimitiveRestart,
    pub job_task_split: u32,
    pub base_vertex_offset: i32,
    pub primitive_restart_index: u32,
    pub index_count: u32,
    pub indices: u64,
}
impl Default for Primitive {
    fn default() -> Self {
        Self {
            draw_mode: DrawMode::None,
            index_type: IndexType::None,
            point_size_array_format: PointSizeArrayFormat::None,
            primitive_index_enable: false,
            primitive_index_writeback: false,
            first_provoking_vertex: true,
            low_depth_cull: true,
            high_depth_cull: true,
            secondary_shader: false,
            primitive_restart: PrimitiveRestart::None,
            job_task_split: 0,
            base_vertex_offset: 0,
            primitive_restart_index: 0,
            index_count: 0,
            indices: 0,
        }
    }
}
impl Primitive {
    pub const SIZE: usize = 24;
    pub fn pack(&self) -> Result<[u32; 6], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put("Primitive: Draw mode", 0, 8, self.draw_mode as u32)?;
        bits.put("Primitive: Index type", 8, 3, self.index_type as u32)?;
        bits.put("Primitive: Point size array format", 11, 2, self.point_size_array_format as u32)?;
        bits.put("Primitive: Primitive Index Enable", 13, 1, self.primitive_index_enable)?;
        bits.put("Primitive: Primitive Index Writeback", 14, 1, self.primitive_index_writeback)?;
        bits.put("Primitive: First provoking vertex", 15, 1, self.first_provoking_vertex)?;
        bits.put("Primitive: Low Depth Cull", 16, 1, self.low_depth_cull)?;
        bits.put("Primitive: High Depth Cull", 17, 1, self.high_depth_cull)?;
        bits.put("Primitive: Secondary Shader", 18, 1, self.secondary_shader)?;
        bits.put("Primitive: Primitive restart", 19, 2, self.primitive_restart as u32)?;
        bits.put("Primitive: Job Task Split", 26, 6, self.job_task_split)?;
        bits.put_encoded(
            "Primitive: Base vertex offset",
            32,
            32,
            signed(self.base_vertex_offset, 32),
        )?;
        bits.put("Primitive: Primitive Restart Index", 64, 32, self.primitive_restart_index)?;
        bits.put_encoded("Primitive: Index count", 96, 32, minus(self.index_count, 1))?;
        bits.put("Primitive: Indices", 128, 64, self.indices)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Draw {
    pub four_components_per_vertex: bool,
    pub draw_descriptor_is_64b: bool,
    pub occlusion_query: OcclusionMode,
    pub front_face_ccw: bool,
    pub cull_front_face: bool,
    pub cull_back_face: bool,
    pub flat_shading_vertex: u32,
    pub exclude_filtered_perf_counters: bool,
    pub primitive_barrier: bool,
    pub clean_fragment_write: bool,
    pub instance_size: u32,
    pub instance_primitive_size: u32,
    pub offset_start: i32,
    pub primitive_index_base: i32,
    pub position: u64,
    pub uniform_buffers: u64,
    pub textures: u64,
    pub samplers: u64,
    pub push_uniforms: u64,
    pub state: u64,
    pub attribute_buffers: u64,
    pub attributes: u64,
    pub varying_buffers: u64,
    pub varyings: u64,
    pub viewport: u64,
    pub occlusion: u64,
    pub thread_storage: u64,
}
impl Default for Draw {
    fn default() -> Self {
        Self {
            four_components_per_vertex: true,
            draw_descriptor_is_64b: true,
            occlusion_query: OcclusionMode::Disabled,
            front_face_ccw: false,
            cull_front_face: false,
            cull_back_face: false,
            flat_shading_vertex: 0,
            exclude_filtered_perf_counters: false,
            primitive_barrier: false,
            clean_fragment_write: false,
            instance_size: 1,
            instance_primitive_size: 1,
            offset_start: 0,
            primitive_index_base: 0,
            position: 0,
            uniform_buffers: 0,
            textures: 0,
            samplers: 0,
            push_uniforms: 0,
            state: 0,
            attribute_buffers: 0,
            attributes: 0,
            varying_buffers: 0,
            varyings: 0,
            viewport: 0,
            occlusion: 0,
            thread_storage: 0,
        }
    }
}
impl Draw {
    pub const SIZE: usize = 128;
    pub const ALIGN: usize = 64;
    pub fn pack(&self) -> Result<[u32; 32], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put("Draw: Four Components Per Vertex", 0, 1, self.four_components_per_vertex)?;
        bits.put("Draw: Draw Descriptor Is 64b", 1, 1, self.draw_descriptor_is_64b)?;
        bits.put("Draw: Occlusion query", 3, 2, self.occlusion_query as u32)?;
        bits.put("Draw: Front face CCW", 5, 1, self.front_face_ccw)?;
        bits.put("Draw: Cull front face", 6, 1, self.cull_front_face)?;
        bits.put("Draw: Cull back face", 7, 1, self.cull_back_face)?;
        bits.put("Draw: Flat Shading Vertex", 8, 1, self.flat_shading_vertex)?;
        bits.put(
            "Draw: Exclude Filtered Perf Counters",
            9,
            1,
            self.exclude_filtered_perf_counters,
        )?;
        bits.put("Draw: Primitive Barrier", 10, 1, self.primitive_barrier)?;
        bits.put("Draw: Clean Fragment Write", 11, 1, self.clean_fragment_write)?;
        bits.put_encoded("Draw: Instance Size", 16, 8, padded(self.instance_size))?;
        bits.put_encoded(
            "Draw: Instance Primitive Size",
            24,
            8,
            padded(self.instance_primitive_size),
        )?;
        bits.put_encoded("Draw: Offset start", 32, 32, signed(self.offset_start, 32))?;
        bits.put_encoded(
            "Draw: Primitive Index Base",
            64,
            32,
            signed(self.primitive_index_base, 32),
        )?;
        bits.put("Draw: Position", 128, 64, self.position)?;
        bits.put("Draw: Uniform buffers", 192, 64, self.uniform_buffers)?;
        bits.put("Draw: Textures", 256, 64, self.textures)?;
        bits.put("Draw: Samplers", 320, 64, self.samplers)?;
        bits.put("Draw: Push uniforms", 384, 64, self.push_uniforms)?;
        bits.put("Draw: State", 448, 64, self.state)?;
        bits.put("Draw: Attribute buffers", 512, 64, self.attribute_buffers)?;
        bits.put("Draw: Attributes", 576, 64, self.attributes)?;
        bits.put("Draw: Varying buffers", 640, 64, self.varying_buffers)?;
        bits.put("Draw: Varyings", 704, 64, self.varyings)?;
        bits.put("Draw: Viewport", 768, 64, self.viewport)?;
        bits.put("Draw: Occlusion", 832, 64, self.occlusion)?;
        bits.put("Draw: Thread Storage", 896, 64, self.thread_storage)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct SurfaceWithStride {
    pub pointer: u64,
    pub row_stride: i32,
    pub surface_stride: i32,
}
impl SurfaceWithStride {
    pub const SIZE: usize = 16;
    pub const ALIGN: usize = 16;
    pub fn pack(&self) -> Result<[u32; 4], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put("Surface With Stride: Pointer", 0, 64, self.pointer)?;
        bits.put_encoded("Surface With Stride: Row stride", 64, 32, signed(self.row_stride, 32))?;
        bits.put_encoded(
            "Surface With Stride: Surface stride",
            96,
            32,
            signed(self.surface_stride, 32),
        )?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct MultiplanarSurface {
    pub plane_0_pointer: u64,
    pub plane_0_row_stride: i32,
    pub plane_1_2_row_stride: i32,
    pub plane_1_pointer: u64,
    pub plane_2_pointer: u64,
}
impl MultiplanarSurface {
    pub const SIZE: usize = 32;
    pub const ALIGN: usize = 32;
    pub fn pack(&self) -> Result<[u32; 8], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put("Multiplanar Surface: Plane 0 Pointer", 0, 64, self.plane_0_pointer)?;
        bits.put_encoded(
            "Multiplanar Surface: Plane 0 Row Stride",
            64,
            32,
            signed(self.plane_0_row_stride, 32),
        )?;
        bits.put_encoded(
            "Multiplanar Surface: Plane 1/2 Row Stride",
            96,
            32,
            signed(self.plane_1_2_row_stride, 32),
        )?;
        bits.put("Multiplanar Surface: Plane 1 Pointer", 128, 64, self.plane_1_pointer)?;
        bits.put("Multiplanar Surface: Plane 2 Pointer", 192, 64, self.plane_2_pointer)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Sampler {
    pub r#type: u32,
    pub wrap_mode_r: WrapMode,
    pub wrap_mode_t: WrapMode,
    pub wrap_mode_s: WrapMode,
    pub round_to_nearest_even: bool,
    pub srgb_override: bool,
    pub seamless_cube_map: bool,
    pub clamp_integer_coordinates: bool,
    pub normalized_coordinates: bool,
    pub clamp_integer_array_indices: bool,
    pub minify_nearest: bool,
    pub magnify_nearest: bool,
    pub magnify_cutoff: bool,
    pub mipmap_mode: MipmapMode,
    pub minimum_lod: f32,
    pub compare_function: Func,
    pub maximum_lod: f32,
    pub lod_bias: f32,
    pub maximum_anisotropy: u32,
    pub lod_algorithm: LodAlgorithm,
    pub border_color_r: u32,
    pub border_color_g: u32,
    pub border_color_b: u32,
    pub border_color_a: u32,
}
impl Default for Sampler {
    fn default() -> Self {
        Self {
            r#type: 1,
            wrap_mode_r: WrapMode::ClampToEdge,
            wrap_mode_t: WrapMode::ClampToEdge,
            wrap_mode_s: WrapMode::ClampToEdge,
            round_to_nearest_even: true,
            srgb_override: false,
            seamless_cube_map: true,
            clamp_integer_coordinates: false,
            normalized_coordinates: true,
            clamp_integer_array_indices: true,
            minify_nearest: false,
            magnify_nearest: false,
            magnify_cutoff: false,
            mipmap_mode: MipmapMode::Nearest,
            minimum_lod: 0.0,
            compare_function: Func::Never,
            maximum_lod: 0.0,
            lod_bias: 0.0,
            maximum_anisotropy: 1,
            lod_algorithm: LodAlgorithm::Isotropic,
            border_color_r: 0,
            border_color_g: 0,
            border_color_b: 0,
            border_color_a: 0,
        }
    }
}
impl Sampler {
    pub const SIZE: usize = 32;
    pub const ALIGN: usize = 32;
    pub fn pack(&self) -> Result<[u32; 8], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put("Sampler: Type", 0, 4, self.r#type)?;
        bits.put("Sampler: Wrap Mode R", 8, 4, self.wrap_mode_r as u32)?;
        bits.put("Sampler: Wrap Mode T", 12, 4, self.wrap_mode_t as u32)?;
        bits.put("Sampler: Wrap Mode S", 16, 4, self.wrap_mode_s as u32)?;
        bits.put("Sampler: Round to nearest even", 21, 1, self.round_to_nearest_even)?;
        bits.put("Sampler: sRGB override", 22, 1, self.srgb_override)?;
        bits.put("Sampler: Seamless Cube Map", 23, 1, self.seamless_cube_map)?;
        bits.put("Sampler: Clamp integer coordinates", 24, 1, self.clamp_integer_coordinates)?;
        bits.put("Sampler: Normalized Coordinates", 25, 1, self.normalized_coordinates)?;
        bits.put("Sampler: Clamp integer array indices", 26, 1, self.clamp_integer_array_indices)?;
        bits.put("Sampler: Minify nearest", 27, 1, self.minify_nearest)?;
        bits.put("Sampler: Magnify nearest", 28, 1, self.magnify_nearest)?;
        bits.put("Sampler: Magnify cutoff", 29, 1, self.magnify_cutoff)?;
        bits.put("Sampler: Mipmap Mode", 30, 2, self.mipmap_mode as u32)?;
        bits.put_encoded("Sampler: Minimum LOD", 32, 13, unsigned_lod(self.minimum_lod))?;
        bits.put("Sampler: Compare Function", 45, 3, self.compare_function as u32)?;
        bits.put_encoded("Sampler: Maximum LOD", 48, 13, unsigned_lod(self.maximum_lod))?;
        bits.put_encoded("Sampler: LOD bias", 64, 16, signed_lod(self.lod_bias, 16))?;
        bits.put_encoded("Sampler: Maximum anisotropy", 80, 5, minus(self.maximum_anisotropy, 1))?;
        bits.put("Sampler: LOD algorithm", 88, 2, self.lod_algorithm as u32)?;
        bits.put("Sampler: Border Color R", 128, 32, self.border_color_r)?;
        bits.put("Sampler: Border Color G", 160, 32, self.border_color_g)?;
        bits.put("Sampler: Border Color B", 192, 32, self.border_color_b)?;
        bits.put("Sampler: Border Color A", 224, 32, self.border_color_a)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Texture {
    pub r#type: u32,
    pub dimension: TextureDimension,
    pub sample_corner_position: bool,
    pub normalize_coordinates: bool,
    pub format: PixelFormat,
    pub width: u32,
    pub height: u32,
    pub swizzle: [Channel; 4],
    pub texel_ordering: TextureLayout,
    pub levels: u32,
    pub minimum_level: u32,
    pub minimum_lod: f32,
    pub sample_count: u32,
    pub maximum_lod: f32,
    pub surfaces: u64,
    pub array_size: u32,
    pub depth: u32,
}
impl Texture {
    pub const SIZE: usize = 32;
    pub const ALIGN: usize = 32;
    pub fn new(format: PixelFormat, swizzle: [Channel; 4], texel_ordering: TextureLayout) -> Self {
        Self {
            r#type: 2,
            dimension: TextureDimension::Cube,
            sample_corner_position: false,
            normalize_coordinates: false,
            format,
            width: 0,
            height: 0,
            swizzle,
            texel_ordering,
            levels: 1,
            minimum_level: 0,
            minimum_lod: 0.0,
            sample_count: 1,
            maximum_lod: 0.0,
            surfaces: 0,
            array_size: 1,
            depth: 1,
        }
    }
    pub fn pack(&self) -> Result<[u32; 8], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put("Texture: Type", 0, 4, self.r#type)?;
        bits.put("Texture: Dimension", 4, 2, self.dimension as u32)?;
        bits.put("Texture: Sample corner position", 8, 1, self.sample_corner_position)?;
        bits.put("Texture: Normalize coordinates", 9, 1, self.normalize_coordinates)?;
        bits.put("Texture: Format", 10, 22, self.format.bits())?;
        bits.put_encoded("Texture: Width", 32, 16, minus(self.width, 1))?;
        bits.put_encoded("Texture: Height", 48, 16, minus(self.height, 1))?;
        bits.put("Texture: Swizzle", 64, 12, swizzle(self.swizzle))?;
        bits.put("Texture: Texel ordering", 76, 4, self.texel_ordering as u32)?;
        bits.put_encoded("Texture: Levels", 80, 5, minus(self.levels, 1))?;
        bits.put("Texture: Minimum level", 88, 5, self.minimum_level)?;
        bits.put_encoded("Texture: Minimum LOD", 96, 13, unsigned_lod(self.minimum_lod))?;
        bits.put_encoded("Texture: Sample count", 109, 3, log2(self.sample_count))?;
        bits.put_encoded("Texture: Maximum LOD", 112, 13, unsigned_lod(self.maximum_lod))?;
        bits.put("Texture: Surfaces", 128, 64, self.surfaces)?;
        bits.put_encoded("Texture: Array size", 192, 16, minus(self.array_size, 1))?;
        bits.put_encoded("Texture: Depth", 224, 16, minus(self.depth, 1))?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct RendererProperties {
    pub uniform_buffer_count: u32,
    pub depth_source: DepthSource,
    pub shader_contains_barrier: bool,
    pub shader_register_allocation: ShaderRegisterAllocation,
    pub secondary_shader_register_allocation: ShaderRegisterAllocation,
    pub shader_modifies_coverage: bool,
    pub allow_forward_pixel_to_kill: bool,
    pub allow_forward_pixel_to_be_killed: bool,
    pub pixel_kill_operation: PixelKill,
    pub zs_update_operation: PixelKill,
    pub point_sprite_coord_origin_max_y: bool,
    pub stencil_from_shader: bool,
    pub shader_wait_dependency_6: bool,
    pub shader_wait_dependency_7: bool,
}
impl RendererProperties {
    pub const SIZE: usize = 4;
    pub fn pack(&self) -> Result<[u32; 1], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put("Renderer Properties: Uniform buffer count", 0, 8, self.uniform_buffer_count)?;
        bits.put("Renderer Properties: Depth source", 8, 2, self.depth_source as u32)?;
        bits.put(
            "Renderer Properties: Shader contains barrier",
            11,
            1,
            self.shader_contains_barrier,
        )?;
        bits.put(
            "Renderer Properties: Shader register allocation",
            12,
            2,
            self.shader_register_allocation as u32,
        )?;
        bits.put(
            "Renderer Properties: Secondary shader register allocation",
            14,
            2,
            self.secondary_shader_register_allocation as u32,
        )?;
        bits.put(
            "Renderer Properties: Shader modifies coverage",
            16,
            1,
            self.shader_modifies_coverage,
        )?;
        bits.put(
            "Renderer Properties: Allow forward pixel to kill",
            19,
            1,
            self.allow_forward_pixel_to_kill,
        )?;
        bits.put(
            "Renderer Properties: Allow forward pixel to be killed",
            20,
            1,
            self.allow_forward_pixel_to_be_killed,
        )?;
        bits.put(
            "Renderer Properties: Pixel kill operation",
            21,
            2,
            self.pixel_kill_operation as u32,
        )?;
        bits.put(
            "Renderer Properties: ZS update operation",
            23,
            2,
            self.zs_update_operation as u32,
        )?;
        bits.put(
            "Renderer Properties: Point sprite coord origin max Y",
            27,
            1,
            self.point_sprite_coord_origin_max_y,
        )?;
        bits.put("Renderer Properties: Stencil from shader", 28, 1, self.stencil_from_shader)?;
        bits.put(
            "Renderer Properties: Shader wait dependency 6",
            30,
            1,
            self.shader_wait_dependency_6,
        )?;
        bits.put(
            "Renderer Properties: Shader wait dependency 7",
            31,
            1,
            self.shader_wait_dependency_7,
        )?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct ComputePreload {
    pub pc: bool,
    pub local_invocation_xy: bool,
    pub local_invocation_z: bool,
    pub work_group_x: bool,
    pub work_group_y: bool,
    pub work_group_z: bool,
    pub global_invocation_x: bool,
    pub global_invocation_y: bool,
    pub global_invocation_z: bool,
}
impl ComputePreload {
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put("Compute Preload: PC", 6, 1, self.pc)?;
        bits.put("Compute Preload: Local Invocation XY", 7, 1, self.local_invocation_xy)?;
        bits.put("Compute Preload: Local Invocation Z", 8, 1, self.local_invocation_z)?;
        bits.put("Compute Preload: Work group X", 9, 1, self.work_group_x)?;
        bits.put("Compute Preload: Work group Y", 10, 1, self.work_group_y)?;
        bits.put("Compute Preload: Work group Z", 11, 1, self.work_group_z)?;
        bits.put("Compute Preload: Global Invocation X", 12, 1, self.global_invocation_x)?;
        bits.put("Compute Preload: Global Invocation Y", 13, 1, self.global_invocation_y)?;
        bits.put("Compute Preload: Global Invocation Z", 14, 1, self.global_invocation_z)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct VertexPreload {
    pub warp_limit: WarpLimit,
    pub pc: bool,
    pub position_result_address_lo: bool,
    pub position_result_address_hi: bool,
    pub vertex_id: bool,
    pub instance_id: bool,
}
impl VertexPreload {
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put("Vertex Preload: Warp limit", 0, 2, self.warp_limit as u32)?;
        bits.put("Vertex Preload: PC", 6, 1, self.pc)?;
        bits.put(
            "Vertex Preload: Position result address lo",
            10,
            1,
            self.position_result_address_lo,
        )?;
        bits.put(
            "Vertex Preload: Position result address hi",
            11,
            1,
            self.position_result_address_hi,
        )?;
        bits.put("Vertex Preload: Vertex ID", 13, 1, self.vertex_id)?;
        bits.put("Vertex Preload: Instance ID", 14, 1, self.instance_id)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct FragmentPreload {
    pub pc: bool,
    pub coverage: bool,
    pub primitive_id: bool,
    pub primitive_flags: bool,
    pub fragment_position: bool,
    pub sample_mask_id: bool,
}
impl FragmentPreload {
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put("Fragment Preload: PC", 6, 1, self.pc)?;
        bits.put("Fragment Preload: Coverage", 7, 1, self.coverage)?;
        bits.put("Fragment Preload: Primitive ID", 9, 1, self.primitive_id)?;
        bits.put("Fragment Preload: Primitive flags", 10, 1, self.primitive_flags)?;
        bits.put("Fragment Preload: Fragment position", 11, 1, self.fragment_position)?;
        bits.put("Fragment Preload: Sample mask/ID", 13, 1, self.sample_mask_id)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Preload {
    pub stage: StagePreload,
    pub uniform_count: u32,
}
impl Preload {
    pub const SIZE: usize = 4;
    pub fn pack(&self) -> Result<[u32; 1], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        self.stage.write(bits)?;
        bits.put("Preload: Uniform count", 15, 7, self.uniform_count)?;
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum StagePreload {
    Compute(ComputePreload),
    Vertex(VertexPreload),
    Fragment(FragmentPreload),
}
impl Default for StagePreload {
    fn default() -> Self {
        Self::Compute(ComputePreload::default())
    }
}
impl StagePreload {
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        match *self {
            Self::Compute(compute) => {
                compute.write(bits)?;
            }
            Self::Vertex(vertex) => {
                vertex.write(bits)?;
            }
            Self::Fragment(fragment) => {
                fragment.write(bits)?;
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Shader {
    pub shader: u64,
    pub sampler_count: u32,
    pub texture_count: u32,
    pub attribute_count: u32,
    pub varying_count: u32,
}
impl Shader {
    pub const SIZE: usize = 16;
    pub fn pack(&self) -> Result<[u32; 4], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put("Shader: Shader", 0, 64, self.shader)?;
        bits.put("Shader: Sampler count", 64, 16, self.sampler_count)?;
        bits.put("Shader: Texture count", 80, 16, self.texture_count)?;
        bits.put("Shader: Attribute count", 96, 16, self.attribute_count)?;
        bits.put("Shader: Varying count", 112, 16, self.varying_count)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct MultisampleMisc {
    pub sample_mask: u32,
    pub multisample_enable: bool,
    pub multisample_late_coverage: bool,
    pub evaluate_per_sample: bool,
    pub fixed_function_depth_range_fixed: bool,
    pub shader_depth_range_fixed: bool,
    pub overdraw_alpha1: bool,
    pub overdraw_alpha0: bool,
    pub depth_function: Func,
    pub depth_write_mask: bool,
    pub fixed_function_near_discard: bool,
    pub fixed_function_far_discard: bool,
    pub fragment_near_discard: bool,
    pub fragment_far_discard: bool,
}
impl MultisampleMisc {
    pub const SIZE: usize = 4;
    pub fn pack(&self) -> Result<[u32; 1], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put("Multisample, Misc: Sample mask", 0, 16, self.sample_mask)?;
        bits.put("Multisample, Misc: Multisample enable", 16, 1, self.multisample_enable)?;
        bits.put(
            "Multisample, Misc: Multisample late coverage",
            17,
            1,
            self.multisample_late_coverage,
        )?;
        bits.put("Multisample, Misc: Evaluate per-sample", 18, 1, self.evaluate_per_sample)?;
        bits.put(
            "Multisample, Misc: Fixed-function depth range fixed",
            19,
            1,
            self.fixed_function_depth_range_fixed,
        )?;
        bits.put(
            "Multisample, Misc: Shader depth range fixed",
            20,
            1,
            self.shader_depth_range_fixed,
        )?;
        bits.put("Multisample, Misc: Overdraw alpha1", 22, 1, self.overdraw_alpha1)?;
        bits.put("Multisample, Misc: Overdraw alpha0", 23, 1, self.overdraw_alpha0)?;
        bits.put("Multisample, Misc: Depth function", 24, 3, self.depth_function as u32)?;
        bits.put("Multisample, Misc: Depth write mask", 27, 1, self.depth_write_mask)?;
        bits.put(
            "Multisample, Misc: Fixed-function near discard",
            28,
            1,
            self.fixed_function_near_discard,
        )?;
        bits.put(
            "Multisample, Misc: Fixed-function far discard",
            29,
            1,
            self.fixed_function_far_discard,
        )?;
        bits.put("Multisample, Misc: Fragment near discard", 30, 1, self.fragment_near_discard)?;
        bits.put("Multisample, Misc: Fragment far discard", 31, 1, self.fragment_far_discard)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct StencilMaskMisc {
    pub stencil_mask_front: u32,
    pub stencil_mask_back: u32,
    pub stencil_enable: bool,
    pub alpha_to_coverage: bool,
    pub alpha_to_coverage_invert: bool,
    pub alpha_test_compare_function: Func,
    pub force_seamless_cubemaps: bool,
    pub front_facing_depth_bias: bool,
    pub back_facing_depth_bias: bool,
    pub aligned_line_ends: bool,
    pub point_snap: bool,
}
impl StencilMaskMisc {
    pub const SIZE: usize = 4;
    pub fn pack(&self) -> Result<[u32; 1], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put("Stencil Mask, Misc: Stencil mask front", 0, 8, self.stencil_mask_front)?;
        bits.put("Stencil Mask, Misc: Stencil mask back", 8, 8, self.stencil_mask_back)?;
        bits.put("Stencil Mask, Misc: Stencil enable", 16, 1, self.stencil_enable)?;
        bits.put("Stencil Mask, Misc: Alpha-to-coverage", 17, 1, self.alpha_to_coverage)?;
        bits.put(
            "Stencil Mask, Misc: Alpha-to-coverage Invert",
            18,
            1,
            self.alpha_to_coverage_invert,
        )?;
        bits.put(
            "Stencil Mask, Misc: Alpha test compare function",
            21,
            3,
            self.alpha_test_compare_function as u32,
        )?;
        bits.put(
            "Stencil Mask, Misc: Force seamless cubemaps",
            26,
            1,
            self.force_seamless_cubemaps,
        )?;
        bits.put(
            "Stencil Mask, Misc: Front-facing depth bias",
            28,
            1,
            self.front_facing_depth_bias,
        )?;
        bits.put("Stencil Mask, Misc: Back-facing depth bias", 29, 1, self.back_facing_depth_bias)?;
        bits.put("Stencil Mask, Misc: Aligned line-ends", 30, 1, self.aligned_line_ends)?;
        bits.put("Stencil Mask, Misc: Point snap", 31, 1, self.point_snap)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Stencil {
    pub reference_value: u32,
    pub mask: u32,
    pub compare_function: Func,
    pub stencil_fail: StencilOp,
    pub depth_fail: StencilOp,
    pub depth_pass: StencilOp,
}
impl Stencil {
    pub const SIZE: usize = 4;
    pub fn pack(&self) -> Result<[u32; 1], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put("Stencil: Reference Value", 0, 8, self.reference_value)?;
        bits.put("Stencil: Mask", 8, 8, self.mask)?;
        bits.put("Stencil: Compare Function", 16, 3, self.compare_function as u32)?;
        bits.put("Stencil: Stencil Fail", 19, 3, self.stencil_fail as u32)?;
        bits.put("Stencil: Depth Fail", 22, 3, self.depth_fail as u32)?;
        bits.put("Stencil: Depth Pass", 25, 3, self.depth_pass as u32)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LdVarPreload {
    pub varying_index: u32,
    pub register_format: MessagePreloadRegisterFormat,
    pub num_components: u32,
}
impl Default for LdVarPreload {
    fn default() -> Self {
        Self {
            varying_index: 0,
            register_format: MessagePreloadRegisterFormat::F32,
            num_components: 1,
        }
    }
}
impl LdVarPreload {
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put("LD_VAR Preload: Varying Index", 4, 5, self.varying_index)?;
        bits.put("LD_VAR Preload: Register Format", 9, 2, self.register_format as u32)?;
        bits.put_encoded("LD_VAR Preload: Num Components", 11, 2, minus(self.num_components, 1))?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct VarTexPreload {
    pub varying_index: u32,
    pub texture_index: u32,
    pub register_format: MessagePreloadRegisterFormat,
    pub skip: bool,
    pub zero_lod: bool,
}
impl VarTexPreload {
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put("VAR_TEX Preload: Varying Index", 4, 3, self.varying_index)?;
        bits.put("VAR_TEX Preload: Texture Index", 7, 2, self.texture_index)?;
        bits.put("VAR_TEX Preload: Register Format", 9, 2, self.register_format as u32)?;
        bits.put("VAR_TEX Preload: Skip", 14, 1, self.skip)?;
        bits.put("VAR_TEX Preload: Zero LOD", 15, 1, self.zero_lod)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub enum MessagePreload {
    #[default]
    Disabled,
    LdVar(LdVarPreload),
    VarTex(VarTexPreload),
}
impl MessagePreload {
    pub const SIZE: usize = 4;
    pub fn pack(&self) -> Result<[u32; 1], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        match *self {
            Self::Disabled => {
                bits.put("Message Preload: Type", 0, 4, MessageType::Disabled as u32)?;
            }
            Self::LdVar(ld_var) => {
                bits.put("Message Preload: Type", 0, 4, MessageType::LdVar as u32)?;
                ld_var.write(bits)?;
            }
            Self::VarTex(var_tex) => {
                bits.put("Message Preload: Type", 0, 4, MessageType::VarTex as u32)?;
                var_tex.write(bits)?;
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct RendererState {
    pub shader: Shader,
    pub properties: RendererProperties,
    pub depth_units: f32,
    pub depth_factor: f32,
    pub depth_bias_clamp: f32,
    pub multisample_misc: MultisampleMisc,
    pub stencil_mask_misc: StencilMaskMisc,
    pub stencil_front: Stencil,
    pub stencil_back: Stencil,
    pub preload: Preload,
    pub secondary_preload: Preload,
    pub secondary_shader_or_message_preloads: SecondaryShaderOrMessagePreloads,
}
impl RendererState {
    pub const SIZE: usize = 64;
    pub const ALIGN: usize = 64;
    pub fn pack(&self) -> Result<[u32; 16], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        self.shader.write(bits)?;
        self.properties.write(&mut bits.at(128))?;
        bits.put("Renderer State: Depth units", 160, 32, self.depth_units.to_bits())?;
        bits.put("Renderer State: Depth factor", 192, 32, self.depth_factor.to_bits())?;
        bits.put("Renderer State: Depth bias clamp", 224, 32, self.depth_bias_clamp.to_bits())?;
        self.multisample_misc.write(&mut bits.at(256))?;
        self.stencil_mask_misc.write(&mut bits.at(288))?;
        self.stencil_front.write(&mut bits.at(320))?;
        self.stencil_back.write(&mut bits.at(352))?;
        self.preload.write(&mut bits.at(384))?;
        self.secondary_preload.write(&mut bits.at(416))?;
        self.secondary_shader_or_message_preloads.write(bits)?;
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum SecondaryShaderOrMessagePreloads {
    SecondaryShader(u64),
    MessagePreloads { message_preload_1: MessagePreload, message_preload_2: MessagePreload },
}
impl Default for SecondaryShaderOrMessagePreloads {
    fn default() -> Self {
        Self::SecondaryShader(0)
    }
}
impl SecondaryShaderOrMessagePreloads {
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        match *self {
            Self::SecondaryShader(secondary_shader) => {
                bits.put("Renderer State: Secondary shader", 448, 64, secondary_shader)?;
            }
            Self::MessagePreloads { message_preload_1, message_preload_2 } => {
                message_preload_1.write(&mut bits.at(480))?;
                message_preload_2.write(&mut bits.at(496))?;
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct UniformBuffer {
    pub entries: u32,
    pub pointer: u64,
}
impl UniformBuffer {
    pub const POINTER_ELEMENT_SIZE: usize = 16;
    pub const SIZE: usize = 8;
    pub const ALIGN: usize = 8;
    pub fn pack(&self) -> Result<[u32; 2], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put_encoded("Uniform Buffer: Entries", 0, 12, minus(self.entries, 1))?;
        bits.put_encoded("Uniform Buffer: Pointer", 12, 52, shr(self.pointer, 4))?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Viewport {
    pub minimum_x: f32,
    pub minimum_y: f32,
    pub maximum_x: f32,
    pub maximum_y: f32,
    pub minimum_z: f32,
    pub maximum_z: f32,
    pub scissor_minimum_x: u32,
    pub scissor_minimum_y: u32,
    pub scissor_maximum_x: u32,
    pub scissor_maximum_y: u32,
}
impl Default for Viewport {
    fn default() -> Self {
        Self {
            minimum_x: f32::NEG_INFINITY,
            minimum_y: f32::NEG_INFINITY,
            maximum_x: f32::INFINITY,
            maximum_y: f32::INFINITY,
            minimum_z: 0.0,
            maximum_z: 1.0,
            scissor_minimum_x: 0,
            scissor_minimum_y: 0,
            scissor_maximum_x: 0,
            scissor_maximum_y: 0,
        }
    }
}
impl Viewport {
    pub const SIZE: usize = 32;
    pub const ALIGN: usize = 32;
    pub fn pack(&self) -> Result<[u32; 8], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put("Viewport: Minimum X", 0, 32, self.minimum_x.to_bits())?;
        bits.put("Viewport: Minimum Y", 32, 32, self.minimum_y.to_bits())?;
        bits.put("Viewport: Maximum X", 64, 32, self.maximum_x.to_bits())?;
        bits.put("Viewport: Maximum Y", 96, 32, self.maximum_y.to_bits())?;
        bits.put("Viewport: Minimum Z", 128, 32, self.minimum_z.to_bits())?;
        bits.put("Viewport: Maximum Z", 160, 32, self.maximum_z.to_bits())?;
        bits.put("Viewport: Scissor Minimum X", 192, 16, self.scissor_minimum_x)?;
        bits.put("Viewport: Scissor Minimum Y", 208, 16, self.scissor_minimum_y)?;
        bits.put("Viewport: Scissor Maximum X", 224, 16, self.scissor_maximum_x)?;
        bits.put("Viewport: Scissor Maximum Y", 240, 16, self.scissor_maximum_y)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct LocalStorage {
    pub tls_size: u32,
    pub tls_initial_stack_pointer_offset: u32,
    pub wls_instances: u32,
    pub wls_size_base: u32,
    pub wls_size_scale: u32,
    pub tls_base_pointer: u64,
    pub wls_base_pointer: u64,
}
impl Default for LocalStorage {
    fn default() -> Self {
        Self {
            tls_size: 0,
            tls_initial_stack_pointer_offset: 0,
            wls_instances: Self::WLS_INSTANCES_NO_WORKGROUP_MEM,
            wls_size_base: 0,
            wls_size_scale: 0,
            tls_base_pointer: 0,
            wls_base_pointer: 0,
        }
    }
}
impl LocalStorage {
    pub const WLS_INSTANCES_NO_WORKGROUP_MEM: u32 = 0x80000000;
    pub const SIZE: usize = 32;
    pub const ALIGN: usize = 64;
    pub fn pack(&self) -> Result<[u32; 8], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put("Local Storage: TLS Size", 0, 5, self.tls_size)?;
        bits.put(
            "Local Storage: TLS Initial Stack Pointer Offset",
            5,
            27,
            self.tls_initial_stack_pointer_offset,
        )?;
        bits.put_encoded("Local Storage: WLS Instances", 32, 5, log2(self.wls_instances))?;
        bits.put("Local Storage: WLS Size Base", 37, 2, self.wls_size_base)?;
        bits.put("Local Storage: WLS Size Scale", 40, 5, self.wls_size_scale)?;
        bits.put("Local Storage: TLS Base Pointer", 64, 64, self.tls_base_pointer)?;
        bits.put("Local Storage: WLS Base Pointer", 128, 64, self.wls_base_pointer)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct RtBuffer {
    pub base: u64,
    pub row_stride: u32,
    pub surface_stride: u32,
}
impl RtBuffer {
    pub const SIZE: usize = 16;
    pub fn pack(&self) -> Result<[u32; 4], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put("RT Buffer: Base", 0, 64, self.base)?;
        bits.put("RT Buffer: Row Stride", 64, 32, self.row_stride)?;
        bits.put("RT Buffer: Surface Stride", 96, 32, self.surface_stride)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FramebufferParameters {
    pub pre_frame_0: PrePostFrameShaderMode,
    pub pre_frame_1: PrePostFrameShaderMode,
    pub post_frame: PrePostFrameShaderMode,
    pub sample_locations: u64,
    pub frame_shader_dcds: u64,
    pub width: u32,
    pub height: u32,
    pub bound_min_x: u32,
    pub bound_min_y: u32,
    pub bound_max_x: u32,
    pub bound_max_y: u32,
    pub sample_count: u32,
    pub sample_pattern: SamplePattern,
    pub tie_break_rule: TieBreakRule,
    pub effective_tile_size: u32,
    pub x_downsampling_scale: u32,
    pub y_downsampling_scale: u32,
    pub render_target_count: u32,
    pub color_buffer_allocation: u32,
    pub s_clear: u32,
    pub s_write_enable: bool,
    pub s_preload_enable: bool,
    pub s_unload_enable: bool,
    pub z_internal_format: ZInternalFormat,
    pub z_write_enable: bool,
    pub z_preload_enable: bool,
    pub z_unload_enable: bool,
    pub has_zs_crc_extension: bool,
    pub empty_tile_read_enable: bool,
    pub empty_tile_write_enable: bool,
    pub crc_read_enable: bool,
    pub crc_write_enable: bool,
    pub z_clear: f32,
    pub tiler: u64,
}
impl Default for FramebufferParameters {
    fn default() -> Self {
        Self {
            pre_frame_0: PrePostFrameShaderMode::Never,
            pre_frame_1: PrePostFrameShaderMode::Never,
            post_frame: PrePostFrameShaderMode::Never,
            sample_locations: 0,
            frame_shader_dcds: 0,
            width: 0,
            height: 0,
            bound_min_x: 0,
            bound_min_y: 0,
            bound_max_x: 0,
            bound_max_y: 0,
            sample_count: 1,
            sample_pattern: SamplePattern::SingleSampled,
            tie_break_rule: TieBreakRule::_0In180Out,
            effective_tile_size: 0,
            x_downsampling_scale: 0,
            y_downsampling_scale: 0,
            render_target_count: 0,
            color_buffer_allocation: 0,
            s_clear: 0,
            s_write_enable: false,
            s_preload_enable: false,
            s_unload_enable: false,
            z_internal_format: ZInternalFormat::D16,
            z_write_enable: false,
            z_preload_enable: false,
            z_unload_enable: false,
            has_zs_crc_extension: false,
            empty_tile_read_enable: false,
            empty_tile_write_enable: false,
            crc_read_enable: false,
            crc_write_enable: false,
            z_clear: 0.0,
            tiler: 0,
        }
    }
}
impl FramebufferParameters {
    pub const SIZE: usize = 64;
    pub fn pack(&self) -> Result<[u32; 16], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put("Framebuffer Parameters: Pre Frame 0", 0, 3, self.pre_frame_0 as u32)?;
        bits.put("Framebuffer Parameters: Pre Frame 1", 3, 3, self.pre_frame_1 as u32)?;
        bits.put("Framebuffer Parameters: Post Frame", 6, 3, self.post_frame as u32)?;
        bits.put("Framebuffer Parameters: Sample Locations", 128, 64, self.sample_locations)?;
        bits.put("Framebuffer Parameters: Frame Shader DCDs", 192, 64, self.frame_shader_dcds)?;
        bits.put_encoded("Framebuffer Parameters: Width", 256, 16, minus(self.width, 1))?;
        bits.put_encoded("Framebuffer Parameters: Height", 272, 16, minus(self.height, 1))?;
        bits.put("Framebuffer Parameters: Bound Min X", 288, 16, self.bound_min_x)?;
        bits.put("Framebuffer Parameters: Bound Min Y", 304, 16, self.bound_min_y)?;
        bits.put("Framebuffer Parameters: Bound Max X", 320, 16, self.bound_max_x)?;
        bits.put("Framebuffer Parameters: Bound Max Y", 336, 16, self.bound_max_y)?;
        bits.put_encoded("Framebuffer Parameters: Sample Count", 352, 3, log2(self.sample_count))?;
        bits.put("Framebuffer Parameters: Sample Pattern", 355, 3, self.sample_pattern as u32)?;
        bits.put("Framebuffer Parameters: Tie-Break Rule", 358, 3, self.tie_break_rule as u32)?;
        bits.put_encoded(
            "Framebuffer Parameters: Effective Tile Size",
            361,
            4,
            log2(self.effective_tile_size),
        )?;
        bits.put(
            "Framebuffer Parameters: X Downsampling Scale",
            365,
            3,
            self.x_downsampling_scale,
        )?;
        bits.put(
            "Framebuffer Parameters: Y Downsampling Scale",
            368,
            3,
            self.y_downsampling_scale,
        )?;
        bits.put_encoded(
            "Framebuffer Parameters: Render Target Count",
            371,
            4,
            minus(self.render_target_count, 1),
        )?;
        bits.put_encoded(
            "Framebuffer Parameters: Color Buffer Allocation",
            376,
            8,
            shr(self.color_buffer_allocation, 10),
        )?;
        bits.put("Framebuffer Parameters: S Clear", 384, 8, self.s_clear)?;
        bits.put("Framebuffer Parameters: S Write Enable", 392, 1, self.s_write_enable)?;
        bits.put("Framebuffer Parameters: S Preload Enable", 393, 1, self.s_preload_enable)?;
        bits.put("Framebuffer Parameters: S Unload Enable", 394, 1, self.s_unload_enable)?;
        bits.put(
            "Framebuffer Parameters: Z Internal Format",
            400,
            2,
            self.z_internal_format as u32,
        )?;
        bits.put("Framebuffer Parameters: Z Write Enable", 402, 1, self.z_write_enable)?;
        bits.put("Framebuffer Parameters: Z Preload Enable", 403, 1, self.z_preload_enable)?;
        bits.put("Framebuffer Parameters: Z Unload Enable", 404, 1, self.z_unload_enable)?;
        bits.put(
            "Framebuffer Parameters: Has ZS CRC Extension",
            405,
            1,
            self.has_zs_crc_extension,
        )?;
        bits.put(
            "Framebuffer Parameters: Empty Tile Read Enable",
            412,
            1,
            self.empty_tile_read_enable,
        )?;
        bits.put(
            "Framebuffer Parameters: Empty Tile Write Enable",
            413,
            1,
            self.empty_tile_write_enable,
        )?;
        bits.put("Framebuffer Parameters: CRC Read Enable", 414, 1, self.crc_read_enable)?;
        bits.put("Framebuffer Parameters: CRC Write Enable", 415, 1, self.crc_write_enable)?;
        bits.put("Framebuffer Parameters: Z Clear", 416, 32, self.z_clear.to_bits())?;
        bits.put("Framebuffer Parameters: Tiler", 448, 64, self.tiler)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Crc {
    pub base: u64,
    pub row_stride: u32,
    pub render_target: u32,
    pub clear_color: u64,
}
impl Crc {
    pub const SIZE: usize = 64;
    pub const ALIGN: usize = 64;
    pub fn pack(&self) -> Result<[u32; 16], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put("CRC: Base", 0, 64, self.base)?;
        bits.put("CRC: Row Stride", 64, 32, self.row_stride)?;
        bits.put("CRC: Render Target", 107, 3, self.render_target)?;
        bits.put("CRC: Clear Color", 384, 64, self.clear_color)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZsTarget {
    pub write_format: ZsFormat,
    pub block_format: BlockFormat,
    pub msaa: Msaa,
    pub clean_tile_write_enable: bool,
    pub base: u64,
    pub row_stride: u32,
    pub surface_stride: u32,
}
impl ZsTarget {
    pub const SIZE: usize = 64;
    pub const ALIGN: usize = 64;
    pub fn new(write_format: ZsFormat) -> Self {
        Self {
            write_format,
            block_format: BlockFormat::NoWrite,
            msaa: Msaa::Single,
            clean_tile_write_enable: false,
            base: 0,
            row_stride: 0,
            surface_stride: 0,
        }
    }
    pub fn pack(&self) -> Result<[u32; 16], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put("ZS Target: Write Format", 96, 4, self.write_format as u32)?;
        bits.put("ZS Target: Block Format", 100, 4, self.block_format as u32)?;
        bits.put("ZS Target: MSAA", 104, 2, self.msaa as u32)?;
        bits.put("ZS Target: Clean Tile Write Enable", 106, 1, self.clean_tile_write_enable)?;
        bits.put("ZS Target: Base", 128, 64, self.base)?;
        bits.put("ZS Target: Row Stride", 192, 32, self.row_stride)?;
        bits.put("ZS Target: Surface Stride", 224, 32, self.surface_stride)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AfbcZsTarget {
    pub write_format: ZsFormat,
    pub block_format: BlockFormat,
    pub msaa: Msaa,
    pub clean_tile_write_enable: bool,
    pub reverse_issue_order: bool,
    pub header: u64,
    pub header_row_stride: u32,
    pub body: u64,
}
impl AfbcZsTarget {
    pub const SIZE: usize = 64;
    pub const ALIGN: usize = 64;
    pub fn new(write_format: ZsFormat) -> Self {
        Self {
            write_format,
            block_format: BlockFormat::NoWrite,
            msaa: Msaa::Single,
            clean_tile_write_enable: false,
            reverse_issue_order: false,
            header: 0,
            header_row_stride: 0,
            body: 0,
        }
    }
    pub fn pack(&self) -> Result<[u32; 16], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put("AFBC ZS Target: Write Format", 96, 4, self.write_format as u32)?;
        bits.put("AFBC ZS Target: Block Format", 100, 4, self.block_format as u32)?;
        bits.put("AFBC ZS Target: MSAA", 104, 2, self.msaa as u32)?;
        bits.put("AFBC ZS Target: Clean Tile Write Enable", 106, 1, self.clean_tile_write_enable)?;
        bits.put("AFBC ZS Target: Reverse Issue Order", 110, 1, self.reverse_issue_order)?;
        bits.put("AFBC ZS Target: Header", 128, 64, self.header)?;
        bits.put("AFBC ZS Target: Header Row Stride", 192, 13, self.header_row_stride)?;
        bits.put("AFBC ZS Target: Body", 256, 64, self.body)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct STarget {
    pub clean_tile_write_enable: bool,
    pub write_format: SFormat,
    pub block_format: BlockFormat,
    pub msaa: Msaa,
    pub base: u64,
    pub row_stride: u32,
    pub surface_stride: u32,
}
impl STarget {
    pub const SIZE: usize = 64;
    pub const ALIGN: usize = 64;
    pub fn new(write_format: SFormat) -> Self {
        Self {
            clean_tile_write_enable: false,
            write_format,
            block_format: BlockFormat::NoWrite,
            msaa: Msaa::Single,
            base: 0,
            row_stride: 0,
            surface_stride: 0,
        }
    }
    pub fn pack(&self) -> Result<[u32; 16], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put("S Target: Clean Tile Write Enable", 106, 1, self.clean_tile_write_enable)?;
        bits.put("S Target: Write Format", 112, 4, self.write_format as u32)?;
        bits.put("S Target: Block Format", 116, 4, self.block_format as u32)?;
        bits.put("S Target: MSAA", 120, 2, self.msaa as u32)?;
        bits.put("S Target: Base", 256, 64, self.base)?;
        bits.put("S Target: Row Stride", 320, 32, self.row_stride)?;
        bits.put("S Target: Surface Stride", 352, 32, self.surface_stride)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct ZsCrcExtension {
    pub crc: Crc,
    pub target: ZsCrcExtensionTarget,
}
impl ZsCrcExtension {
    pub const SIZE: usize = 64;
    pub const ALIGN: usize = 64;
    pub fn new(target: ZsCrcExtensionTarget) -> Self {
        Self { crc: Crc::default(), target }
    }
    pub fn pack(&self) -> Result<[u32; 16], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        self.crc.write(bits)?;
        self.target.write(bits)?;
        Ok(())
    }
}
#[derive(Clone, Copy, Debug, PartialEq)]
pub enum ZsCrcExtensionTarget {
    Zs(ZsTarget),
    AfbcZs(AfbcZsTarget),
    S(STarget),
}
impl ZsCrcExtensionTarget {
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        match *self {
            Self::Zs(zs) => {
                zs.write(bits)?;
            }
            Self::AfbcZs(afbc_zs) => {
                afbc_zs.write(bits)?;
            }
            Self::S(s) => {
                s.write(bits)?;
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct RtClear {
    pub color_0: u32,
    pub color_1: u32,
    pub color_2: u32,
    pub color_3: u32,
}
impl RtClear {
    pub const SIZE: usize = 16;
    pub fn pack(&self) -> Result<[u32; 4], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put("RT Clear: Color 0", 0, 32, self.color_0)?;
        bits.put("RT Clear: Color 1", 32, 32, self.color_1)?;
        bits.put("RT Clear: Color 2", 64, 32, self.color_2)?;
        bits.put("RT Clear: Color 3", 96, 32, self.color_3)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct RgbRenderTarget {
    pub internal_buffer_offset: u32,
    pub yuv_enable: bool,
    pub dithered_clear: bool,
    pub internal_format: ColorBufferInternalFormat,
    pub write_enable: bool,
    pub writeback_format: ColorFormat,
    pub writeback_block_format: BlockFormat,
    pub writeback_msaa: Msaa,
    pub srgb: bool,
    pub dithering_enable: bool,
    pub swizzle: [Channel; 4],
    pub clean_tile_write_enable: bool,
    pub writeback_buffer: RtBuffer,
    pub clear: RtClear,
}
impl RgbRenderTarget {
    pub const SIZE: usize = 64;
    pub const ALIGN: usize = 64;
    pub fn new(swizzle: [Channel; 4]) -> Self {
        Self {
            internal_buffer_offset: 0,
            yuv_enable: false,
            dithered_clear: false,
            internal_format: ColorBufferInternalFormat::RawValue,
            write_enable: false,
            writeback_format: ColorFormat::Raw8,
            writeback_block_format: BlockFormat::NoWrite,
            writeback_msaa: Msaa::Single,
            srgb: false,
            dithering_enable: false,
            swizzle,
            clean_tile_write_enable: false,
            writeback_buffer: RtBuffer::default(),
            clear: RtClear::default(),
        }
    }
    pub fn pack(&self) -> Result<[u32; 16], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put_encoded(
            "RGB Render Target: Internal Buffer Offset",
            4,
            12,
            shr(self.internal_buffer_offset, 4),
        )?;
        bits.put("RGB Render Target: YUV Enable", 24, 1, self.yuv_enable)?;
        bits.put("RGB Render Target: Dithered Clear", 25, 1, self.dithered_clear)?;
        bits.put("RGB Render Target: Internal Format", 26, 6, self.internal_format as u32)?;
        bits.put("RGB Render Target: Write Enable", 32, 1, self.write_enable)?;
        bits.put("RGB Render Target: Writeback Format", 35, 5, self.writeback_format as u32)?;
        bits.put(
            "RGB Render Target: Writeback Block Format",
            40,
            4,
            self.writeback_block_format as u32,
        )?;
        bits.put("RGB Render Target: Writeback MSAA", 44, 2, self.writeback_msaa as u32)?;
        bits.put("RGB Render Target: sRGB", 46, 1, self.srgb)?;
        bits.put("RGB Render Target: Dithering Enable", 47, 1, self.dithering_enable)?;
        bits.put("RGB Render Target: Swizzle", 48, 12, swizzle(self.swizzle))?;
        bits.put(
            "RGB Render Target: Clean Tile Write Enable",
            63,
            1,
            self.clean_tile_write_enable,
        )?;
        self.writeback_buffer.write(&mut bits.at(256))?;
        self.clear.write(&mut bits.at(384))?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct YuvRenderTarget {
    pub internal_buffer_offset: u32,
    pub yuv_enable: bool,
    pub dithered_clear: bool,
    pub internal_format: ColorBufferInternalFormat,
    pub write_enable: bool,
    pub writeback_format: ColorFormat,
    pub writeback_block_format: BlockFormat,
    pub writeback_msaa: Msaa,
    pub srgb: bool,
    pub dithering_enable: bool,
    pub swizzle: [Channel; 4],
    pub clean_tile_write_enable: bool,
    pub yuv_swizzle: YuvSwizzle,
    pub full_range: bool,
    pub conversion_mode: YuvConversionMode,
    pub cr_siting: YuvCrSiting,
    pub unsigned_cr_range: bool,
    pub plane_0_base: u64,
    pub plane_1_base: u64,
    pub plane_2_base: u64,
    pub plane_0_stride: u32,
    pub plane_1_2_stride: u32,
    pub clear: RtClear,
}
impl YuvRenderTarget {
    pub const SIZE: usize = 64;
    pub const ALIGN: usize = 64;
    pub fn new(swizzle: [Channel; 4]) -> Self {
        Self {
            internal_buffer_offset: 0,
            yuv_enable: true,
            dithered_clear: false,
            internal_format: ColorBufferInternalFormat::RawValue,
            write_enable: false,
            writeback_format: ColorFormat::Raw8,
            writeback_block_format: BlockFormat::NoWrite,
            writeback_msaa: Msaa::Single,
            srgb: false,
            dithering_enable: false,
            swizzle,
            clean_tile_write_enable: false,
            yuv_swizzle: YuvSwizzle::Yuva,
            full_range: false,
            conversion_mode: YuvConversionMode::NoConversion,
            cr_siting: YuvCrSiting::CoSited,
            unsigned_cr_range: false,
            plane_0_base: 0,
            plane_1_base: 0,
            plane_2_base: 0,
            plane_0_stride: 0,
            plane_1_2_stride: 0,
            clear: RtClear::default(),
        }
    }
    pub fn pack(&self) -> Result<[u32; 16], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put_encoded(
            "YUV Render Target: Internal Buffer Offset",
            4,
            12,
            shr(self.internal_buffer_offset, 4),
        )?;
        bits.put("YUV Render Target: YUV Enable", 24, 1, self.yuv_enable)?;
        bits.put("YUV Render Target: Dithered Clear", 25, 1, self.dithered_clear)?;
        bits.put("YUV Render Target: Internal Format", 26, 6, self.internal_format as u32)?;
        bits.put("YUV Render Target: Write Enable", 32, 1, self.write_enable)?;
        bits.put("YUV Render Target: Writeback Format", 35, 5, self.writeback_format as u32)?;
        bits.put(
            "YUV Render Target: Writeback Block Format",
            40,
            4,
            self.writeback_block_format as u32,
        )?;
        bits.put("YUV Render Target: Writeback MSAA", 44, 2, self.writeback_msaa as u32)?;
        bits.put("YUV Render Target: sRGB", 46, 1, self.srgb)?;
        bits.put("YUV Render Target: Dithering Enable", 47, 1, self.dithering_enable)?;
        bits.put("YUV Render Target: Swizzle", 48, 12, swizzle(self.swizzle))?;
        bits.put(
            "YUV Render Target: Clean Tile Write Enable",
            63,
            1,
            self.clean_tile_write_enable,
        )?;
        bits.put("YUV Render Target: YUV swizzle", 80, 3, self.yuv_swizzle as u32)?;
        bits.put("YUV Render Target: Full Range", 84, 1, self.full_range)?;
        bits.put("YUV Render Target: Conversion Mode", 85, 4, self.conversion_mode as u32)?;
        bits.put("YUV Render Target: Cr Siting", 89, 3, self.cr_siting as u32)?;
        bits.put("YUV Render Target: Unsigned Cr Range", 92, 1, self.unsigned_cr_range)?;
        bits.put("YUV Render Target: Plane 0 Base", 128, 64, self.plane_0_base)?;
        bits.put("YUV Render Target: Plane 1 Base", 192, 64, self.plane_1_base)?;
        bits.put("YUV Render Target: Plane 2 Base", 256, 64, self.plane_2_base)?;
        bits.put("YUV Render Target: Plane 0 Stride", 320, 32, self.plane_0_stride)?;
        bits.put("YUV Render Target: Plane 1 2 Stride", 352, 32, self.plane_1_2_stride)?;
        self.clear.write(&mut bits.at(384))?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AfbcRgbRenderTarget {
    pub internal_buffer_offset: u32,
    pub yuv_enable: bool,
    pub dithered_clear: bool,
    pub internal_format: ColorBufferInternalFormat,
    pub write_enable: bool,
    pub writeback_format: ColorFormat,
    pub writeback_block_format: BlockFormat,
    pub writeback_msaa: Msaa,
    pub srgb: bool,
    pub dithering_enable: bool,
    pub swizzle: [Channel; 4],
    pub clean_tile_write_enable: bool,
    pub header: u64,
    pub row_stride: u32,
    pub chunk_size: u32,
    pub split_block: bool,
    pub wide_block: bool,
    pub reverse_issue_order: bool,
    pub yuv_transform: bool,
    pub body: u64,
    pub body_size: u32,
    pub clear: RtClear,
}
impl AfbcRgbRenderTarget {
    pub const SIZE: usize = 64;
    pub const ALIGN: usize = 64;
    pub fn new(swizzle: [Channel; 4]) -> Self {
        Self {
            internal_buffer_offset: 0,
            yuv_enable: false,
            dithered_clear: false,
            internal_format: ColorBufferInternalFormat::RawValue,
            write_enable: false,
            writeback_format: ColorFormat::Raw8,
            writeback_block_format: BlockFormat::NoWrite,
            writeback_msaa: Msaa::Single,
            srgb: false,
            dithering_enable: false,
            swizzle,
            clean_tile_write_enable: false,
            header: 0,
            row_stride: 0,
            chunk_size: 0,
            split_block: false,
            wide_block: false,
            reverse_issue_order: false,
            yuv_transform: false,
            body: 0,
            body_size: 0,
            clear: RtClear::default(),
        }
    }
    pub fn pack(&self) -> Result<[u32; 16], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put_encoded(
            "AFBC RGB Render Target: Internal Buffer Offset",
            4,
            12,
            shr(self.internal_buffer_offset, 4),
        )?;
        bits.put("AFBC RGB Render Target: YUV Enable", 24, 1, self.yuv_enable)?;
        bits.put("AFBC RGB Render Target: Dithered Clear", 25, 1, self.dithered_clear)?;
        bits.put("AFBC RGB Render Target: Internal Format", 26, 6, self.internal_format as u32)?;
        bits.put("AFBC RGB Render Target: Write Enable", 32, 1, self.write_enable)?;
        bits.put("AFBC RGB Render Target: Writeback Format", 35, 5, self.writeback_format as u32)?;
        bits.put(
            "AFBC RGB Render Target: Writeback Block Format",
            40,
            4,
            self.writeback_block_format as u32,
        )?;
        bits.put("AFBC RGB Render Target: Writeback MSAA", 44, 2, self.writeback_msaa as u32)?;
        bits.put("AFBC RGB Render Target: sRGB", 46, 1, self.srgb)?;
        bits.put("AFBC RGB Render Target: Dithering Enable", 47, 1, self.dithering_enable)?;
        bits.put("AFBC RGB Render Target: Swizzle", 48, 12, swizzle(self.swizzle))?;
        bits.put(
            "AFBC RGB Render Target: Clean Tile Write Enable",
            63,
            1,
            self.clean_tile_write_enable,
        )?;
        bits.put("AFBC RGB Render Target: Header", 128, 64, self.header)?;
        bits.put("AFBC RGB Render Target: Row Stride", 192, 13, self.row_stride)?;
        bits.put("AFBC RGB Render Target: Chunk Size", 224, 12, self.chunk_size)?;
        bits.put("AFBC RGB Render Target: Split Block", 242, 1, self.split_block)?;
        bits.put("AFBC RGB Render Target: Wide Block", 243, 1, self.wide_block)?;
        bits.put("AFBC RGB Render Target: Reverse Issue Order", 244, 1, self.reverse_issue_order)?;
        bits.put("AFBC RGB Render Target: YUV Transform", 241, 1, self.yuv_transform)?;
        bits.put("AFBC RGB Render Target: Body", 256, 64, self.body)?;
        bits.put("AFBC RGB Render Target: Body Size", 320, 32, self.body_size)?;
        self.clear.write(&mut bits.at(384))?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct AfbcYuvRenderTarget {
    pub internal_buffer_offset: u32,
    pub yuv_enable: bool,
    pub dithered_clear: bool,
    pub internal_format: ColorBufferInternalFormat,
    pub write_enable: bool,
    pub writeback_format: ColorFormat,
    pub writeback_block_format: BlockFormat,
    pub writeback_msaa: Msaa,
    pub srgb: bool,
    pub dithering_enable: bool,
    pub swizzle: [Channel; 4],
    pub clean_tile_write_enable: bool,
    pub yuv_swizzle: YuvSwizzle,
    pub full_range: bool,
    pub conversion_mode: YuvConversionMode,
    pub cr_siting: YuvCrSiting,
    pub unsigned_cr_range: bool,
    pub header: u64,
    pub row_stride: u32,
    pub chunk_size: u32,
    pub split_block: bool,
    pub wide_block: bool,
    pub reverse_issue_order: bool,
    pub yuv_transform: bool,
    pub body: u64,
    pub body_size: u32,
    pub clear: RtClear,
}
impl AfbcYuvRenderTarget {
    pub const SIZE: usize = 64;
    pub const ALIGN: usize = 64;
    pub fn new(swizzle: [Channel; 4]) -> Self {
        Self {
            internal_buffer_offset: 0,
            yuv_enable: true,
            dithered_clear: false,
            internal_format: ColorBufferInternalFormat::RawValue,
            write_enable: false,
            writeback_format: ColorFormat::Raw8,
            writeback_block_format: BlockFormat::NoWrite,
            writeback_msaa: Msaa::Single,
            srgb: false,
            dithering_enable: false,
            swizzle,
            clean_tile_write_enable: false,
            yuv_swizzle: YuvSwizzle::Yuva,
            full_range: false,
            conversion_mode: YuvConversionMode::NoConversion,
            cr_siting: YuvCrSiting::CoSited,
            unsigned_cr_range: false,
            header: 0,
            row_stride: 0,
            chunk_size: 0,
            split_block: false,
            wide_block: false,
            reverse_issue_order: false,
            yuv_transform: false,
            body: 0,
            body_size: 0,
            clear: RtClear::default(),
        }
    }
    pub fn pack(&self) -> Result<[u32; 16], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put_encoded(
            "AFBC YUV Render Target: Internal Buffer Offset",
            4,
            12,
            shr(self.internal_buffer_offset, 4),
        )?;
        bits.put("AFBC YUV Render Target: YUV Enable", 24, 1, self.yuv_enable)?;
        bits.put("AFBC YUV Render Target: Dithered Clear", 25, 1, self.dithered_clear)?;
        bits.put("AFBC YUV Render Target: Internal Format", 26, 6, self.internal_format as u32)?;
        bits.put("AFBC YUV Render Target: Write Enable", 32, 1, self.write_enable)?;
        bits.put("AFBC YUV Render Target: Writeback Format", 35, 5, self.writeback_format as u32)?;
        bits.put(
            "AFBC YUV Render Target: Writeback Block Format",
            40,
            4,
            self.writeback_block_format as u32,
        )?;
        bits.put("AFBC YUV Render Target: Writeback MSAA", 44, 2, self.writeback_msaa as u32)?;
        bits.put("AFBC YUV Render Target: sRGB", 46, 1, self.srgb)?;
        bits.put("AFBC YUV Render Target: Dithering Enable", 47, 1, self.dithering_enable)?;
        bits.put("AFBC YUV Render Target: Swizzle", 48, 12, swizzle(self.swizzle))?;
        bits.put(
            "AFBC YUV Render Target: Clean Tile Write Enable",
            63,
            1,
            self.clean_tile_write_enable,
        )?;
        bits.put("AFBC YUV Render Target: YUV swizzle", 80, 3, self.yuv_swizzle as u32)?;
        bits.put("AFBC YUV Render Target: Full Range", 84, 1, self.full_range)?;
        bits.put("AFBC YUV Render Target: Conversion Mode", 85, 4, self.conversion_mode as u32)?;
        bits.put("AFBC YUV Render Target: Cr Siting", 89, 3, self.cr_siting as u32)?;
        bits.put("AFBC YUV Render Target: Unsigned Cr Range", 92, 1, self.unsigned_cr_range)?;
        bits.put("AFBC YUV Render Target: Header", 128, 64, self.header)?;
        bits.put("AFBC YUV Render Target: Row Stride", 192, 13, self.row_stride)?;
        bits.put("AFBC YUV Render Target: Chunk Size", 224, 12, self.chunk_size)?;
        bits.put("AFBC YUV Render Target: Split Block", 242, 1, self.split_block)?;
        bits.put("AFBC YUV Render Target: Wide Block", 243, 1, self.wide_block)?;
        bits.put("AFBC YUV Render Target: Reverse Issue Order", 244, 1, self.reverse_issue_order)?;
        bits.put("AFBC YUV Render Target: YUV Transform", 241, 1, self.yuv_transform)?;
        bits.put("AFBC YUV Render Target: Body", 256, 64, self.body)?;
        bits.put("AFBC YUV Render Target: Body Size", 320, 32, self.body_size)?;
        self.clear.write(&mut bits.at(384))?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum RenderTarget {
    Rgb(RgbRenderTarget),
    Yuv(YuvRenderTarget),
    AfbcRgb(AfbcRgbRenderTarget),
    AfbcYuv(AfbcYuvRenderTarget),
}
impl RenderTarget {
    pub const SIZE: usize = 64;
    pub const ALIGN: usize = 64;
    pub fn pack(&self) -> Result<[u32; 16], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        match *self {
            Self::Rgb(rgb) => {
                rgb.write(bits)?;
            }
            Self::Yuv(yuv) => {
                yuv.write(bits)?;
            }
            Self::AfbcRgb(afbc_rgb) => {
                afbc_rgb.write(bits)?;
            }
            Self::AfbcYuv(afbc_yuv) => {
                afbc_yuv.write(bits)?;
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct TilerHeap {
    pub size: u32,
    pub base: u64,
    pub bottom: u64,
    pub top: u64,
}
impl TilerHeap {
    pub const SIZE: usize = 32;
    pub const ALIGN: usize = 64;
    pub fn pack(&self) -> Result<[u32; 8], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put_encoded("Tiler Heap: Size", 32, 32, align(self.size, 4096))?;
        bits.put("Tiler Heap: Base", 64, 64, self.base)?;
        bits.put("Tiler Heap: Bottom", 128, 64, self.bottom)?;
        bits.put("Tiler Heap: Top", 192, 64, self.top)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct TilerWeights {
    pub weight0: u32,
    pub weight1: u32,
    pub weight2: u32,
    pub weight3: u32,
    pub weight4: u32,
    pub weight5: u32,
    pub weight6: u32,
    pub weight7: u32,
}
impl TilerWeights {
    pub const SIZE: usize = 32;
    pub fn pack(&self) -> Result<[u32; 8], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put("Tiler Weights: Weight0", 16, 16, self.weight0)?;
        bits.put("Tiler Weights: Weight1", 48, 16, self.weight1)?;
        bits.put("Tiler Weights: Weight2", 80, 16, self.weight2)?;
        bits.put("Tiler Weights: Weight3", 112, 16, self.weight3)?;
        bits.put("Tiler Weights: Weight4", 144, 16, self.weight4)?;
        bits.put("Tiler Weights: Weight5", 176, 16, self.weight5)?;
        bits.put("Tiler Weights: Weight6", 208, 16, self.weight6)?;
        bits.put("Tiler Weights: Weight7", 240, 16, self.weight7)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct TilerState {
    pub word0: u32,
    pub word1: u32,
    pub word2: u32,
    pub word3: u32,
    pub word4: u32,
    pub word5: u32,
    pub word6: u32,
    pub word7: u32,
    pub word8: u32,
    pub word9: u32,
    pub word10: u32,
    pub word11: u32,
    pub word12: u32,
    pub word13: u32,
    pub word14: u32,
    pub word15: u32,
}
impl TilerState {
    pub const SIZE: usize = 64;
    pub fn pack(&self) -> Result<[u32; 16], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put("Tiler State: Word0", 0, 32, self.word0)?;
        bits.put("Tiler State: Word1", 32, 32, self.word1)?;
        bits.put("Tiler State: Word2", 64, 32, self.word2)?;
        bits.put("Tiler State: Word3", 96, 32, self.word3)?;
        bits.put("Tiler State: Word4", 128, 32, self.word4)?;
        bits.put("Tiler State: Word5", 160, 32, self.word5)?;
        bits.put("Tiler State: Word6", 192, 32, self.word6)?;
        bits.put("Tiler State: Word7", 224, 32, self.word7)?;
        bits.put("Tiler State: Word8", 256, 32, self.word8)?;
        bits.put("Tiler State: Word9", 288, 32, self.word9)?;
        bits.put("Tiler State: Word10", 320, 32, self.word10)?;
        bits.put("Tiler State: Word11", 352, 32, self.word11)?;
        bits.put("Tiler State: Word12", 384, 32, self.word12)?;
        bits.put("Tiler State: Word13", 416, 32, self.word13)?;
        bits.put("Tiler State: Word14", 448, 32, self.word14)?;
        bits.put("Tiler State: Word15", 480, 32, self.word15)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct TilerContext {
    pub polygon_list: u64,
    pub hierarchy_mask: u32,
    pub sample_pattern: SamplePattern,
    pub update_cost_table: bool,
    pub fb_width: u32,
    pub fb_height: u32,
    pub heap: u64,
    pub weights: TilerWeights,
    pub state: TilerState,
}
impl TilerContext {
    pub const SIZE: usize = 192;
    pub const ALIGN: usize = 64;
    pub fn pack(&self) -> Result<[u32; 48], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put("Tiler Context: Polygon List", 0, 64, self.polygon_list)?;
        bits.put("Tiler Context: Hierarchy Mask", 64, 13, self.hierarchy_mask)?;
        bits.put("Tiler Context: Sample Pattern", 77, 3, self.sample_pattern as u32)?;
        bits.put("Tiler Context: Update Cost Table", 80, 1, self.update_cost_table)?;
        bits.put_encoded("Tiler Context: FB Width", 96, 16, minus(self.fb_width, 1))?;
        bits.put_encoded("Tiler Context: FB Height", 112, 16, minus(self.fb_height, 1))?;
        bits.put("Tiler Context: Heap", 192, 64, self.heap)?;
        self.weights.write(&mut bits.at(256))?;
        self.state.write(&mut bits.at(1024))?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct FramebufferPointer {
    pub r#type: bool,
    pub zs_crc_extension_present: bool,
    pub render_target_count: u32,
    pub pointer: u64,
}
impl Default for FramebufferPointer {
    fn default() -> Self {
        Self { r#type: true, zs_crc_extension_present: false, render_target_count: 0, pointer: 0 }
    }
}
impl FramebufferPointer {
    pub const SIZE: usize = 8;
    pub fn pack(&self) -> Result<[u32; 2], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put("Framebuffer pointer: Type", 0, 1, self.r#type)?;
        bits.put(
            "Framebuffer pointer: ZS CRC Extension present",
            1,
            1,
            self.zs_crc_extension_present,
        )?;
        bits.put_encoded(
            "Framebuffer pointer: Render target count",
            2,
            4,
            minus(self.render_target_count, 1),
        )?;
        bits.put_encoded("Framebuffer pointer: Pointer", 6, 58, shr(self.pointer, 6))?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct JobHeader {
    pub exception_status: u32,
    pub first_incomplete_task: u32,
    pub fault_pointer: u64,
    pub is_64b: bool,
    pub r#type: JobType,
    pub barrier: bool,
    pub invalidate_cache: bool,
    pub suppress_prefetch: bool,
    pub enable_texture_mapper: bool,
    pub relax_dependency_1: bool,
    pub relax_dependency_2: bool,
    pub index: u32,
    pub dependency_1: u32,
    pub dependency_2: u32,
    pub next: u64,
}
impl Default for JobHeader {
    fn default() -> Self {
        Self {
            exception_status: 0,
            first_incomplete_task: 0,
            fault_pointer: 0,
            is_64b: true,
            r#type: JobType::NotStarted,
            barrier: false,
            invalidate_cache: false,
            suppress_prefetch: false,
            enable_texture_mapper: false,
            relax_dependency_1: false,
            relax_dependency_2: false,
            index: 0,
            dependency_1: 0,
            dependency_2: 0,
            next: 0,
        }
    }
}
impl JobHeader {
    pub const SIZE: usize = 32;
    pub const ALIGN: usize = 64;
    pub fn pack(&self) -> Result<[u32; 8], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put("Job Header: Exception Status", 0, 32, self.exception_status)?;
        bits.put("Job Header: First Incomplete Task", 32, 32, self.first_incomplete_task)?;
        bits.put("Job Header: Fault Pointer", 64, 64, self.fault_pointer)?;
        bits.put("Job Header: Is 64b", 128, 1, self.is_64b)?;
        bits.put("Job Header: Type", 129, 7, self.r#type as u32)?;
        bits.put("Job Header: Barrier", 136, 1, self.barrier)?;
        bits.put("Job Header: Invalidate Cache", 137, 1, self.invalidate_cache)?;
        bits.put("Job Header: Suppress Prefetch", 139, 1, self.suppress_prefetch)?;
        bits.put("Job Header: Enable Texture Mapper", 140, 1, self.enable_texture_mapper)?;
        bits.put("Job Header: Relax Dependency 1", 142, 1, self.relax_dependency_1)?;
        bits.put("Job Header: Relax Dependency 2", 143, 1, self.relax_dependency_2)?;
        bits.put("Job Header: Index", 144, 16, self.index)?;
        bits.put("Job Header: Dependency 1", 160, 16, self.dependency_1)?;
        bits.put("Job Header: Dependency 2", 176, 16, self.dependency_2)?;
        bits.put("Job Header: Next", 192, 64, self.next)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct FragmentJobPayload {
    pub bound_min_x: u32,
    pub bound_min_y: u32,
    pub bound_max_x: u32,
    pub bound_max_y: u32,
    pub has_tile_enable_map: bool,
    pub framebuffer: u64,
    pub tile_enable_map: u64,
    pub tile_enable_map_row_stride: u32,
}
impl FragmentJobPayload {
    pub const SIZE: usize = 32;
    pub fn pack(&self) -> Result<[u32; 8], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put("Fragment Job Payload: Bound Min X", 0, 12, self.bound_min_x)?;
        bits.put("Fragment Job Payload: Bound Min Y", 16, 12, self.bound_min_y)?;
        bits.put("Fragment Job Payload: Bound Max X", 32, 12, self.bound_max_x)?;
        bits.put("Fragment Job Payload: Bound Max Y", 48, 12, self.bound_max_y)?;
        bits.put("Fragment Job Payload: Has Tile Enable Map", 63, 1, self.has_tile_enable_map)?;
        bits.put("Fragment Job Payload: Framebuffer", 64, 64, self.framebuffer)?;
        bits.put("Fragment Job Payload: Tile Enable Map", 128, 64, self.tile_enable_map)?;
        bits.put(
            "Fragment Job Payload: Tile Enable Map Row Stride",
            192,
            8,
            self.tile_enable_map_row_stride,
        )?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WriteValueJobPayload {
    pub address: u64,
    pub r#type: WriteValueType,
    pub immediate_value: u64,
}
impl WriteValueJobPayload {
    pub const SIZE: usize = 24;
    pub fn new(r#type: WriteValueType) -> Self {
        Self { address: 0, r#type, immediate_value: 0 }
    }
    pub fn pack(&self) -> Result<[u32; 6], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put("Write Value Job Payload: Address", 0, 64, self.address)?;
        bits.put("Write Value Job Payload: Type", 64, 32, self.r#type as u32)?;
        bits.put("Write Value Job Payload: Immediate Value", 128, 64, self.immediate_value)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct CacheFlushJobPayload {
    pub clean_shader_core_ls: bool,
    pub invalidate_shader_core_ls: bool,
    pub invalidate_shader_core_other: bool,
    pub job_manager_clean: bool,
    pub job_manager_invalidate: bool,
    pub tiler_clean: bool,
    pub tiler_invalidate: bool,
    pub l2_clean: bool,
    pub l2_invalidate: bool,
}
impl CacheFlushJobPayload {
    pub const SIZE: usize = 8;
    pub fn pack(&self) -> Result<[u32; 2], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put("Cache Flush Job Payload: Clean Shader Core LS", 0, 1, self.clean_shader_core_ls)?;
        bits.put(
            "Cache Flush Job Payload: Invalidate Shader Core LS",
            1,
            1,
            self.invalidate_shader_core_ls,
        )?;
        bits.put(
            "Cache Flush Job Payload: Invalidate Shader Core Other",
            2,
            1,
            self.invalidate_shader_core_other,
        )?;
        bits.put("Cache Flush Job Payload: Job Manager Clean", 16, 1, self.job_manager_clean)?;
        bits.put(
            "Cache Flush Job Payload: Job Manager Invalidate",
            17,
            1,
            self.job_manager_invalidate,
        )?;
        bits.put("Cache Flush Job Payload: Tiler Clean", 24, 1, self.tiler_clean)?;
        bits.put("Cache Flush Job Payload: Tiler Invalidate", 25, 1, self.tiler_invalidate)?;
        bits.put("Cache Flush Job Payload: L2 Clean", 32, 1, self.l2_clean)?;
        bits.put("Cache Flush Job Payload: L2 Invalidate", 33, 1, self.l2_invalidate)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct ComputeJobParameters {
    pub job_task_split: u32,
}
impl ComputeJobParameters {
    pub const SIZE: usize = 24;
    pub fn pack(&self) -> Result<[u32; 6], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put("Compute Job Parameters: Job Task Split", 26, 4, self.job_task_split)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum PrimitiveSize {
    FixedSized(f32),
    SizeArray(u64),
}
impl Default for PrimitiveSize {
    fn default() -> Self {
        Self::FixedSized(0.0)
    }
}
impl PrimitiveSize {
    pub const SIZE: usize = 8;
    pub fn pack(&self) -> Result<[u32; 2], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        match *self {
            Self::FixedSized(fixed_sized) => {
                bits.put("Primitive Size: Fixed Sized", 0, 32, fixed_sized.to_bits())?;
            }
            Self::SizeArray(size_array) => {
                bits.put("Primitive Size: Size Array", 0, 64, size_array)?;
            }
        }
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct TilerPointer {
    pub address: u64,
}
impl TilerPointer {
    pub const SIZE: usize = 8;
    pub fn pack(&self) -> Result<[u32; 2], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        bits.put("Tiler Pointer: Address", 0, 64, self.address)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct Framebuffer {
    pub parameters: FramebufferParameters,
}
impl Framebuffer {
    pub const SIZE: usize = 128;
    pub const ALIGN: usize = 64;
    pub const PARAMETERS_OFFSET: usize = 0;
    pub const PADDING_OFFSET: usize = 64;
    pub fn pack(&self) -> Result<[u32; 32], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        self.parameters.write(bits)?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct FragmentJob {
    pub header: JobHeader,
    pub payload: FragmentJobPayload,
}
impl FragmentJob {
    pub const SIZE: usize = 64;
    pub const ALIGN: usize = 64;
    pub const HEADER_OFFSET: usize = 0;
    pub const PAYLOAD_OFFSET: usize = 32;
    pub fn pack(&self) -> Result<[u32; 16], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        self.header.write(bits)?;
        self.payload.write(&mut bits.at(256))?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub struct WriteValueJob {
    pub header: JobHeader,
    pub payload: WriteValueJobPayload,
}
impl WriteValueJob {
    pub const SIZE: usize = 56;
    pub const ALIGN: usize = 64;
    pub const HEADER_OFFSET: usize = 0;
    pub const PAYLOAD_OFFSET: usize = 32;
    pub fn pack(&self) -> Result<[u32; 14], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        self.header.write(bits)?;
        self.payload.write(&mut bits.at(256))?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct CacheFlushJob {
    pub header: JobHeader,
    pub payload: CacheFlushJobPayload,
}
impl CacheFlushJob {
    pub const SIZE: usize = 40;
    pub const ALIGN: usize = 64;
    pub const HEADER_OFFSET: usize = 0;
    pub const PAYLOAD_OFFSET: usize = 32;
    pub fn pack(&self) -> Result<[u32; 10], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        self.header.write(bits)?;
        self.payload.write(&mut bits.at(256))?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct ComputeJob {
    pub header: JobHeader,
    pub invocation: Invocation,
    pub parameters: ComputeJobParameters,
    pub draw: Draw,
}
impl ComputeJob {
    pub const SIZE: usize = 192;
    pub const ALIGN: usize = 64;
    pub const HEADER_OFFSET: usize = 0;
    pub const INVOCATION_OFFSET: usize = 32;
    pub const PARAMETERS_OFFSET: usize = 40;
    pub const DRAW_OFFSET: usize = 64;
    pub fn pack(&self) -> Result<[u32; 48], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        self.header.write(bits)?;
        self.invocation.write(&mut bits.at(256))?;
        self.parameters.write(&mut bits.at(320))?;
        self.draw.write(&mut bits.at(512))?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct TilerJob {
    pub header: JobHeader,
    pub invocation: Invocation,
    pub primitive: Primitive,
    pub primitive_size: PrimitiveSize,
    pub tiler: TilerPointer,
    pub draw: Draw,
}
impl TilerJob {
    pub const SIZE: usize = 256;
    pub const ALIGN: usize = 64;
    pub const HEADER_OFFSET: usize = 0;
    pub const INVOCATION_OFFSET: usize = 32;
    pub const PRIMITIVE_OFFSET: usize = 40;
    pub const PRIMITIVE_SIZE_OFFSET: usize = 64;
    pub const TILER_OFFSET: usize = 72;
    pub const PADDING_OFFSET: usize = 80;
    pub const DRAW_OFFSET: usize = 128;
    pub fn pack(&self) -> Result<[u32; 64], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        self.header.write(bits)?;
        self.invocation.write(&mut bits.at(256))?;
        self.primitive.write(&mut bits.at(320))?;
        self.primitive_size.write(&mut bits.at(512))?;
        self.tiler.write(&mut bits.at(576))?;
        self.draw.write(&mut bits.at(1024))?;
        Ok(())
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Default)]
pub struct IndexedVertexJob {
    pub header: JobHeader,
    pub invocation: Invocation,
    pub primitive: Primitive,
    pub primitive_size: PrimitiveSize,
    pub tiler: TilerPointer,
    pub fragment_draw: Draw,
    pub vertex_draw: Draw,
}
impl IndexedVertexJob {
    pub const SIZE: usize = 384;
    pub const ALIGN: usize = 64;
    pub const HEADER_OFFSET: usize = 0;
    pub const INVOCATION_OFFSET: usize = 32;
    pub const PRIMITIVE_OFFSET: usize = 40;
    pub const PRIMITIVE_SIZE_OFFSET: usize = 64;
    pub const TILER_OFFSET: usize = 72;
    pub const PADDING_OFFSET: usize = 80;
    pub const FRAGMENT_DRAW_OFFSET: usize = 128;
    pub const VERTEX_DRAW_OFFSET: usize = 256;
    pub fn pack(&self) -> Result<[u32; 96], PackError> {
        pack(|bits| self.write(bits))
    }
    fn write(&self, bits: &mut Bits) -> Result<(), PackError> {
        self.header.write(bits)?;
        self.invocation.write(&mut bits.at(256))?;
        self.primitive.write(&mut bits.at(320))?;
        self.primitive_size.write(&mut bits.at(512))?;
        self.tiler.write(&mut bits.at(576))?;
        self.fragment_draw.write(&mut bits.at(1024))?;
        self.vertex_draw.write(&mut bits.at(2048))?;
        Ok(())
    }
}
