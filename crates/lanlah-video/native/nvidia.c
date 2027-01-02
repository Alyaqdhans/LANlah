/* Encoders of NVIDIA. */
#include "chip.h"

#include <stdlib.h>
#include <string.h>

#include "nvEncodeAPI.h"

/* Pictures that one can build on, if the card can do that. More than that changes next to nothing. */
#define REFERENCES 4
/* There are three so far. */
#define MOST_FORMATS 16

struct place {
    NV_ENC_REGISTERED_PTR texture;
    NV_ENC_INPUT_PTR mapped;
    /* Memory that can be lent, how long its rows are, and whether it is. */
    NV_ENC_INPUT_PTR memory;
    uint32_t stride;
    int is_lent;
    NV_ENC_OUTPUT_PTR output;
    int is_locked;
};

struct chip {
    NV_ENCODE_API_FUNCTION_LIST api;
    void *session;
    struct chip_wish wish;
    NV_ENC_CONFIG config;
    NV_ENC_INITIALIZE_PARAMS start;
    /* How many pictures there were since the last one that builds on nothing, when the last one was
     * taken, and whether nothing may build on that. */
    uint32_t number;
    uint64_t last;
    int was_spare;
    struct place places[CHIP_PLACES];
};

typedef NVENCSTATUS(NVENCAPI *create_instance)(NV_ENCODE_API_FUNCTION_LIST *);
typedef NVENCSTATUS(NVENCAPI *newest_version)(uint32_t *);

/* Fetches the functions from the driver, which stays loaded until the end. */
static int load(NV_ENCODE_API_FUNCTION_LIST *api, char *why, size_t room) {
    HMODULE library = LoadLibraryExW(L"nvEncodeAPI64.dll", NULL, LOAD_LIBRARY_SEARCH_SYSTEM32);
    if (!library)
        return chip_fail(why, room, "there is no driver of NVIDIA", NV_ENC_ERR_NO_ENCODE_DEVICE);
    newest_version newest =
        (newest_version)(void *)GetProcAddress(library, "NvEncodeAPIGetMaxSupportedVersion");
    create_instance create =
        (create_instance)(void *)GetProcAddress(library, "NvEncodeAPICreateInstance");
    uint32_t version = 0;
    if (!newest || !create || newest(&version) ||
        version < (NVENCAPI_MAJOR_VERSION << 4 | NVENCAPI_MINOR_VERSION))
        return chip_fail(why, room, "the driver is too old", NV_ENC_ERR_INVALID_VERSION);
    memset(api, 0, sizeof *api);
    api->version = NV_ENCODE_API_FUNCTION_LIST_VER;
    NVENCSTATUS status = create(api);
    return status ? chip_fail(why, room, "the driver does not answer", status) : 0;
}

static GUID codec_of(int32_t format) {
    switch (format) {
    case 0: return NV_ENC_CODEC_H264_GUID;
    case 1: return NV_ENC_CODEC_HEVC_GUID;
    default: return NV_ENC_CODEC_AV1_GUID;
    }
}

/* What the card can do with a format. 0 if it cannot, or does not know the question. */
static int ability(struct chip *chip, NV_ENC_CAPS which) {
    NV_ENC_CAPS_PARAM question = {0};
    question.version = NV_ENC_CAPS_PARAM_VER;
    question.capsToQuery = which;
    int answer = 0;
    GUID codec = codec_of(chip->wish.format);
    NVENCSTATUS status = chip->api.nvEncGetEncodeCaps(chip->session, codec, &question, &answer);
    return status ? 0 : answer;
}

/* Whether the card knows a format at all. */
static int check_format(struct chip *chip, char *why, size_t room) {
    GUID wanted = codec_of(chip->wish.format), known[MOST_FORMATS];
    uint32_t count = 0;
    /* It only writes down a list that is exactly as long as it wants. */
    NVENCSTATUS status = chip->api.nvEncGetEncodeGUIDCount(chip->session, &count);
    if (count > MOST_FORMATS) count = MOST_FORMATS;
    if (!status) status = chip->api.nvEncGetEncodeGUIDs(chip->session, known, count, &count);
    if (status) return chip_fail(why, room, "the card does not say what it knows", status);
    for (uint32_t i = 0; i < count; i++)
        if (!memcmp(&known[i], &wanted, sizeof wanted)) return 0;
    return chip_fail(why, room, "the card does not know this format", NV_ENC_ERR_UNSUPPORTED_PARAM);
}

/* Colours as in films, which is what everybody who watches expects. */
static void describe_colours(NV_ENC_CONFIG_H264_VUI_PARAMETERS *about) {
    about->videoSignalTypePresentFlag = 1;
    about->videoFormat = NV_ENC_VUI_VIDEO_FORMAT_UNSPECIFIED;
    about->videoFullRangeFlag = 0;
    about->colourDescriptionPresentFlag = 1;
    about->colourPrimaries = NV_ENC_VUI_COLOR_PRIMARIES_BT709;
    about->transferCharacteristics = NV_ENC_VUI_TRANSFER_CHARACTERISTIC_BT709;
    about->colourMatrix = NV_ENC_VUI_MATRIX_COEFFS_BT709;
    /* Nobody has to wait for pictures that could come in another order. */
    about->bitstreamRestrictionFlag = 1;
}

static uint32_t least(uint32_t one, uint32_t other) { return one < other ? one : other; }

/* Sets what is different from one format to the next. Returns how many pictures are kept. */
static uint32_t set_up_format(struct chip *chip) {
    const struct chip_wish *wish = &chip->wish;
    NV_ENC_CODEC_CONFIG *codec = &chip->config.encodeCodecConfig;
    uint32_t kept = least(wish->kept, (uint32_t)ability(chip, NV_ENC_CAPS_NUM_MAX_LTR_FRAMES));
    uint32_t references = ability(chip, NV_ENC_CAPS_SUPPORT_MULTIPLE_REF_FRAMES) ? REFERENCES : 1;
    NV_ENC_NUM_REF_FRAMES used = references > 1 ? NV_ENC_NUM_REF_FRAMES_4 : NV_ENC_NUM_REF_FRAMES_1;
    switch (wish->format) {
    case 0:
        chip->config.profileGUID = NV_ENC_H264_PROFILE_HIGH_GUID;
        codec->h264Config.repeatSPSPPS = 1;
        codec->h264Config.idrPeriod = NVENC_INFINITE_GOPLENGTH;
        codec->h264Config.chromaFormatIDC = 1;
        codec->h264Config.sliceMode = 3;
        codec->h264Config.sliceModeData = 1;
        codec->h264Config.entropyCodingMode = ability(chip, NV_ENC_CAPS_SUPPORT_CABAC)
                                                  ? NV_ENC_H264_ENTROPY_CODING_MODE_CABAC
                                                  : NV_ENC_H264_ENTROPY_CODING_MODE_CAVLC;
        codec->h264Config.enableLTR = kept > 0;
        codec->h264Config.ltrNumFrames = kept;
        codec->h264Config.maxNumRefFrames = references + kept;
        codec->h264Config.numRefL0 = used;
        describe_colours(&codec->h264Config.h264VUIParameters);
        break;
    case 1:
        chip->config.profileGUID = NV_ENC_HEVC_PROFILE_MAIN_GUID;
        codec->hevcConfig.repeatSPSPPS = 1;
        codec->hevcConfig.idrPeriod = NVENC_INFINITE_GOPLENGTH;
        codec->hevcConfig.chromaFormatIDC = 1;
        codec->hevcConfig.sliceMode = 3;
        codec->hevcConfig.sliceModeData = 1;
        codec->hevcConfig.enableLTR = kept > 0;
        codec->hevcConfig.ltrNumFrames = kept;
        codec->hevcConfig.maxNumRefFramesInDPB = references + kept;
        codec->hevcConfig.numRefL0 = used;
        describe_colours(&codec->hevcConfig.hevcVUIParameters);
        break;
    default:
        /* There is no way to go on from a certain older picture, so nothing is kept. */
        kept = 0;
        chip->config.profileGUID = NV_ENC_AV1_PROFILE_MAIN_GUID;
        codec->av1Config.repeatSeqHdr = 1;
        codec->av1Config.idrPeriod = NVENC_INFINITE_GOPLENGTH;
        codec->av1Config.chromaFormatIDC = 1;
        codec->av1Config.maxNumRefFramesInDPB = references;
        codec->av1Config.numFwdRefs = used;
        codec->av1Config.colorPrimaries = NV_ENC_VUI_COLOR_PRIMARIES_BT709;
        codec->av1Config.transferCharacteristics = NV_ENC_VUI_TRANSFER_CHARACTERISTIC_BT709;
        codec->av1Config.matrixCoefficients = NV_ENC_VUI_MATRIX_COEFFS_BT709;
        break;
    }
    return kept;
}

static const char *nvidia_trouble(struct chip *chip) {
    const char *why = NULL;
    if (chip->session && chip->api.nvEncGetLastErrorString)
        why = chip->api.nvEncGetLastErrorString(chip->session);
    return why && *why ? why : "it does not say why";
}

/* How much the card does for every picture. */
static GUID preset_of(int32_t haste) {
    return haste < 1 ? NV_ENC_PRESET_P7_GUID : haste < 2 ? NV_ENC_PRESET_P3_GUID : NV_ENC_PRESET_P1_GUID;
}

static int set_up(struct chip *chip, uint32_t *kept, char *why, size_t room) {
    const struct chip_wish *wish = &chip->wish;
    GUID codec = codec_of(wish->format), preset = preset_of(wish->haste);
    if ((int)wish->width > ability(chip, NV_ENC_CAPS_WIDTH_MAX) ||
        (int)wish->height > ability(chip, NV_ENC_CAPS_HEIGHT_MAX))
        return chip_fail(why, room, "it cannot be that large", NV_ENC_ERR_UNSUPPORTED_PARAM);

    /* Without waiting for later pictures. */
    NV_ENC_PRESET_CONFIG usual = {0};
    usual.version = NV_ENC_PRESET_CONFIG_VER;
    usual.presetCfg.version = NV_ENC_CONFIG_VER;
    NVENCSTATUS status = chip->api.nvEncGetEncodePresetConfigEx(
        chip->session, codec, preset, NV_ENC_TUNING_INFO_LOW_LATENCY, &usual);
    if (status) return chip_fail(why, room, "it does not know its own settings", status);
    chip->config = usual.presetCfg;
    chip->config.version = NV_ENC_CONFIG_VER;
    chip->config.gopLength = NVENC_INFINITE_GOPLENGTH;
    chip->config.frameIntervalP = 1;

    NV_ENC_RC_PARAMS *rates = &chip->config.rcParams;
    /* Every picture says itself how coarse it has to be. */
    rates->rateControlMode = NV_ENC_PARAMS_RC_CONSTQP;
    rates->constQP.qpIntra = rates->constQP.qpInterP = rates->constQP.qpInterB =
        chip_step(wish->format, CHIP_BEGIN);
    rates->multiPass = NV_ENC_MULTI_PASS_DISABLED;
    rates->zeroReorderDelay = 1;
    rates->enableLookahead = 0;
    /* More bits for calm areas make games look worse. */
    rates->enableAQ = 0;
    rates->enableTemporalAQ = 0;
    *kept = set_up_format(chip);

    NV_ENC_INITIALIZE_PARAMS *start = &chip->start;
    start->version = NV_ENC_INITIALIZE_PARAMS_VER;
    start->encodeGUID = codec;
    start->presetGUID = preset;
    start->tuningInfo = NV_ENC_TUNING_INFO_LOW_LATENCY;
    start->encodeWidth = start->darWidth = wish->width;
    start->encodeHeight = start->darHeight = wish->height;
    start->frameRateNum = wish->rate;
    start->frameRateDen = 1;
    /* It hears what every picture is, because it never makes any on which nothing builds by itself. */
    start->enablePTD = 0;
    start->encodeConfig = &chip->config;
    status = chip->api.nvEncInitializeEncoder(chip->session, start);
    if (status) return chip_fail(why, room, nvidia_trouble(chip), status);

    for (int i = 0; i < CHIP_PLACES; i++) {
        NV_ENC_CREATE_BITSTREAM_BUFFER buffer = {0};
        buffer.version = NV_ENC_CREATE_BITSTREAM_BUFFER_VER;
        status = chip->api.nvEncCreateBitstreamBuffer(chip->session, &buffer);
        if (status) return chip_fail(why, room, "there is no room for what comes out", status);
        chip->places[i].output = buffer.bitstreamBuffer;
    }
    return 0;
}

static int nvidia_give_back(struct chip *chip, uint32_t place) {
    if (place >= CHIP_PLACES) return NV_ENC_ERR_INVALID_PARAM;
    struct place *spot = &chip->places[place];
    NVENCSTATUS status = NV_ENC_SUCCESS;
    if (spot->is_locked) status = chip->api.nvEncUnlockBitstream(chip->session, spot->output);
    spot->is_locked = 0;
    if (spot->mapped) {
        NVENCSTATUS result = chip->api.nvEncUnmapInputResource(chip->session, spot->mapped);
        if (!status) status = result;
    }
    spot->mapped = NULL;
    return status;
}

static void nvidia_close(struct chip *chip) {
    if (!chip) return;
    if (chip->session) {
        for (uint32_t i = 0; i < CHIP_PLACES; i++) {
            struct place *spot = &chip->places[i];
            nvidia_give_back(chip, i);
            if (spot->is_lent) chip->api.nvEncUnlockInputBuffer(chip->session, spot->memory);
            if (spot->memory) chip->api.nvEncDestroyInputBuffer(chip->session, spot->memory);
            if (spot->texture) chip->api.nvEncUnregisterResource(chip->session, spot->texture);
            if (spot->output) chip->api.nvEncDestroyBitstreamBuffer(chip->session, spot->output);
        }
        chip->api.nvEncDestroyEncoder(chip->session);
    }
    free(chip);
}

static int nvidia_open(const struct chip_wish *wish, struct chip **made, uint32_t *kept, char *why,
                       size_t room) {
    struct chip *chip = calloc(1, sizeof *chip);
    if (!chip) return chip_fail(why, room, "there is no memory", NV_ENC_ERR_OUT_OF_MEMORY);
    chip->wish = *wish;
    int status = load(&chip->api, why, room);
    if (!status) {
        NV_ENC_OPEN_ENCODE_SESSION_EX_PARAMS session = {0};
        session.version = NV_ENC_OPEN_ENCODE_SESSION_EX_PARAMS_VER;
        session.deviceType = NV_ENC_DEVICE_TYPE_DIRECTX;
        session.device = wish->device;
        session.apiVersion = NVENCAPI_VERSION;
        status = chip->api.nvEncOpenEncodeSessionEx(&session, &chip->session);
        if (status) chip_fail(why, room, "the card does not open an encoder", status);
    }
    if (!status) status = check_format(chip, why, room);
    if (!status) status = set_up(chip, kept, why, room);
    if (status) {
        nvidia_close(chip);
        return status;
    }
    *made = chip;
    return 0;
}

static int nvidia_furnish(struct chip *chip, uint32_t place, void *texture) {
    if (place >= CHIP_PLACES || chip->places[place].texture) return NV_ENC_ERR_INVALID_PARAM;
    NV_ENC_REGISTER_RESOURCE about = {0};
    about.version = NV_ENC_REGISTER_RESOURCE_VER;
    about.resourceType = NV_ENC_INPUT_RESOURCE_TYPE_DIRECTX;
    about.width = chip->wish.room_width;
    about.height = chip->wish.room_height;
    about.resourceToRegister = texture;
    about.bufferFormat = NV_ENC_BUFFER_FORMAT_NV12;
    about.bufferUsage = NV_ENC_INPUT_IMAGE;
    NVENCSTATUS status = chip->api.nvEncRegisterResource(chip->session, &about);
    if (!status) chip->places[place].texture = about.registeredResource;
    return status;
}

static int nvidia_lend(struct chip *chip, uint32_t place, uint8_t **data, uint32_t *stride) {
    if (place >= CHIP_PLACES) return NV_ENC_ERR_INVALID_PARAM;
    struct place *spot = &chip->places[place];
    if (spot->is_lent || spot->mapped) return NV_ENC_ERR_INVALID_CALL;
    if (!spot->memory) {
        NV_ENC_CREATE_INPUT_BUFFER about = {0};
        about.version = NV_ENC_CREATE_INPUT_BUFFER_VER;
        about.width = chip->wish.room_width;
        about.height = chip->wish.room_height;
        about.bufferFmt = NV_ENC_BUFFER_FORMAT_NV12;
        NVENCSTATUS status = chip->api.nvEncCreateInputBuffer(chip->session, &about);
        if (status) return status;
        spot->memory = about.inputBuffer;
    }
    NV_ENC_LOCK_INPUT_BUFFER lock = {0};
    lock.version = NV_ENC_LOCK_INPUT_BUFFER_VER;
    lock.inputBuffer = spot->memory;
    NVENCSTATUS status = chip->api.nvEncLockInputBuffer(chip->session, &lock);
    if (status) return status;
    spot->is_lent = 1;
    *data = lock.bufferDataPtr;
    *stride = spot->stride = lock.pitch;
    return 0;
}

static int nvidia_forget(struct chip *chip, uint64_t time) {
    if (!ability(chip, NV_ENC_CAPS_SUPPORT_REF_PIC_INVALIDATION)) return NV_ENC_ERR_UNIMPLEMENTED;
    return chip->api.nvEncInvalidateRefFrames(chip->session, time);
}

/* From the next picture on, all of them are this coarse. */
static int set_step(struct chip *chip, uint32_t step) {
    NV_ENC_QP *now = &chip->config.rcParams.constQP;
    uint32_t next = chip_step(chip->wish.format, step);
    if (now->qpInterP == next) return 0;
    now->qpInterP = now->qpInterB = now->qpIntra = next;
    NV_ENC_RECONFIGURE_PARAMS change = {0};
    change.version = NV_ENC_RECONFIGURE_PARAMS_VER;
    change.reInitEncodeParams = chip->start;
    return chip->api.nvEncReconfigureEncoder(chip->session, &change);
}

/* Writes down where the picture of a place is: in memory, or otherwise in its texture. */
static int find_picture(struct chip *chip, struct place *spot, NV_ENC_PIC_PARAMS *picture) {
    picture->bufferFmt = NV_ENC_BUFFER_FORMAT_NV12;
    if (spot->is_lent) {
        spot->is_lent = 0;
        picture->inputBuffer = spot->memory;
        picture->inputPitch = spot->stride;
        return chip->api.nvEncUnlockInputBuffer(chip->session, spot->memory);
    }
    NV_ENC_MAP_INPUT_RESOURCE map = {0};
    map.version = NV_ENC_MAP_INPUT_RESOURCE_VER;
    map.registeredResource = spot->texture;
    NVENCSTATUS status = chip->api.nvEncMapInputResource(chip->session, &map);
    if (status) return status;
    spot->mapped = map.mappedResource;
    picture->inputBuffer = map.mappedResource;
    picture->inputPitch = chip->wish.room_width;
    picture->bufferFmt = map.mappedBufferFmt;
    return 0;
}

static int nvidia_encode(struct chip *chip, uint32_t place, const struct chip_order *order) {
    if (place >= CHIP_PLACES) return NV_ENC_ERR_INVALID_PARAM;
    struct place *spot = &chip->places[place];
    if (!spot->texture || spot->mapped) return NV_ENC_ERR_INVALID_CALL;
    /* Only H.264 does what it is told about the last one. All others may not look at it again. */
    if (chip->was_spare && chip->wish.format > 0) {
        int status = nvidia_forget(chip, chip->last);
        if (status) return status;
    }
    int result = set_step(chip, order->step);
    if (result) return result;
    chip->last = order->time;
    chip->was_spare = order->is_spare;
    NV_ENC_PIC_PARAMS picture = {0};
    picture.version = NV_ENC_PIC_PARAMS_VER;
    result = find_picture(chip, spot, &picture);
    if (result) return result;
    picture.inputWidth = chip->wish.room_width;
    picture.inputHeight = chip->wish.room_height;
    picture.outputBitstream = spot->output;
    picture.pictureStruct = NV_ENC_PIC_STRUCT_FRAME;
    picture.inputTimeStamp = order->time;
    chip->number = order->is_start ? 0 : chip->number + 1;
    picture.pictureType = order->is_start ? NV_ENC_PIC_TYPE_IDR : NV_ENC_PIC_TYPE_P;
    if (order->is_start)
        picture.encodePicFlags = NV_ENC_PIC_FLAG_FORCEIDR | NV_ENC_PIC_FLAG_OUTPUT_SPSPPS;
    if (chip->wish.format == 0) {
        NV_ENC_PIC_PARAMS_H264 *own = &picture.codecPicParams.h264PicParams;
        /* Half pictures count there. */
        own->displayPOCSyntax = 2 * chip->number;
        own->refPicFlag = !order->is_spare;
        own->ltrMarkFrame = order->to >= 0;
        own->ltrMarkFrameIdx = order->to >= 0 ? (uint32_t)order->to : 0;
        own->ltrUseFrames = order->from >= 0;
        own->ltrUseFrameBitmap = order->from >= 0 ? 1u << order->from : 0;
    } else if (chip->wish.format == 1) {
        NV_ENC_PIC_PARAMS_HEVC *own = &picture.codecPicParams.hevcPicParams;
        own->displayPOCSyntax = chip->number;
        own->refPicFlag = !order->is_spare;
        own->ltrMarkFrame = order->to >= 0;
        own->ltrMarkFrameIdx = order->to >= 0 ? (uint32_t)order->to : 0;
        own->ltrUseFrames = order->from >= 0;
        own->ltrUseFrameBitmap = order->from >= 0 ? 1u << order->from : 0;
    } else {
        NV_ENC_PIC_PARAMS_AV1 *own = &picture.codecPicParams.av1PicParams;
        own->displayPOCSyntax = chip->number;
        own->refPicFlag = !order->is_spare;
    }
    NVENCSTATUS status = chip->api.nvEncEncodePicture(chip->session, &picture);
    if (status && spot->mapped) {
        chip->api.nvEncUnmapInputResource(chip->session, spot->mapped);
        spot->mapped = NULL;
    }
    return status;
}

static int nvidia_take(struct chip *chip, uint32_t place, struct chip_picture *picture) {
    if (place >= CHIP_PLACES) return NV_ENC_ERR_INVALID_PARAM;
    struct place *spot = &chip->places[place];
    NV_ENC_LOCK_BITSTREAM lock = {0};
    lock.version = NV_ENC_LOCK_BITSTREAM_VER;
    lock.outputBitstream = spot->output;
    /* This waits until the card is done. */
    NVENCSTATUS status = chip->api.nvEncLockBitstream(chip->session, &lock);
    if (status) return status;
    spot->is_locked = 1;
    picture->data = lock.bitstreamBufferPtr;
    picture->size = lock.bitstreamSizeInBytes;
    picture->time = lock.outputTimeStamp;
    picture->is_start = lock.pictureType == NV_ENC_PIC_TYPE_IDR;
    picture->kept = lock.ltrFrame ? (int32_t)lock.ltrFrameIdx : -1;
    return 0;
}

const struct chip_maker chip_nvidia = {
    0,
    1,
    nvidia_open,      nvidia_furnish, nvidia_lend,    nvidia_encode, nvidia_take,
    nvidia_give_back, nvidia_forget,  nvidia_trouble, nvidia_close,
};
