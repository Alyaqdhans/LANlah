/* Brings pictures from a graphics card into memory, see card.h. */

#include "card.h"

#include <libavutil/error.h>
#include <libavutil/mem.h>

#ifdef _WIN32

#define COBJMACROS
#include <d3d11.h>

#include <libavutil/hwcontext.h>
#include <libavutil/hwcontext_d3d11va.h>
#include <libavutil/imgutils.h>

/* Pictures that can be on their way at the same time. */
#define RING 4
/* Every step makes a picture smaller by this at most. Cards only look at a few pixels around a
 * place, so otherwise, small things would flicker. */
#define STEP 2
#define STEPS 4

/* A size in which the card paints, and everything it needs for that. */
typedef struct Step {
    int from_width, from_height, width, height;
    ID3D11VideoProcessorEnumerator *list;
    ID3D11VideoProcessor *processor;
    /* What it paints on, unless that belongs to a slot. */
    ID3D11Texture2D *paper;
    ID3D11VideoProcessorOutputView *target;
} Step;

typedef struct Slot {
    ID3D11Texture2D *memory;
    int width, height;
    AVFrame *about;
} Slot;

struct Card {
    AVBufferRef *device;
    AVD3D11VADeviceContext *own;
    DXGI_FORMAT format;
    Step steps[STEPS];
    Slot ring[RING];
    int first, count;
};

static int failed(HRESULT result)
{
    return SUCCEEDED(result) ? 0 : AVERROR_EXTERNAL;
}

static void clear_step(Step *step)
{
    if (step->target)
        ID3D11VideoProcessorOutputView_Release(step->target);
    if (step->paper)
        ID3D11Texture2D_Release(step->paper);
    if (step->processor)
        ID3D11VideoProcessor_Release(step->processor);
    if (step->list)
        ID3D11VideoProcessorEnumerator_Release(step->list);
    memset(step, 0, sizeof *step);
}

Card *card_open(AVBufferRef *device)
{
    AVHWDeviceContext *context = device ? (AVHWDeviceContext *)device->data : NULL;
    if (!context || context->type != AV_HWDEVICE_TYPE_D3D11VA)
        return NULL;
    Card *card = av_mallocz(sizeof *card);
    if (!card)
        return NULL;
    card->device = av_buffer_ref(device);
    card->own = context->hwctx;
    for (int i = 0; i < RING; i++)
        card->ring[i].about = av_frame_alloc();
    for (int i = 0; i < RING; i++)
        if (!card->ring[i].about || !card->device)
            card_close(&card);
    return card;
}

void card_close(Card **pointer)
{
    Card *card = *pointer;
    if (!card)
        return;
    for (int i = 0; i < STEPS; i++)
        clear_step(&card->steps[i]);
    for (int i = 0; i < RING; i++) {
        if (card->ring[i].memory)
            ID3D11Texture2D_Release(card->ring[i].memory);
        av_frame_free(&card->ring[i].about);
    }
    av_buffer_unref(&card->device);
    av_freep(pointer);
}

int card_waiting(const Card *card)
{
    return card->count;
}

void card_forget(Card *card)
{
    card->count = 0;
}

static int make_texture(Card *card, int width, int height, D3D11_USAGE usage, UINT bind, UINT access,
                        ID3D11Texture2D **texture)
{
    D3D11_TEXTURE2D_DESC wanted = {
        .Width = width,
        .Height = height,
        .MipLevels = 1,
        .ArraySize = 1,
        .Format = card->format,
        .SampleDesc = {.Count = 1},
        .Usage = usage,
        .BindFlags = bind,
        .CPUAccessFlags = access,
    };
    return failed(ID3D11Device_CreateTexture2D(card->own->device, &wanted, NULL, texture));
}

/* Gets ready to make pictures of one size into pictures of another. */
static int prepare_step(Card *card, Step *step, int from_width, int from_height, int width,
                        int height)
{
    if (step->target && step->from_width == from_width && step->from_height == from_height &&
        step->width == width && step->height == height)
        return 0;
    clear_step(step);
    ID3D11VideoDevice *device = card->own->video_device;
    D3D11_VIDEO_PROCESSOR_CONTENT_DESC about = {
        .InputFrameFormat = D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE,
        .InputWidth = from_width,
        .InputHeight = from_height,
        .OutputWidth = width,
        .OutputHeight = height,
        .Usage = D3D11_VIDEO_USAGE_PLAYBACK_NORMAL,
    };
    int error = failed(ID3D11VideoDevice_CreateVideoProcessorEnumerator(device, &about, &step->list));
    if (error < 0)
        return error;
    UINT abilities = 0;
    const UINT both = D3D11_VIDEO_PROCESSOR_FORMAT_SUPPORT_INPUT |
                      D3D11_VIDEO_PROCESSOR_FORMAT_SUPPORT_OUTPUT;
    error = failed(ID3D11VideoProcessorEnumerator_CheckVideoProcessorFormat(step->list, card->format,
                                                                            &abilities));
    if (error < 0 || (abilities & both) != both)
        return AVERROR(ENOSYS);
    error = failed(ID3D11VideoDevice_CreateVideoProcessor(device, step->list, 0, &step->processor));
    if (error < 0)
        return error;
    error = make_texture(card, width, height, D3D11_USAGE_DEFAULT, D3D11_BIND_RENDER_TARGET, 0,
                         &step->paper);
    if (error < 0)
        return error;
    D3D11_VIDEO_PROCESSOR_OUTPUT_VIEW_DESC view = {.ViewDimension = D3D11_VPOV_DIMENSION_TEXTURE2D};
    error = failed(ID3D11VideoDevice_CreateVideoProcessorOutputView(
        device, (ID3D11Resource *)step->paper, step->list, &view, &step->target));
    if (error < 0)
        return error;
    /* The card only changes the size. It should neither improve anything nor touch the colours. */
    ID3D11VideoContext *painter = card->own->video_context;
    D3D11_VIDEO_PROCESSOR_COLOR_SPACE colours = {.YCbCr_Matrix = 1, .Nominal_Range = 1};
    ID3D11VideoContext_VideoProcessorSetStreamColorSpace(painter, step->processor, 0, &colours);
    ID3D11VideoContext_VideoProcessorSetOutputColorSpace(painter, step->processor, &colours);
    ID3D11VideoContext_VideoProcessorSetStreamFrameFormat(painter, step->processor, 0,
                                                          D3D11_VIDEO_FRAME_FORMAT_PROGRESSIVE);
    ID3D11VideoContext_VideoProcessorSetStreamAutoProcessingMode(painter, step->processor, 0, FALSE);
    step->from_width = from_width;
    step->from_height = from_height;
    step->width = width;
    step->height = height;
    return 0;
}

/* Makes a part of a picture as large as the paper of this step. */
static int paint_step(Card *card, Step *step, ID3D11Texture2D *from, int place, RECT seen)
{
    D3D11_VIDEO_PROCESSOR_INPUT_VIEW_DESC view = {
        .ViewDimension = D3D11_VPIV_DIMENSION_TEXTURE2D,
        .Texture2D = {.ArraySlice = place},
    };
    D3D11_VIDEO_PROCESSOR_STREAM stream = {.Enable = TRUE};
    int error = failed(ID3D11VideoDevice_CreateVideoProcessorInputView(
        card->own->video_device, (ID3D11Resource *)from, step->list, &view, &stream.pInputSurface));
    if (error < 0)
        return error;
    ID3D11VideoContext *painter = card->own->video_context;
    RECT all = {0, 0, step->width, step->height};
    ID3D11VideoContext_VideoProcessorSetStreamSourceRect(painter, step->processor, 0, TRUE, &seen);
    ID3D11VideoContext_VideoProcessorSetStreamDestRect(painter, step->processor, 0, TRUE, &all);
    ID3D11VideoContext_VideoProcessorSetOutputTargetRect(painter, step->processor, TRUE, &all);
    error = failed(ID3D11VideoContext_VideoProcessorBlt(painter, step->processor, step->target, 0, 1,
                                                        &stream));
    ID3D11VideoProcessorInputView_Release(stream.pInputSurface);
    return error;
}

static int prepare_slot(Card *card, Slot *slot, int width, int height)
{
    if (slot->memory && slot->width == width && slot->height == height)
        return 0;
    if (slot->memory)
        ID3D11Texture2D_Release(slot->memory);
    slot->memory = NULL;
    slot->width = width;
    slot->height = height;
    return make_texture(card, width, height, D3D11_USAGE_STAGING, 0, D3D11_CPU_ACCESS_READ,
                        &slot->memory);
}

static int take(Card *card, const AVFrame *frame, int width, int height)
{
    ID3D11Texture2D *from = (ID3D11Texture2D *)frame->data[0];
    int place = (int)(intptr_t)frame->data[1];
    D3D11_TEXTURE2D_DESC about;
    ID3D11Texture2D_GetDesc(from, &about);
    if (about.Format != DXGI_FORMAT_NV12 && about.Format != DXGI_FORMAT_P010)
        return AVERROR(ENOSYS);
    if (about.Format != card->format) {
        for (int i = 0; i < STEPS; i++)
            clear_step(&card->steps[i]);
        for (int i = 0; i < RING; i++)
            card->ring[i].width = 0;
        card->format = about.Format;
    }
    /* What is right and below of a picture was cut off already, and the rest was not. */
    RECT seen = {(LONG)frame->crop_left & ~1, (LONG)frame->crop_top & ~1, frame->width & ~1,
                 frame->height & ~1};
    int wide = seen.right - seen.left, high = seen.bottom - seen.top;
    if (wide < 2 || high < 2)
        return AVERROR(ENOSYS);
    /* Old television shows every second row at another time, and nobody may mix them. */
    if (frame->flags & AV_FRAME_FLAG_INTERLACED)
        width = height = INT_MAX;
    width = FFMIN(FFALIGN(width, 2), wide);
    height = FFMIN(FFALIGN(height, 2), high);

    Slot *slot = &card->ring[(card->first + card->count) % RING];
    int error = prepare_slot(card, slot, width, height);
    if (error < 0)
        return error;
    ID3D11DeviceContext *context = card->own->device_context;
    ID3D11Resource *memory = (ID3D11Resource *)slot->memory;
    if (width == wide && height == high) {
        D3D11_BOX box = {seen.left, seen.top, 0, seen.right, seen.bottom, 1};
        ID3D11DeviceContext_CopySubresourceRegion(context, memory, 0, 0, 0, 0,
                                                  (ID3D11Resource *)from, place, &box);
    } else {
        for (int i = 0; wide != width || high != height; i++) {
            if (i == STEPS)
                return AVERROR(ENOSYS);
            /* The last step goes all the way, however far that is. */
            int next_wide = i + 1 == STEPS ? width : FFMAX(width, FFALIGN(wide / STEP, 2));
            int next_high = i + 1 == STEPS ? height : FFMAX(height, FFALIGN(high / STEP, 2));
            Step *step = &card->steps[i];
            error = prepare_step(card, step, wide, high, next_wide, next_high);
            if (error >= 0)
                error = paint_step(card, step, from, place, seen);
            if (error < 0)
                return error;
            from = step->paper;
            place = 0;
            wide = next_wide;
            high = next_high;
            seen = (RECT){0, 0, wide, high};
        }
        ID3D11DeviceContext_CopyResource(context, memory, (ID3D11Resource *)from);
    }
    /* Otherwise it would only begin when somebody waits for it. */
    ID3D11DeviceContext_Flush(context);
    av_frame_unref(slot->about);
    error = av_frame_copy_props(slot->about, frame);
    if (error < 0)
        return error;
    slot->about->width = (frame->width & ~1) - ((int)frame->crop_left & ~1);
    slot->about->height = (frame->height & ~1) - ((int)frame->crop_top & ~1);
    slot->about->crop_left = slot->about->crop_top = 0;
    slot->about->crop_right = slot->about->crop_bottom = 0;
    card->count++;
    return 0;
}

int card_take(Card *card, const AVFrame *frame, int width, int height)
{
    if (card->count == RING)
        return AVERROR(EAGAIN);
    if (frame->format != AV_PIX_FMT_D3D11)
        return AVERROR(ENOSYS);
    card->own->lock(card->own->lock_ctx);
    int error = take(card, frame, width, height);
    card->own->unlock(card->own->lock_ctx);
    return error;
}

int card_give(Card *card, AVFrame *into, AVFrame *about)
{
    if (!card->count)
        return AVERROR(EAGAIN);
    Slot *slot = &card->ring[card->first];
    card->first = (card->first + 1) % RING;
    card->count--;
    av_frame_unref(about);
    av_frame_move_ref(about, slot->about);
    av_frame_unref(into);
    into->format = card->format == DXGI_FORMAT_P010 ? AV_PIX_FMT_P010LE : AV_PIX_FMT_NV12;
    into->width = slot->width;
    into->height = slot->height;
    int error = av_frame_get_buffer(into, 0);
    if (error < 0)
        return error;
    ID3D11DeviceContext *context = card->own->device_context;
    ID3D11Resource *memory = (ID3D11Resource *)slot->memory;
    card->own->lock(card->own->lock_ctx);
    D3D11_MAPPED_SUBRESOURCE view;
    error = failed(ID3D11DeviceContext_Map(context, memory, 0, D3D11_MAP_READ, 0, &view));
    if (error >= 0) {
        const uint8_t *from[4] = {view.pData, (uint8_t *)view.pData + view.RowPitch * slot->height};
        int strides[4] = {view.RowPitch, view.RowPitch};
        av_image_copy2(into->data, into->linesize, from, strides, into->format, into->width,
                       into->height);
        ID3D11DeviceContext_Unmap(context, memory, 0);
    }
    card->own->unlock(card->own->lock_ctx);
    return error < 0 ? error : av_frame_copy_props(into, about);
}

#else

Card *card_open(AVBufferRef *device)
{
    (void)device;
    return NULL;
}

void card_close(Card **card)
{
    *card = NULL;
}

int card_take(Card *card, const AVFrame *frame, int width, int height)
{
    (void)card, (void)frame, (void)width, (void)height;
    return AVERROR(ENOSYS);
}

int card_waiting(const Card *card)
{
    (void)card;
    return 0;
}

int card_give(Card *card, AVFrame *into, AVFrame *about)
{
    (void)card, (void)into, (void)about;
    return AVERROR(ENOSYS);
}

void card_forget(Card *card)
{
    (void)card;
}

#endif
