#include "chip.h"

#include <stdio.h>

int chip_fail(char *why, size_t room, const char *what, int status) {
    snprintf(why, room, "%s (%d)", what, status);
    /* Whoever asks only looks whether it is 0. */
    return status ? status : -1;
}

/* AV1 has 255 steps. These ones lose as much as those of H.264 and HEVC from 0 to 51. */
static const uint8_t STEPS[] = {
    1,   1,   1,   1,   1,   2,   3,   4,   6,   7,   9,   11,  13,  16,  18,  22,  25,  29,
    33,  38,  44,  50,  57,  65,  74,  84,  95,  101, 108, 116, 123, 130, 137, 143, 150, 156,
    163, 169, 176, 182, 188, 194, 201, 207, 213, 219, 225, 231, 237, 243, 249, 255,
};

uint32_t chip_step(int32_t format, uint32_t step) {
    uint32_t last = sizeof STEPS - 1;
    if (step > last) step = last;
    return format < 2 ? step : STEPS[step];
}
