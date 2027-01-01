#include "chip.h"

#include <stdio.h>

int chip_fail(char *why, size_t room, const char *what, int status) {
    snprintf(why, room, "%s (%d)", what, status);
    /* Whoever asks only looks whether it is 0. */
    return status ? status : -1;
}
