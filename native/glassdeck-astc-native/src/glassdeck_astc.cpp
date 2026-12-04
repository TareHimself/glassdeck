#include "glassdeck_astc.h"

#include <astcenc.h>

#include <atomic>
#include <thread>
#include <vector>

GdAstcStatus gd_astc_encode(
    const uint8_t* rgba,
    uint32_t width,
    uint32_t height,
    uint32_t block_x,
    uint32_t block_y,
    float quality,
    uint32_t threads,
    uint8_t* out,
    size_t out_size)
{
    if (!rgba || !out || width == 0 || height == 0 || threads == 0)
        return GD_ASTC_INVALID_ARGUMENT;
    size_t blocks = size_t((width + block_x - 1) / block_x) * ((height + block_y - 1) / block_y);
    if (out_size != blocks * 16)
        return GD_ASTC_INVALID_ARGUMENT;

    astcenc_config config{};
    if (astcenc_config_init(ASTCENC_PRF_LDR, block_x, block_y, 1, quality, 0, &config) != ASTCENC_SUCCESS)
        return GD_ASTC_INVALID_ARGUMENT;
    astcenc_context* context = nullptr;
    if (astcenc_context_alloc(&config, threads, &context, nullptr) != ASTCENC_SUCCESS)
        return GD_ASTC_ENCODER_FAILED;

    void* slices[] = {const_cast<uint8_t*>(rgba)};
    astcenc_image image{width, height, 1, ASTCENC_TYPE_U8, slices};
    const astcenc_swizzle swizzle{ASTCENC_SWZ_R, ASTCENC_SWZ_G, ASTCENC_SWZ_B, ASTCENC_SWZ_A};

    std::atomic<bool> failed{false};
    auto work = [&](unsigned index) {
        if (astcenc_compress_image(context, &image, &swizzle, out, out_size, index) != ASTCENC_SUCCESS)
            failed = true;
    };
    std::vector<std::thread> workers;
    for (unsigned index = 1; index < threads; index++)
        workers.emplace_back(work, index);
    work(0);
    for (auto& worker : workers)
        worker.join();

    astcenc_context_free(context);
    return failed ? GD_ASTC_ENCODER_FAILED : GD_ASTC_OK;
}
