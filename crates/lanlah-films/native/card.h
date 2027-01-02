/* Brings pictures from a graphics card into memory. */

#ifndef LANLAH_CARD_H
#define LANLAH_CARD_H

#include <libavutil/buffer.h>
#include <libavutil/frame.h>

/* Reading a large picture takes a card longer than decoding it, and nobody has to look at more
 * pixels than their window has. So the card makes it smaller first, and is already busy with the
 * next ones while somebody waits for the first. This only exists for Direct3D 11. Everywhere else,
 * there is no such card, and FFmpeg copies pictures as they are. */
typedef struct Card Card;

Card *card_open(AVBufferRef *device);
void card_close(Card **card);
/* Takes over a picture that is going to be seen in this size, or a smaller one. */
int card_take(Card *card, const AVFrame *frame, int width, int height);
/* How many pictures are on their way. */
int card_waiting(const Card *card);
/* Waits for the first one of them. `about` says how large it was and everything else. */
int card_give(Card *card, AVFrame *into, AVFrame *about);
/* Nobody needs them any more. */
void card_forget(Card *card);

#endif
