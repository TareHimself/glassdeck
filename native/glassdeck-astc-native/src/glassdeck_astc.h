#pragma once
#include <stddef.h>
#include <stdint.h>

#if defined(_MSC_VER)
#ifdef GD_ASTC_PRODUCER
#define GD_ASTC_API extern "C" __declspec(dllexport)
#else
#define GD_ASTC_API extern "C" __declspec(dllimport)
#endif
#else
#define GD_ASTC_API extern "C" __attribute__((visibility("default")))
#endif

// Mirrored by `Status` in crates/glassdeck-astc/src/encoder.rs.
enum GdAstcStatus : int32_t
{
    GD_ASTC_OK = 0,
    GD_ASTC_INVALID_ARGUMENT,
    GD_ASTC_ENCODER_FAILED,
};

// Encodes `width` x `height` RGBA8 pixels, row by row with no padding, as LDR ASTC blocks of
// `block_x` x `block_y`, row by row, into `out`, which must hold exactly 16 bytes a block.
// `quality` is astcenc's 0-100 search effort; `threads` is at least 1.
GD_ASTC_API GdAstcStatus gd_astc_encode(
    const uint8_t* rgba,
    uint32_t width,
    uint32_t height,
    uint32_t block_x,
    uint32_t block_y,
    float quality,
    uint32_t threads,
    uint8_t* out,
    size_t out_size);
