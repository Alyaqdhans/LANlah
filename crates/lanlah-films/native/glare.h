/* Takes the glare out of films in HDR, so that every screen can show them. */
#ifndef LANLAH_GLARE_H
#define LANLAH_GLARE_H

#include <libavutil/frame.h>

typedef struct Glare Glare;

/* Whether the colours of a picture have to be turned at all. */
int glare_is_needed(const AVFrame *frame);
/* Gets ready for pictures with the colours of this one, unless that has happened already. */
int glare_prepare(Glare **glare, const AVFrame *like, int threads);
/* Paints a picture in the same size: the brightness, and after that blue and red next to each other.
 * It has ten bits, and its tints belong to squares of four pixels (yuv420p10 or p010). */
void glare_paint(Glare *glare, const AVFrame *from, uint8_t *const to[2], const int stride[2]);
/* The next picture belongs to another scene. */
void glare_forget(Glare *glare);
void glare_close(Glare **glare);

#endif
