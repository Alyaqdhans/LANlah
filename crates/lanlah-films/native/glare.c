/* Takes the glare out of films in HDR, see glare.h.
 *
 * In HDR, a sheet of paper is as bright as on every other screen, but the sun can be fifty times
 * brighter than that. Other screens have nothing left for it, so everything has to move closer
 * together. How much depends on the scene, which is why every picture is measured. The formula
 * belongs to FFmpeg, which has it from libplacebo.
 *
 * FFmpeg would turn every pixel into red, green and blue, look it up in two large tables, and turn
 * it back. Here, there is a single table for the brightness and the tints as they are in a film.
 * Hardly any picture needs more than a fiftieth of it. So only what is needed is made, and another
 * scene costs next to nothing. */

#include "glare.h"

#include <math.h>
#include <stdlib.h>
#include <string.h>

#include <libavutil/csp.h>
#include <libavutil/mem.h>
#include <libavutil/slicethread.h>
#include <libswscale/cms.h>
#include <libswscale/format.h>

/* FFmpeg is asked for so many shades of every colour that goes in, and for so many tints that come
 * out. */
#define NODES 33
#define HUES 65
#define TONES 257
/* The table has so many tints of blue and of red. What is between two of them is mixed. */
#define BITS 4
#define SIZE (1 << BITS)
#define TINTS ((1024 >> BITS) + 1)
/* It has every brightness that ten bits can say, and the tints for every fourth one. The formula is
 * asked for these, and the others are in between. */
#define STEPS 1024
#define COARSE 4
#define ASKED (STEPS / COARSE + 1)

/* White on an ordinary screen, in candelas per square metre (nits). */
#define WHITE 203
/* This share of a picture may be brighter than what counts as its brightest spot. Single pixels
 * say nothing. */
#define SPARKS 0.0005f
/* It takes about so many pictures to get used to another brightness. */
#define PERIOD 20
/* With such a difference it may be another scene, and with this one it surely is. */
#define MAYBE_NEW 0.01f
#define SURELY_NEW 0.03f
/* Nobody sees a smaller difference. */
#define INVISIBLE 0.003f

/* How bright a picture is, as PQ counts it: from 0 to 1, and the eye sees every step alike. */
typedef struct Scene {
    float peak, average;
} Scene;

/* The part of the table for one tint. Every step of what comes out is divided into 256. */
typedef struct Column {
    uint16_t bright[STEPS];
    uint16_t tint[ASKED][2];
} Column;

struct Glare {
    SwsColorMap map;
    enum AVColorSpace space;
    enum AVColorRange range;
    float worth[STEPS]; /* how bright every step is without a tint, as PQ counts it */
    v3u16_t to_ipt[NODES * NODES * NODES];
    v3u16_t to_rgb[HUES * HUES * NODES];
    v2u16_t tone[TONES + 1];
    Scene seen, used; /* what everybody is used to, and what the table is made for */
    int has_seen;

    AVSliceThread *helpers;
    int count;
    /* What all helpers work on at the moment. */
    void (*task)(struct Glare *glare, int part, int parts);
    const AVFrame *from;
    uint8_t *to[2];
    int stride[2];
    struct Notes {
        uint32_t bright[STEPS];
        uint8_t is_needed[TINTS][TINTS];
    } *notes; /* of every helper */
    uint8_t is_there[TINTS][TINTS];
    uint16_t missing[TINTS * TINTS];
    int missing_count;

    Column columns[TINTS][TINTS];
};

int glare_is_needed(const AVFrame *frame)
{
    return frame->color_trc == AVCOL_TRC_SMPTE2084 || frame->color_trc == AVCOL_TRC_ARIB_STD_B67;
}

static int help(void *owner, int part, int helper, int parts, int helpers)
{
    Glare *glare = owner;
    glare->task(glare, part, parts);
    return 0;
}

static void share(Glare *glare, void (*task)(Glare *, int, int), int parts)
{
    glare->task = task;
    avpriv_slicethread_execute2(glare->helpers, parts, 0);
}

/* --- Brightness ------------------------------------------------------------------------------ */

static float to_pq(float nits)
{
    float y = powf(fmaxf(nits, 0) / 10000, 2610 / 16384.f);
    return powf((3424 / 4096.f + 2413 / 128.f * y) / (1 + 2392 / 128.f * y), 2523 / 32.f);
}

static float from_pq(float value)
{
    float p = powf(av_clipf(value, 0, 1), 32 / 2523.f);
    float y = fmaxf(p - 3424 / 4096.f, 0) / (2413 / 128.f - 2392 / 128.f * p);
    return 10000 * powf(y, 16384 / 2610.f);
}

/* HLG says what a camera has seen. This is how a screen with 1000 nits shows it. */
static float from_hlg(float value)
{
    float seen = value <= 0.5f ? value * value / 3
                               : (expf((value - 0.55991073f) / 0.17883277f) + 0.28466892f) / 12;
    return 1000 * powf(seen, 1.2f);
}

static const uint16_t *row(const AVFrame *frame, int plane, int y)
{
    return (const uint16_t *)(frame->data[plane] + (ptrdiff_t)y * frame->linesize[plane]);
}

/* Counts how often there is which brightness, and notes which parts of the table are needed. */
static void look(Glare *glare, int part, int parts)
{
    const AVFrame *from = glare->from;
    struct Notes *notes = &glare->notes[part];
    int is_packed = from->format == AV_PIX_FMT_P010LE, shift = is_packed ? 6 : 0;
    int pairs = from->height / 2, end = pairs * (part + 1) / parts;
    memset(notes, 0, sizeof *notes);
    for (int y = pairs * part / parts; y < end; y++) {
        const uint16_t *bright = row(from, 0, 2 * y), *blue = row(from, 1, y);
        const uint16_t *red = is_packed ? blue + 1 : row(from, 2, y);
        int next = is_packed ? 2 : 1;
        for (int x = 0; x < from->width / 2; x++) {
            int b = blue[x * next] >> shift & 1023, r = red[x * next] >> shift & 1023;
            notes->is_needed[b >> BITS][r >> BITS] = 1;
        }
        if (y % 2 == 0)
            for (int x = 0; x < from->width; x += 2)
                notes->bright[bright[x] >> shift & 1023]++;
    }
}

/* How bright the picture is that was counted. */
static Scene measure(const Glare *glare)
{
    uint32_t bright[STEPS] = {0}, all = 0;
    for (int helper = 0; helper < glare->count; helper++)
        for (int step = 0; step < STEPS; step++)
            bright[step] += glare->notes[helper].bright[step];
    double sum = 0;
    for (int step = 0; step < STEPS; step++) {
        all += bright[step];
        sum += (double)bright[step] * glare->worth[step];
    }
    int peak = STEPS - 1;
    for (double above = 0; peak > 0 && (above += bright[peak]) <= all * SPARKS;)
        peak--;
    return (Scene){.peak = glare->worth[peak], .average = sum / FFMAX(all, 1)};
}

/* Follows the brightness: slowly as long as it is the same scene, so that nothing flickers. */
static void follow(Glare *glare, Scene scene)
{
    Scene *seen = &glare->seen;
    float by = fmaxf(fabsf(scene.peak - seen->peak), fabsf(scene.average - seen->average));
    float newness = av_clipf((by - MAYBE_NEW) / (SURELY_NEW - MAYBE_NEW), 0, 1);
    float speed = glare->has_seen ? fmaxf(1.f / PERIOD, newness) : 1;
    seen->peak += (scene.peak - seen->peak) * speed;
    seen->average += (scene.average - seen->average) * speed;

    float peak = fabsf(seen->peak - glare->used.peak);
    float average = fabsf(seen->average - glare->used.average);
    if (glare->has_seen && peak < INVISIBLE && average < INVISIBLE)
        return;
    glare->has_seen = 1;
    glare->used = *seen;
    SwsColor *color = &glare->map.src;
    color->frame_peak = av_d2q(fmaxf(from_pq(seen->peak), WHITE), 1 << 16);
    color->frame_avg = av_d2q(fmaxf(from_pq(seen->average), 0.001f), 1 << 16);
    ff_sws_tone_map_generate(glare->tone, TONES, &glare->map);
    glare->tone[TONES] = glare->tone[TONES - 1];
    memset(glare->is_there, 0, sizeof glare->is_there);
}

/* --- The table ------------------------------------------------------------------------------- */

static void mix(float out[3], const v3u16_t *value, float share)
{
    out[0] += share * value->x;
    out[1] += share * value->y;
    out[2] += share * value->z;
}

/* Says between which two places something is, and how far it is from the first one. */
static int find(float value, int count, float *rest)
{
    float place = av_clipf(value, 0, 1) * (count - 1);
    int low = FFMIN((int)place, count - 2);
    *rest = place - low;
    return low;
}

/* What the formula says about a colour. Everything goes from 0 to 1. */
static void ask(const Glare *glare, const float color[3], float out[3])
{
    static const int step[3] = {1, NODES, NODES * NODES}, wide[3] = {1, NODES, NODES * HUES};
    const v3u16_t *node = glare->to_ipt;
    float rest[3], ipt[3] = {0}, rgb[3] = {0};
    for (int i = 0; i < 3; i++)
        node += step[i] * find(color[i], NODES, &rest[i]);
    /* From one corner of a cube to the opposite one, and first along the side with the most. */
    int order[3] = {0, 1, 2};
    for (int i = 0; i < 2; i++)
        for (int j = i + 1; j < 3; j++)
            if (rest[order[j]] > rest[order[i]])
                FFSWAP(int, order[i], order[j]);
    mix(ipt, node, 1 - rest[order[0]]);
    for (int i = 0; i < 3; i++) {
        node += step[order[i]];
        mix(ipt, node, rest[order[i]] - (i < 2 ? rest[order[i + 1]] : 0));
    }

    /* What becomes darker also loses some of its colour. */
    float part, bright = ipt[0] / 65535;
    const v2u16_t *tone = glare->tone + find(bright, TONES, &part);
    float shown = (tone[0].x * (1 - part) + tone[1].x * part) / 65535;
    float colour = (tone[0].y * (1 - part) + tone[1].y * part) / 32768;
    float p = 0.5f + (ipt[1] / 65535 - 0.5f) * colour, t = 0.5f + (ipt[2] / 65535 - 0.5f) * colour;

    node = glare->to_rgb + find(shown, NODES, &rest[0]);
    node += find(p, HUES, &rest[1]) * NODES + find(t, HUES, &rest[2]) * NODES * HUES;
    for (int corner = 0; corner < 8; corner++) {
        float share = 1;
        int place = 0;
        for (int i = 0; i < 3; i++) {
            share *= corner >> i & 1 ? rest[i] : 1 - rest[i];
            place += corner >> i & 1 ? wide[i] : 0;
        }
        mix(rgb, node + place, share);
    }
    for (int i = 0; i < 3; i++)
        out[i] = rgb[i] / 65535;
}

static uint16_t to_step(float value)
{
    return (uint16_t)lrintf(av_clipf(value * 256, 0, 65535));
}

/* Makes a part of the table. */
static void make(Glare *glare, int part, int parts)
{
    int place = glare->missing[part], blue = place / TINTS, red = place % TINTS;
    Column *column = &glare->columns[blue][red];
    const AVLumaCoefficients *shares = av_csp_luma_coeffs_from_avcsp(glare->space);
    float kr = av_q2d(shares->cr), kb = av_q2d(shares->cb), kg = 1 - kr - kb;
    int is_full = glare->range == AVCOL_RANGE_JPEG;
    float black = is_full ? 0 : 64, all = is_full ? 1023 : 876, tints = is_full ? 1023 : 896;
    float u = (blue * SIZE - 512) / tints, v = (red * SIZE - 512) / tints, last = 0;
    for (int i = 0; i < ASKED; i++) {
        float y = (i * COARSE - black) / all, shown[3];
        float r = y + 2 * (1 - kr) * v, b = y + 2 * (1 - kb) * u;
        ask(glare, (float[3]){r, (y - kr * r - kb * b) / kg, b}, shown);
        y = 0.2126f * shown[0] + 0.7152f * shown[1] + 0.0722f * shown[2];
        column->tint[i][0] = to_step(128 + 224 * (shown[2] - y) / 1.8556f);
        column->tint[i][1] = to_step(128 + 224 * (shown[0] - y) / 1.5748f);
        float bright = 16 + 219 * y;
        for (int j = 0; i && j < COARSE; j++)
            column->bright[(i - 1) * COARSE + j] = to_step(last + (bright - last) * j / COARSE);
        last = bright;
    }
    glare->is_there[blue][red] = 1;
}

/* Finds out which parts of the table are needed for this picture, but not there. */
static void miss(Glare *glare)
{
    static const int corner[4][2] = {{0, 0}, {0, 1}, {1, 0}, {1, 1}};
    uint8_t is_noted[TINTS][TINTS] = {{0}};
    glare->missing_count = 0;
    for (int b = 0; b < TINTS - 1; b++)
        for (int r = 0; r < TINTS - 1; r++) {
            int is_needed = 0;
            for (int helper = 0; helper < glare->count; helper++)
                is_needed |= glare->notes[helper].is_needed[b][r];
            for (int i = 0; is_needed && i < 4; i++) {
                int blue = b + corner[i][0], red = r + corner[i][1];
                if (!glare->is_there[blue][red] && !is_noted[blue][red])
                    glare->missing[glare->missing_count++] = blue * TINTS + red;
                is_noted[blue][red] = 1;
            }
        }
}

/* --- Pictures -------------------------------------------------------------------------------- */

/* Between two steps, the place of a pixel decides which one it gets. So nobody sees where one of
 * them ends. */
static const uint8_t PATTERN[8][8] = {
    {2, 130, 34, 162, 10, 138, 42, 170},  {194, 66, 226, 98, 202, 74, 234, 106},
    {50, 178, 18, 146, 58, 186, 26, 154}, {242, 114, 210, 82, 250, 122, 218, 90},
    {14, 142, 46, 174, 6, 134, 38, 166},  {206, 78, 238, 110, 198, 70, 230, 102},
    {62, 190, 30, 158, 54, 182, 22, 150}, {254, 126, 222, 94, 246, 118, 214, 86},
};

static void paint(Glare *glare, int part, int parts)
{
    const AVFrame *from = glare->from;
    int is_packed = from->format == AV_PIX_FMT_P010LE, shift = is_packed ? 6 : 0;
    int pairs = from->height / 2, end = pairs * (part + 1) / parts, next = is_packed ? 2 : 1;
    for (int y = pairs * part / parts; y < end; y++) {
        const uint16_t *up = row(from, 0, 2 * y), *down = row(from, 0, 2 * y + 1);
        const uint16_t *blue = row(from, 1, y), *red = is_packed ? blue + 1 : row(from, 2, y);
        uint8_t *high = glare->to[0] + (ptrdiff_t)2 * y * glare->stride[0];
        uint8_t *low = high + glare->stride[0];
        uint8_t *tints = glare->to[1] + (ptrdiff_t)y * glare->stride[1];
        const uint8_t *above = PATTERN[2 * y % 8], *below = PATTERN[(2 * y + 1) % 8];
        const uint8_t *between = PATTERN[y % 8];
        for (int x = 0; x < from->width / 2; x++) {
            unsigned b = blue[x * next] >> shift & 1023, r = red[x * next] >> shift & 1023;
            const Column *c = &glare->columns[b >> BITS][r >> BITS], *d = c + TINTS;
            unsigned both = (b % SIZE) * (r % SIZE);
            unsigned only_b = (b % SIZE) * SIZE - both, only_r = (r % SIZE) * SIZE - both;
            unsigned none = SIZE * SIZE - both - only_b - only_r;
#define MIX(part) \
    ((c[0].part * none + c[1].part * only_r + d[0].part * only_b + d[1].part * both) >> (2 * BITS))
            unsigned a0 = up[2 * x] >> shift & 1023, a1 = up[2 * x + 1] >> shift & 1023;
            unsigned a2 = down[2 * x] >> shift & 1023, a3 = down[2 * x + 1] >> shift & 1023;
            unsigned column = 2 * x % 8;
            high[2 * x] = (MIX(bright[a0]) + above[column]) >> 8;
            high[2 * x + 1] = (MIX(bright[a1]) + above[column + 1]) >> 8;
            low[2 * x] = (MIX(bright[a2]) + below[column]) >> 8;
            low[2 * x + 1] = (MIX(bright[a3]) + below[column + 1]) >> 8;
            unsigned all = (a0 + a1 + a2 + a3 + 2 * COARSE) / (4 * COARSE);
            tints[2 * x] = (MIX(tint[all][0]) + between[x % 8]) >> 8;
            tints[2 * x + 1] = (MIX(tint[all][1]) + between[x % 8]) >> 8;
#undef MIX
        }
    }
}

void glare_paint(Glare *glare, const AVFrame *from, uint8_t *const to[2], const int stride[2])
{
    glare->from = from;
    for (int i = 0; i < 2; i++) {
        glare->to[i] = to[i];
        glare->stride[i] = stride[i];
    }
    share(glare, look, glare->count);
    follow(glare, measure(glare));
    miss(glare);
    if (glare->missing_count)
        share(glare, make, glare->missing_count);
    share(glare, paint, glare->count);
}

/* --- Beginning and end ----------------------------------------------------------------------- */

static int fits(const Glare *glare, const AVFrame *frame)
{
    return glare->map.src.trc == frame->color_trc &&
           glare->map.src.prim == frame->color_primaries && glare->space == frame->colorspace &&
           glare->range == frame->color_range;
}

int glare_prepare(Glare **place, const AVFrame *like, int threads)
{
    if (*place && fits(*place, like))
        return 0;
    glare_close(place);
    const AVColorPrimariesDesc *own = av_csp_primaries_desc_from_id(like->color_primaries);
    const AVColorPrimariesDesc *wanted = av_csp_primaries_desc_from_id(AVCOL_PRI_BT709);
    if (!own || !av_csp_luma_coeffs_from_avcsp(like->colorspace))
        return AVERROR(ENOSYS);
    /* Most of it is never touched, and the system only gives what is. */
    Glare *glare = calloc(1, sizeof *glare);
    if (!glare)
        return AVERROR(ENOMEM);
    *place = glare;
    glare->space = like->colorspace;
    glare->range = like->color_range;
    int is_pq = like->color_trc == AVCOL_TRC_SMPTE2084;
    /* What a film says about its brightness is often missing or wrong, and is measured anyway. */
    glare->map = (SwsColorMap){
        .src = {.prim = like->color_primaries,
                .trc = like->color_trc,
                .gamut = own->prim,
                .min_luma = {0, 1},
                .max_luma = {is_pq ? 10000 : 1000, 1},
                .frame_peak = {1000, 1},
                .frame_avg = {10, 1}},
        .dst = {.prim = AVCOL_PRI_BT709,
                .trc = AVCOL_TRC_BT709,
                .gamut = wanted->prim,
                .min_luma = {0, 1},
                .max_luma = {WHITE, 1},
                .frame_peak = {0, 1},
                .frame_avg = {0, 1}},
        .intent = SWS_INTENT_PERCEPTUAL,
    };
    int is_full = like->color_range == AVCOL_RANGE_JPEG;
    for (int step = 0; step < STEPS; step++) {
        float value = av_clipf(is_full ? step / 1023.f : (step - 64) / 876.f, 0, 1);
        glare->worth[step] = is_pq ? value : to_pq(from_hlg(value));
    }
    glare->count = avpriv_slicethread_create2(&glare->helpers, glare, help, NULL, threads);
    int error = FFMIN(glare->count, 0);
    if (error >= 0) {
        glare->notes = av_malloc_array(glare->count, sizeof *glare->notes);
        error = AVERROR(ENOMEM);
    }
    if (glare->notes)
        error = ff_sws_color_map_generate_dynamic(glare->to_ipt, glare->to_rgb, NODES, NODES, HUES,
                                                  &glare->map);
    if (error < 0)
        glare_close(place);
    return error;
}

void glare_forget(Glare *glare)
{
    if (glare)
        glare->has_seen = 0;
}

void glare_close(Glare **place)
{
    Glare *glare = *place;
    if (!glare)
        return;
    avpriv_slicethread_free(&glare->helpers);
    av_freep(&glare->notes);
    free(glare);
    *place = NULL;
}
