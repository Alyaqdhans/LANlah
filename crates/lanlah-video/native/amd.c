/* Encoders of AMD.
 *
 * Nobody who has written this has a card of AMD. So every setting comes from its documentation, all
 * that can be left out may fail, and Rust only uses this after the card has shown that it works. */
#include "chip.h"

#include <stdlib.h>
#include <string.h>

#define WIN32_LEAN_AND_MEAN
#include <windows.h>

#include "components/VideoEncoderAV1.h"
#include "components/VideoEncoderHEVC.h"
#include "components/VideoEncoderVCE.h"
#include "core/Factory.h"

/* So many milliseconds later, something must be wrong with a picture that is not done yet. */
#define PATIENCE 500
/* How full its buffer is at the beginning: entirely. */
#define FULL 64

struct setting {
    const wchar_t *name;
    /* Whether it is on or off, instead of a number. */
    int is_switch;
    amf_int64 value;
};

/* The same things have other names and other numbers in every format. */
struct dialect {
    const wchar_t *encoder;
    /* What it is for, which changes everything else. Older drivers only know the second one. */
    const wchar_t *usage;
    amf_int64 usages[2];
    /* How much it does for every picture: the most, less, or next to nothing. */
    const wchar_t *preset;
    amf_int64 presets[3];
    /* Whatever is always the same. */
    struct setting settings[18];
    const wchar_t *method;
    amf_int64 steady;
    const wchar_t *bits, *peak, *buffer, *rate, *size;
    /* The finest step for pictures that build on nothing, and for all others. */
    const wchar_t *finest[2];
    const wchar_t *kept, *most_layers, *layers, *wait, *can_wait;
    /* What a picture should be, and what has to come with one that builds on nothing. */
    const wchar_t *kind;
    amf_int64 start;
    const wchar_t *headers[2];
    const wchar_t *to, *from, *report;
    /* What has come out. 0 is one that builds on nothing. */
    const wchar_t *came_as, *kept_at, *step;
};

static const struct dialect H264 = {
    .encoder = AMFVideoEncoderVCE_AVC,
    .usage = AMF_VIDEO_ENCODER_USAGE,
    .usages = {AMF_VIDEO_ENCODER_USAGE_LOW_LATENCY_HIGH_QUALITY, AMF_VIDEO_ENCODER_USAGE_LOW_LATENCY},
    .preset = AMF_VIDEO_ENCODER_QUALITY_PRESET,
    .presets = {AMF_VIDEO_ENCODER_QUALITY_PRESET_QUALITY, AMF_VIDEO_ENCODER_QUALITY_PRESET_BALANCED,
                AMF_VIDEO_ENCODER_QUALITY_PRESET_SPEED},
    .settings = {
        {AMF_VIDEO_ENCODER_PROFILE, 0, AMF_VIDEO_ENCODER_PROFILE_HIGH},
        {AMF_VIDEO_ENCODER_INITIAL_VBV_BUFFER_FULLNESS, 0, FULL},
        {AMF_VIDEO_ENCODER_ENFORCE_HRD, 1, 1},
        {AMF_VIDEO_ENCODER_FILLER_DATA_ENABLE, 1, 0},
        {AMF_VIDEO_ENCODER_RATE_CONTROL_SKIP_FRAME_ENABLE, 1, 0},
        {AMF_VIDEO_ENCODER_PREENCODE_ENABLE, 0, AMF_VIDEO_ENCODER_PREENCODE_ENABLED},
        /* More bits for calm areas make games look worse. */
        {AMF_VIDEO_ENCODER_ENABLE_VBAQ, 1, 0},
        {AMF_VIDEO_ENCODER_HIGH_MOTION_QUALITY_BOOST_ENABLE, 1, 1},
        {AMF_VIDEO_ENCODER_LOWLATENCY_MODE, 1, 1},
        {AMF_VIDEO_ENCODER_B_PIC_PATTERN, 0, 0},
        {AMF_VIDEO_ENCODER_IDR_PERIOD, 0, 0},
        {AMF_VIDEO_ENCODER_SLICES_PER_FRAME, 0, 1},
        {AMF_VIDEO_ENCODER_LTR_MODE, 0, AMF_VIDEO_ENCODER_LTR_MODE_RESET_UNUSED},
    },
    .method = AMF_VIDEO_ENCODER_RATE_CONTROL_METHOD,
    .steady = AMF_VIDEO_ENCODER_RATE_CONTROL_METHOD_CBR,
    .bits = AMF_VIDEO_ENCODER_TARGET_BITRATE,
    .peak = AMF_VIDEO_ENCODER_PEAK_BITRATE,
    .buffer = AMF_VIDEO_ENCODER_VBV_BUFFER_SIZE,
    .rate = AMF_VIDEO_ENCODER_FRAMERATE,
    .size = AMF_VIDEO_ENCODER_FRAMESIZE,
    .finest = {AMF_VIDEO_ENCODER_MIN_QP, NULL},
    .kept = AMF_VIDEO_ENCODER_MAX_LTR_FRAMES,
    .most_layers = AMF_VIDEO_ENCODER_MAX_NUM_TEMPORAL_LAYERS,
    .layers = AMF_VIDEO_ENCODER_NUM_TEMPORAL_ENHANCMENT_LAYERS,
    .wait = AMF_VIDEO_ENCODER_QUERY_TIMEOUT,
    .can_wait = AMF_VIDEO_ENCODER_CAP_QUERY_TIMEOUT_SUPPORT,
    .kind = AMF_VIDEO_ENCODER_FORCE_PICTURE_TYPE,
    .start = AMF_VIDEO_ENCODER_PICTURE_TYPE_IDR,
    .headers = {AMF_VIDEO_ENCODER_INSERT_SPS, AMF_VIDEO_ENCODER_INSERT_PPS},
    .to = AMF_VIDEO_ENCODER_MARK_CURRENT_WITH_LTR_INDEX,
    .from = AMF_VIDEO_ENCODER_FORCE_LTR_REFERENCE_BITFIELD,
    .report = AMF_VIDEO_ENCODER_STATISTICS_FEEDBACK,
    .came_as = AMF_VIDEO_ENCODER_OUTPUT_DATA_TYPE,
    .kept_at = AMF_VIDEO_ENCODER_OUTPUT_MARKED_LTR_INDEX,
    .step = AMF_VIDEO_ENCODER_STATISTIC_AVERAGE_QP,
};

static const struct dialect HEVC = {
    .encoder = AMFVideoEncoder_HEVC,
    .usage = AMF_VIDEO_ENCODER_HEVC_USAGE,
    .usages = {AMF_VIDEO_ENCODER_HEVC_USAGE_LOW_LATENCY_HIGH_QUALITY,
               AMF_VIDEO_ENCODER_HEVC_USAGE_LOW_LATENCY},
    .preset = AMF_VIDEO_ENCODER_HEVC_QUALITY_PRESET,
    .presets = {AMF_VIDEO_ENCODER_HEVC_QUALITY_PRESET_QUALITY,
                AMF_VIDEO_ENCODER_HEVC_QUALITY_PRESET_BALANCED,
                AMF_VIDEO_ENCODER_HEVC_QUALITY_PRESET_SPEED},
    .settings = {
        {AMF_VIDEO_ENCODER_HEVC_PROFILE, 0, AMF_VIDEO_ENCODER_HEVC_PROFILE_MAIN},
        {AMF_VIDEO_ENCODER_HEVC_TIER, 0, AMF_VIDEO_ENCODER_HEVC_TIER_MAIN},
        {AMF_VIDEO_ENCODER_HEVC_INITIAL_VBV_BUFFER_FULLNESS, 0, FULL},
        {AMF_VIDEO_ENCODER_HEVC_ENFORCE_HRD, 1, 1},
        {AMF_VIDEO_ENCODER_HEVC_FILLER_DATA_ENABLE, 1, 0},
        {AMF_VIDEO_ENCODER_HEVC_RATE_CONTROL_SKIP_FRAME_ENABLE, 1, 0},
        {AMF_VIDEO_ENCODER_HEVC_PREENCODE_ENABLE, 1, 1},
        {AMF_VIDEO_ENCODER_HEVC_ENABLE_VBAQ, 1, 0},
        {AMF_VIDEO_ENCODER_HEVC_HIGH_MOTION_QUALITY_BOOST_ENABLE, 1, 1},
        {AMF_VIDEO_ENCODER_HEVC_LOWLATENCY_MODE, 1, 1},
        {AMF_VIDEO_ENCODER_HEVC_GOP_SIZE, 0, 0},
        {AMF_VIDEO_ENCODER_HEVC_HEADER_INSERTION_MODE, 0,
         AMF_VIDEO_ENCODER_HEVC_HEADER_INSERTION_MODE_IDR_ALIGNED},
        {AMF_VIDEO_ENCODER_HEVC_SLICES_PER_FRAME, 0, 1},
        {AMF_VIDEO_ENCODER_HEVC_LTR_MODE, 0, AMF_VIDEO_ENCODER_HEVC_LTR_MODE_RESET_UNUSED},
    },
    .method = AMF_VIDEO_ENCODER_HEVC_RATE_CONTROL_METHOD,
    .steady = AMF_VIDEO_ENCODER_HEVC_RATE_CONTROL_METHOD_CBR,
    .bits = AMF_VIDEO_ENCODER_HEVC_TARGET_BITRATE,
    .peak = AMF_VIDEO_ENCODER_HEVC_PEAK_BITRATE,
    .buffer = AMF_VIDEO_ENCODER_HEVC_VBV_BUFFER_SIZE,
    .rate = AMF_VIDEO_ENCODER_HEVC_FRAMERATE,
    .size = AMF_VIDEO_ENCODER_HEVC_FRAMESIZE,
    .finest = {AMF_VIDEO_ENCODER_HEVC_MIN_QP_I, AMF_VIDEO_ENCODER_HEVC_MIN_QP_P},
    .kept = AMF_VIDEO_ENCODER_HEVC_MAX_LTR_FRAMES,
    .most_layers = AMF_VIDEO_ENCODER_HEVC_MAX_NUM_TEMPORAL_LAYERS,
    .layers = AMF_VIDEO_ENCODER_HEVC_NUM_TEMPORAL_LAYERS,
    .wait = AMF_VIDEO_ENCODER_HEVC_QUERY_TIMEOUT,
    .can_wait = AMF_VIDEO_ENCODER_HEVC_CAP_QUERY_TIMEOUT_SUPPORT,
    .kind = AMF_VIDEO_ENCODER_HEVC_FORCE_PICTURE_TYPE,
    .start = AMF_VIDEO_ENCODER_HEVC_PICTURE_TYPE_IDR,
    .headers = {AMF_VIDEO_ENCODER_HEVC_INSERT_HEADER, NULL},
    .to = AMF_VIDEO_ENCODER_HEVC_MARK_CURRENT_WITH_LTR_INDEX,
    .from = AMF_VIDEO_ENCODER_HEVC_FORCE_LTR_REFERENCE_BITFIELD,
    .report = AMF_VIDEO_ENCODER_HEVC_STATISTICS_FEEDBACK,
    .came_as = AMF_VIDEO_ENCODER_HEVC_OUTPUT_DATA_TYPE,
    .kept_at = AMF_VIDEO_ENCODER_HEVC_OUTPUT_MARKED_LTR_INDEX,
    .step = AMF_VIDEO_ENCODER_HEVC_STATISTIC_AVERAGE_QP,
};

static const struct dialect AV1 = {
    .encoder = AMFVideoEncoder_AV1,
    .usage = AMF_VIDEO_ENCODER_AV1_USAGE,
    .usages = {AMF_VIDEO_ENCODER_AV1_USAGE_LOW_LATENCY_HIGH_QUALITY,
               AMF_VIDEO_ENCODER_AV1_USAGE_LOW_LATENCY},
    .preset = AMF_VIDEO_ENCODER_AV1_QUALITY_PRESET,
    .presets = {AMF_VIDEO_ENCODER_AV1_QUALITY_PRESET_QUALITY,
                AMF_VIDEO_ENCODER_AV1_QUALITY_PRESET_BALANCED,
                AMF_VIDEO_ENCODER_AV1_QUALITY_PRESET_SPEED},
    .settings = {
        {AMF_VIDEO_ENCODER_AV1_INITIAL_VBV_BUFFER_FULLNESS, 0, FULL},
        {AMF_VIDEO_ENCODER_AV1_ENFORCE_HRD, 1, 1},
        {AMF_VIDEO_ENCODER_AV1_FILLER_DATA, 1, 0},
        {AMF_VIDEO_ENCODER_AV1_RATE_CONTROL_SKIP_FRAME, 1, 0},
        {AMF_VIDEO_ENCODER_AV1_RATE_CONTROL_PREENCODE, 1, 1},
        {AMF_VIDEO_ENCODER_AV1_AQ_MODE, 0, AMF_VIDEO_ENCODER_AV1_AQ_MODE_NONE},
        {AMF_VIDEO_ENCODER_AV1_HIGH_MOTION_QUALITY_BOOST, 1, 1},
        {AMF_VIDEO_ENCODER_AV1_ENCODING_LATENCY_MODE, 0,
         AMF_VIDEO_ENCODER_AV1_ENCODING_LATENCY_MODE_LOWEST_LATENCY},
        {AMF_VIDEO_ENCODER_AV1_GOP_SIZE, 0, 0},
        {AMF_VIDEO_ENCODER_AV1_HEADER_INSERTION_MODE, 0,
         AMF_VIDEO_ENCODER_AV1_HEADER_INSERTION_MODE_KEY_FRAME_ALIGNED},
        /* Everybody cuts off what is too much. */
        {AMF_VIDEO_ENCODER_AV1_ALIGNMENT_MODE, 0,
         AMF_VIDEO_ENCODER_AV1_ALIGNMENT_MODE_NO_RESTRICTIONS},
        {AMF_VIDEO_ENCODER_AV1_TILES_PER_FRAME, 0, 1},
        {AMF_VIDEO_ENCODER_AV1_B_PIC_PATTERN, 0, 0},
        {AMF_VIDEO_ENCODER_AV1_LTR_MODE, 0, AMF_VIDEO_ENCODER_AV1_LTR_MODE_RESET_UNUSED},
    },
    .method = AMF_VIDEO_ENCODER_AV1_RATE_CONTROL_METHOD,
    .steady = AMF_VIDEO_ENCODER_AV1_RATE_CONTROL_METHOD_CBR,
    .bits = AMF_VIDEO_ENCODER_AV1_TARGET_BITRATE,
    .peak = AMF_VIDEO_ENCODER_AV1_PEAK_BITRATE,
    .buffer = AMF_VIDEO_ENCODER_AV1_VBV_BUFFER_SIZE,
    .rate = AMF_VIDEO_ENCODER_AV1_FRAMERATE,
    .size = AMF_VIDEO_ENCODER_AV1_FRAMESIZE,
    .kept = AMF_VIDEO_ENCODER_AV1_MAX_LTR_FRAMES,
    .most_layers = AMF_VIDEO_ENCODER_AV1_MAX_NUM_TEMPORAL_LAYERS,
    .layers = AMF_VIDEO_ENCODER_AV1_NUM_TEMPORAL_LAYERS,
    .wait = AMF_VIDEO_ENCODER_AV1_QUERY_TIMEOUT,
    .kind = AMF_VIDEO_ENCODER_AV1_FORCE_FRAME_TYPE,
    .start = AMF_VIDEO_ENCODER_AV1_FORCE_FRAME_TYPE_KEY,
    .headers = {AMF_VIDEO_ENCODER_AV1_FORCE_INSERT_SEQUENCE_HEADER, NULL},
    .to = AMF_VIDEO_ENCODER_AV1_MARK_CURRENT_WITH_LTR_INDEX,
    .from = AMF_VIDEO_ENCODER_AV1_FORCE_LTR_REFERENCE_BITFIELD,
    .came_as = AMF_VIDEO_ENCODER_AV1_OUTPUT_FRAME_TYPE,
    .kept_at = AMF_VIDEO_ENCODER_AV1_OUTPUT_MARKED_LTR_INDEX,
};

struct place {
    /* It belongs to somebody else. */
    void *texture;
    /* What is there while a picture is inside. */
    AMFSurface *surface;
    AMFBuffer *output;
};

struct chip {
    const struct dialect *words;
    struct chip_wish wish;
    AMFContext *context;
    AMFComponent *encoder;
    /* Whether the driver itself waits until a picture is done. */
    int waits;
    struct place places[CHIP_PLACES];
};

static AMFVariantStruct number(amf_int64 value) {
    AMFVariantStruct variant;
    AMFVariantInit(&variant);
    AMFVariantAssignInt64(&variant, value);
    return variant;
}

static AMFVariantStruct on_or_off(int value) {
    AMFVariantStruct variant;
    AMFVariantInit(&variant);
    AMFVariantAssignBool(&variant, value != 0);
    return variant;
}

/* Sets a number of the encoder. Nothing happens if there is no name for it in this format. */
static AMF_RESULT set(struct chip *chip, const wchar_t *name, amf_int64 value) {
    return name ? chip->encoder->pVtbl->SetProperty(chip->encoder, name, number(value)) : AMF_OK;
}

/* Asks for a number, which is `other` if nobody knows it. */
static amf_int64 answer(AMF_RESULT status, const AMFVariantStruct *variant, amf_int64 other) {
    if (status != AMF_OK) return other;
    switch (variant->type) {
    case AMF_VARIANT_INT64: return variant->int64Value;
    case AMF_VARIANT_BOOL: return variant->boolValue;
    default: return other;
    }
}

static amf_int64 get(struct chip *chip, const wchar_t *name, amf_int64 other) {
    AMFVariantStruct variant;
    AMFVariantInit(&variant);
    return answer(chip->encoder->pVtbl->GetProperty(chip->encoder, name, &variant), &variant, other);
}

static amf_int64 get_about(AMFBuffer *buffer, const wchar_t *name, amf_int64 other) {
    AMFVariantStruct variant;
    AMFVariantInit(&variant);
    if (!name) return other;
    return answer(buffer->pVtbl->GetProperty(buffer, name, &variant), &variant, other);
}

/* Fetches what makes everything else from the driver, which stays loaded until the end. */
static int load(AMFFactory **factory, char *why, size_t room) {
    HMODULE library = LoadLibraryExW(AMF_DLL_NAME, NULL, LOAD_LIBRARY_SEARCH_SYSTEM32);
    if (!library) return chip_fail(why, room, "there is no driver of AMD", AMF_NO_DEVICE);
    AMFQueryVersion_Fn newest =
        (AMFQueryVersion_Fn)(void *)GetProcAddress(library, AMF_QUERY_VERSION_FUNCTION_NAME);
    AMFInit_Fn begin = (AMFInit_Fn)(void *)GetProcAddress(library, AMF_INIT_FUNCTION_NAME);
    amf_uint64 version = 0;
    if (!newest || !begin || newest(&version) != AMF_OK)
        return chip_fail(why, room, "the driver is too old", AMF_NOT_SUPPORTED);
    /* Both speak the older version. */
    if (version > AMF_FULL_VERSION) version = AMF_FULL_VERSION;
    AMF_RESULT status = begin(version, factory);
    return status != AMF_OK ? chip_fail(why, room, "the driver does not answer", status) : 0;
}

static AMF_RESULT share_out(struct chip *chip, uint32_t bits, uint32_t buffer) {
    /* Not every encoder can change this one later. */
    set(chip, chip->words->buffer, buffer);
    AMF_RESULT status = set(chip, chip->words->peak, bits);
    AMF_RESULT other = set(chip, chip->words->bits, bits);
    return status != AMF_OK ? status : other;
}

static int set_up(struct chip *chip, uint32_t *kept, char *why, size_t room) {
    const struct dialect *words = chip->words;
    const struct chip_wish *wish = &chip->wish;
    AMFComponent *encoder = chip->encoder;
    if (set(chip, words->usage, words->usages[0]) != AMF_OK) {
        AMF_RESULT status = set(chip, words->usage, words->usages[1]);
        if (status != AMF_OK) return chip_fail(why, room, "it is not for games", status);
    }
    AMFRate rate = {wish->rate, 1};
    AMFSize size = {(amf_int32)wish->width, (amf_int32)wish->height};
    AMF_RESULT status;
    AMF_ASSIGN_PROPERTY_SIZE(status, encoder, words->size, size);
    AMF_ASSIGN_PROPERTY_RATE(status, encoder, words->rate, rate);
    if (status != AMF_OK) return chip_fail(why, room, "it is not that fast", status);
    for (size_t i = 0; i < sizeof words->settings / sizeof *words->settings; i++) {
        const struct setting *one = &words->settings[i];
        /* Older cards and drivers do not know all of them. */
        if (one->name)
            encoder->pVtbl->SetProperty(encoder, one->name,
                                        one->is_switch ? on_or_off((int)one->value)
                                                       : number(one->value));
    }
    set(chip, words->preset, words->presets[wish->haste < 0 ? 0 : wish->haste > 2 ? 2 : wish->haste]);
    status = set(chip, words->method, words->steady);
    if (status == AMF_OK) status = share_out(chip, wish->bits, wish->buffer);
    if (status != AMF_OK) return chip_fail(why, room, "it does not count its bits", status);
    set(chip, words->finest[0], wish->finest);
    set(chip, words->finest[1], wish->finest);
    /* H.264 can keep two, and all others can keep more. */
    for (uint32_t count = wish->kept; count > 0; count--)
        if (set(chip, words->kept, count) == AMF_OK) break;
    if (wish->has_spares && set(chip, words->most_layers, 2) == AMF_OK) set(chip, words->layers, 2);

    AMFCaps *caps = NULL;
    chip->waits = words->can_wait == NULL;
    if (words->can_wait && encoder->pVtbl->GetCaps(encoder, &caps) == AMF_OK && caps) {
        AMFVariantStruct variant;
        AMFVariantInit(&variant);
        status = caps->pVtbl->GetProperty(caps, words->can_wait, &variant);
        chip->waits = answer(status, &variant, 0) != 0;
        caps->pVtbl->Release(caps);
    }
    if (chip->waits) chip->waits = set(chip, words->wait, PATIENCE) == AMF_OK;

    /* What is too much of AV1 is cut off by whoever shows it. */
    int is_whole = words == &AV1;
    status = encoder->pVtbl->Init(encoder, AMF_SURFACE_NV12,
                                  (amf_int32)(is_whole ? wish->room_width : wish->width),
                                  (amf_int32)(is_whole ? wish->room_height : wish->height));
    if (status != AMF_OK) return chip_fail(why, room, "the card does not know this format", status);
    amf_int64 places = get(chip, words->kept, 0);
    *kept = places < 0 ? 0 : places < wish->kept ? (uint32_t)places : wish->kept;
    return 0;
}

static int amd_give_back(struct chip *chip, uint32_t place) {
    if (place >= CHIP_PLACES) return AMF_INVALID_ARG;
    struct place *spot = &chip->places[place];
    if (spot->output) spot->output->pVtbl->Release(spot->output);
    if (spot->surface) spot->surface->pVtbl->Release(spot->surface);
    spot->output = NULL;
    spot->surface = NULL;
    return 0;
}

static void amd_close(struct chip *chip) {
    if (!chip) return;
    for (uint32_t i = 0; i < CHIP_PLACES; i++) amd_give_back(chip, i);
    if (chip->encoder) {
        chip->encoder->pVtbl->Terminate(chip->encoder);
        chip->encoder->pVtbl->Release(chip->encoder);
    }
    if (chip->context) {
        chip->context->pVtbl->Terminate(chip->context);
        chip->context->pVtbl->Release(chip->context);
    }
    free(chip);
}

static int amd_open(const struct chip_wish *wish, struct chip **made, uint32_t *kept, char *why,
                    size_t room) {
    struct chip *chip = calloc(1, sizeof *chip);
    if (!chip) return chip_fail(why, room, "there is no memory", AMF_OUT_OF_MEMORY);
    chip->wish = *wish;
    chip->words = wish->format == 0 ? &H264 : wish->format == 1 ? &HEVC : &AV1;
    AMFFactory *factory = NULL;
    int result = load(&factory, why, room);
    if (!result) {
        AMF_RESULT status = factory->pVtbl->CreateContext(factory, &chip->context);
        if (status == AMF_OK)
            status = chip->context->pVtbl->InitDX11(chip->context, wish->device, AMF_DX11_0);
        if (status == AMF_OK)
            status = factory->pVtbl->CreateComponent(factory, chip->context, chip->words->encoder,
                                                     &chip->encoder);
        result = status != AMF_OK
                     ? chip_fail(why, room, "the card does not open an encoder", status)
                     : set_up(chip, kept, why, room);
    }
    if (result) {
        amd_close(chip);
        return result;
    }
    *made = chip;
    return 0;
}

static int amd_furnish(struct chip *chip, uint32_t place, void *texture) {
    if (place >= CHIP_PLACES || chip->places[place].texture) return AMF_INVALID_ARG;
    chip->places[place].texture = texture;
    return 0;
}

static int amd_encode(struct chip *chip, uint32_t place, const struct chip_order *order) {
    if (place >= CHIP_PLACES) return AMF_INVALID_ARG;
    const struct dialect *words = chip->words;
    struct place *spot = &chip->places[place];
    if (!spot->texture || spot->surface) return AMF_WRONG_STATE;
    AMFSurface *surface = NULL;
    AMF_RESULT status = chip->context->pVtbl->CreateSurfaceFromDX11Native(
        chip->context, spot->texture, &surface, NULL);
    if (status != AMF_OK) return status;
    spot->surface = surface;
    if (words != &AV1)
        surface->pVtbl->SetCrop(surface, 0, 0, (amf_int32)chip->wish.width,
                                (amf_int32)chip->wish.height);
    /* It counts in units of 100 nanoseconds. */
    surface->pVtbl->SetPts(surface, (amf_pts)order->time * 10);
    if (order->is_start) {
        surface->pVtbl->SetProperty(surface, words->kind, number(words->start));
        for (int i = 0; i < 2; i++)
            if (words->headers[i])
                surface->pVtbl->SetProperty(surface, words->headers[i], on_or_off(1));
    }
    if (order->to >= 0) surface->pVtbl->SetProperty(surface, words->to, number(order->to));
    if (order->from >= 0)
        surface->pVtbl->SetProperty(surface, words->from, number((amf_int64)1 << order->from));
    if (words->report) surface->pVtbl->SetProperty(surface, words->report, on_or_off(1));
    status = chip->encoder->pVtbl->SubmitInput(chip->encoder, (AMFData *)surface);
    if (status == AMF_OK || status == AMF_NEED_MORE_INPUT) return 0;
    amd_give_back(chip, place);
    return status;
}

static int amd_take(struct chip *chip, uint32_t place, struct chip_picture *picture) {
    if (place >= CHIP_PLACES) return AMF_INVALID_ARG;
    const struct dialect *words = chip->words;
    struct place *spot = &chip->places[place];
    AMFData *data = NULL;
    AMF_RESULT status = AMF_REPEAT;
    ULONGLONG begin = GetTickCount64();
    while (!data) {
        status = chip->encoder->pVtbl->QueryOutput(chip->encoder, &data);
        if (data) break;
        if (status != AMF_OK && status != AMF_REPEAT && status != AMF_NEED_MORE_INPUT) return status;
        if (GetTickCount64() - begin > 2 * PATIENCE) return AMF_REPEAT;
        if (!chip->waits) Sleep(1);
    }
    AMFGuid id = IID_AMFBuffer();
    status = data->pVtbl->QueryInterface(data, &id, (void **)&spot->output);
    data->pVtbl->Release(data);
    if (status != AMF_OK) return status;
    AMFBuffer *output = spot->output;
    picture->data = output->pVtbl->GetNative(output);
    picture->size = output->pVtbl->GetSize(output);
    picture->time = (uint64_t)(output->pVtbl->GetPts(output) / 10);
    picture->is_start = get_about(output, words->came_as, 1) == 0;
    picture->step = (uint32_t)get_about(output, words->step, 0);
    picture->kept = (int32_t)get_about(output, words->kept_at, -1);
    return 0;
}

static int amd_forget(struct chip *chip, uint64_t time) {
    /* It only looks at the last picture, or at one that it has to. */
    (void)chip;
    (void)time;
    return 0;
}

static int amd_adapt(struct chip *chip, uint32_t bits, uint32_t buffer) {
    return share_out(chip, bits, buffer);
}

static const char *amd_trouble(struct chip *chip) {
    (void)chip;
    return "it does not say why";
}

const struct chip_maker chip_amd = {
    0,
    amd_open,   amd_furnish, amd_encode,  amd_take,  amd_give_back,
    amd_forget, amd_adapt,   amd_trouble, amd_close,
};
