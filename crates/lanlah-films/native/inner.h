/* What both files in C know about a film. */
#ifndef LANLAH_INNER_H
#define LANLAH_INNER_H

#include <libavcodec/avcodec.h>
#include <libavformat/avformat.h>
#include <libavutil/fifo.h>
#include <libswresample/swresample.h>
#include <libswscale/swscale.h>

#include "card.h"
#include "film.h"
#include "glare.h"

struct Film {
    FilmSource source;
    FilmWish wish;
    uint64_t at; /* where the next byte is read */
    int is_stopped;

    AVIOContext *io;
    AVFormatContext *file;
    int64_t begin; /* what the file calls the beginning */
    AVFifo *seen;  /* packets that were looked at, and are still to be read */
    int is_fresh;  /* whether nothing was read yet */
    int64_t first; /* when the picture is seen with which everything goes on */
    int64_t early; /* how much earlier than that the index says it is */

    /* By kind: the chosen track, or -1, and who decodes it. */
    int track[4];
    int takes_all_sound; /* whether every track with sound counts, and not only that one */
    AVCodecContext *decoder[4];
    AVBufferRef *device;
    enum AVPixelFormat helped; /* what the graphics card hands out */
    char helper[24];
    int is_proven;  /* whether it has decoded something already */
    int is_refused; /* whether it does not know this kind of pictures after all */
    Card *card;      /* brings its pictures into memory, if it can do that quickly */
    int ahead;       /* pictures that it may be working on while nobody has seen them */
    int room[2];     /* no picture is seen in a larger size than this */
    AVFrame *about;  /* what is known about the picture that it has brought */
    AVFrame *raw;     /* as the decoder has made it */
    AVFrame *picture; /* the same in memory */
    AVFrame *painted;
    AVFrame *sheet;  /* what it is painted on if its rows need a gap between them */
    AVFrame *bright; /* the same in HDR */
    Glare *glare;
    AVFrame *heard;
    struct SwsContext *painter;
    SwrContext *mixer;
    AVFrame *mixed;
    AVChannelLayout layout; /* what the mixer was made for */
    int format, rate;
    int64_t sound_time; /* when the next samples are heard, if nobody says so */
};

struct FilmPacket {
    AVPacket inner;
};

int film_problem(int error);
/* Whether packets of this track are wanted. */
int film_belongs(const Film *film, int track);
int64_t film_time(const Film *film, int64_t time, AVRational base);
/* The next packet of a track that was chosen. */
int film_next(Film *film, AVPacket *packet);

#endif
