#define _GNU_SOURCE
#include <dlfcn.h>
#include <stdint.h>
#include <stdlib.h>

#include <rockchip/rk_mpi.h>

enum { DT_NONE = 0, DT_FRAME = 1, DT_DAMAGED = 2 };
enum { DT_PUT = 0, DT_FULL = 1 };

typedef struct {
    MppCtx ctx;
    MppApi *mpi;
} DtDecoder;

typedef struct {
    MppFrame frame;
    int32_t fd;
    uint32_t width;
    uint32_t height;
    uint32_t hor_stride;
    uint32_t ver_stride;
    uint32_t format;
    /* These are -1 if the keyboard's MPP doesn't have them. */
    int64_t hor_stride_pixel;
    int64_t fbc_hdr_stride;
    int64_t offset_x;
    int64_t offset_y;
} DtFrame;

/* Links only to what the receiver already uses, so it always starts. */
static int64_t optional(const char *name, MppFrame frame) {
    RK_U32 (*get)(const MppFrame) = NULL;
    *(void **)&get = dlsym(RTLD_DEFAULT, name);
    return get ? (int64_t)get(frame) : -1;
}

int dt_open(int hevc, int compressed, DtDecoder **out, const char **step) {
    DtDecoder *dec = calloc(1, sizeof(*dec));
    if (!dec) return MPP_ERR_MALLOC;
    *step = "mpp_create";
    MPP_RET ret = mpp_create(&dec->ctx, &dec->mpi);
    if (ret != MPP_OK) goto fail;
    RK_U32 on = 1;
    *step = "MPP_DEC_SET_IMMEDIATE_OUT";
    ret = dec->mpi->control(dec->ctx, MPP_DEC_SET_IMMEDIATE_OUT, &on);
    if (ret != MPP_OK) goto fail;
    *step = "mpp_init";
    ret = mpp_init(dec->ctx, MPP_CTX_DEC, hevc ? MPP_VIDEO_CodingHEVC : MPP_VIDEO_CodingAVC);
    if (ret != MPP_OK) goto fail;
    if (compressed) {
        MppFrameFormat format = MPP_FMT_YUV420SP | MPP_FRAME_FBC_AFBC_V2;
        *step = "MPP_DEC_SET_OUTPUT_FORMAT";
        ret = dec->mpi->control(dec->ctx, MPP_DEC_SET_OUTPUT_FORMAT, &format);
        if (ret != MPP_OK) goto fail;
    }
    RK_S64 timeout_ms = 20;
    *step = "MPP_SET_OUTPUT_TIMEOUT";
    ret = dec->mpi->control(dec->ctx, MPP_SET_OUTPUT_TIMEOUT, &timeout_ms);
    if (ret != MPP_OK) goto fail;
    *out = dec;
    return MPP_OK;
fail:
    if (dec->ctx) mpp_destroy(dec->ctx);
    free(dec);
    return ret;
}

/* MPP copies the packet's data. */
int dt_put(DtDecoder *dec, const uint8_t *data, size_t len, int64_t pts) {
    MppPacket packet = NULL;
    MPP_RET ret = mpp_packet_init(&packet, (void *)data, len);
    if (ret != MPP_OK) return ret;
    mpp_packet_set_pts(packet, pts);
    ret = dec->mpi->decode_put_packet(dec->ctx, packet);
    mpp_packet_deinit(&packet);
    if (ret == MPP_ERR_BUFFER_FULL) return DT_FULL;
    return ret == MPP_OK ? DT_PUT : ret;
}

int dt_get(DtDecoder *dec, DtFrame *out) {
    for (;;) {
        MppFrame frame = NULL;
        MPP_RET ret = dec->mpi->decode_get_frame(dec->ctx, &frame);
        if (ret == MPP_ERR_TIMEOUT || (ret == MPP_OK && !frame)) return DT_NONE;
        if (ret != MPP_OK) return ret;
        if (mpp_frame_get_info_change(frame)) {
            mpp_frame_deinit(&frame);
            ret = dec->mpi->control(dec->ctx, MPP_DEC_SET_INFO_CHANGE_READY, NULL);
            if (ret != MPP_OK) return ret;
            continue;
        }
        MppBuffer buffer = mpp_frame_get_buffer(frame);
        int damaged = mpp_frame_get_errinfo(frame) || mpp_frame_get_discard(frame);
        if (!buffer || damaged) {
            mpp_frame_deinit(&frame);
            return damaged ? DT_DAMAGED : DT_NONE;
        }
        out->frame = frame;
        out->fd = mpp_buffer_get_fd(buffer);
        out->width = mpp_frame_get_width(frame);
        out->height = mpp_frame_get_height(frame);
        out->hor_stride = mpp_frame_get_hor_stride(frame);
        out->ver_stride = mpp_frame_get_ver_stride(frame);
        out->format = mpp_frame_get_fmt(frame);
        out->hor_stride_pixel = optional("mpp_frame_get_hor_stride_pixel", frame);
        out->fbc_hdr_stride = optional("mpp_frame_get_fbc_hdr_stride", frame);
        out->offset_x = optional("mpp_frame_get_offset_x", frame);
        out->offset_y = optional("mpp_frame_get_offset_y", frame);
        return DT_FRAME;
    }
}

void dt_release(MppFrame frame) {
    mpp_frame_deinit(&frame);
}

void dt_close(DtDecoder *dec) {
    dec->mpi->reset(dec->ctx);
    mpp_destroy(dec->ctx);
    free(dec);
}
