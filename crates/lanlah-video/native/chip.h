/* Encoders of graphics cards, through the interface of whoever made the card.
 *
 * Nobody waits for anything that is not ready: one thread gives pictures, and another one takes
 * what comes out of them, in the same order. All functions return 0, or what went wrong as a number
 * of the maker. trouble() says it in words. */
#ifndef LANLAH_CHIP_H
#define LANLAH_CHIP_H

#include <stddef.h>
#include <stdint.h>

/* So many pictures can be inside at the same time. */
#define CHIP_PLACES 4

/* How an encoder should work. */
struct chip_wish {
    /* An ID3D11Device, which has to outlive the encoder. */
    void *device;
    /* 0 is H.264, 1 is HEVC and 2 is AV1. */
    int32_t format;
    /* The size that others see, and that of the textures, which can be a little larger. */
    uint32_t width, height;
    uint32_t room_width, room_height;
    /* Pictures per second. */
    uint32_t rate;
    /* Bits per second, and how many of them may be late. */
    uint32_t bits, buffer;
    /* The finest step that is worth anything. */
    uint32_t finest;
    /* How many pictures are kept at most for those who have missed something. */
    uint32_t kept;
    /* Whether nothing should build on every second picture, unless the chip can be told for every
     * single one. */
    int32_t has_spares;
    /* How much there is to do: 0 leaves time for everything that makes pictures look better, 1 only
     * for some of it, and 2 for next to nothing. */
    int32_t haste;
};

/* What a picture builds on, and whether it is kept. */
struct chip_order {
    uint64_t time;
    /* It builds on nothing, or nothing builds on it. */
    int32_t is_start, is_spare;
    /* It only builds on the picture that is kept at this place, or on whatever is best if that is
     * below 0. */
    int32_t from;
    /* It is kept at this place, unless that is below 0. */
    int32_t to;
};

/* What has come out. */
struct chip_picture {
    const uint8_t *data;
    size_t size;
    uint64_t time;
    int32_t is_start;
    /* How coarse it is on average, or 0 if nobody knows. */
    uint32_t step;
    /* Where it is really kept from now on, or below 0. */
    int32_t kept;
};

/* An encoder. Only the functions of its maker look into it. */
struct chip;

/* What every maker has to offer. */
struct chip_maker {
    /* Whether it hears for every single picture that nothing builds on it. */
    int32_t picks_spares;
    /* Opens an encoder. Writes down how many pictures it keeps at most. What went wrong is written
     * to `why`. */
    int (*open)(const struct chip_wish *wish, struct chip **made, uint32_t *kept, char *why,
                size_t room);
    /* Lets a texture (an ID3D11Texture2D in NV12) be the one of a place. It has to outlive the
     * encoder. */
    int (*furnish)(struct chip *chip, uint32_t place, void *texture);
    /* Encodes the texture of a place. That must have been given back. */
    int (*encode)(struct chip *chip, uint32_t place, const struct chip_order *order);
    /* Waits for what was given at a place. It is there until it is given back. */
    int (*take)(struct chip *chip, uint32_t place, struct chip_picture *picture);
    int (*give_back)(struct chip *chip, uint32_t place);
    /* Nothing may build on the picture any more that was taken at this time, unless the chip only
     * looks at the last one anyway. */
    int (*forget)(struct chip *chip, uint64_t time);
    /* Goes on with another number of bits. */
    int (*adapt)(struct chip *chip, uint32_t bits, uint32_t buffer);
    const char *(*trouble)(struct chip *chip);
    /* Nobody may be waiting for anything any more. */
    void (*close)(struct chip *chip);
};

extern const struct chip_maker chip_nvidia;
extern const struct chip_maker chip_amd;

/* Writes down what did not work, and returns the number of it. */
int chip_fail(char *why, size_t room, const char *what, int status);

#endif
