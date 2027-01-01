/* Everything that LANlah asks of FFmpeg, and nothing else of it.
 *
 * Rust sees only what is in here, see `src/native.rs`. All of it is plain data, so nobody there has
 * to know how the structures of FFmpeg look, which is different for every version and every system.
 *
 * Times are in microseconds and begin with the film, whatever its file says. A function that can
 * fail returns less than 0 then.
 */
#ifndef LANLAH_FILM_H
#define LANLAH_FILM_H

#include <stdint.h>

/* No time at all. */
#define FILM_UNKNOWN INT64_MIN

/* How something has ended that did not work. */
enum {
    FILM_AGAIN = -1,       /* it needs something else first */
    FILM_OVER = -2,        /* there is nothing more */
    FILM_BROKEN = -3,      /* what is in the file makes no sense */
    FILM_UNSUPPORTED = -4, /* nobody here knows this */
    FILM_STOPPED = -5,     /* whoever reads the file has said so */
    FILM_NO_MEMORY = -6,
};

enum { FILM_OTHER = 0, FILM_PICTURES = 1, FILM_SOUND = 2, FILM_WORDS = 3 };

/* Where the bytes of a file come from. */
typedef struct FilmSource {
    void *owner;
    /* Returns how many bytes there were, 0 at the end, and less than 0 to stop everything. */
    int32_t (*read)(void *owner, uint64_t offset, uint8_t *into, int32_t size);
    uint64_t size;
} FilmSource;

/* Where the bytes of a part go. */
typedef struct FilmTarget {
    void *owner;
    int32_t (*write)(void *owner, uint64_t offset, const uint8_t *from, int32_t size);
} FilmTarget;

typedef struct Film Film;
typedef struct FilmPacket FilmPacket;

typedef struct FilmInfo {
    int64_t duration; /* or unknown */
    int64_t bits;     /* per second, or 0 */
    int32_t tracks;
    char container[32];
} FilmInfo;

typedef struct FilmTrack {
    int32_t kind;
    int32_t is_default;
    char codec[32];
    char language[16];
    char title[96];
    /* Pictures: their size in pixels, what shape a pixel has, by how many degrees they have to be
     * turned to the right, and how many there are in a second. */
    int32_t width, height;
    int32_t across, down;
    int32_t turn;
    int32_t rate, per;
    int32_t depth;
    int32_t is_bright; /* whether it is made for screens that are much brighter */
    /* Sound */
    int32_t channels;
    int32_t samples; /* per second */
} FilmTrack;

typedef struct FilmPacketInfo {
    int32_t track;
    int32_t is_key;
    int64_t time; /* or unknown */
    int64_t duration;
    const uint8_t *data;
    int32_t size;
} FilmPacketInfo;

typedef struct FilmPicture {
    int64_t time; /* or unknown */
    int64_t duration;
    int32_t width, height;
} FilmPicture;

/* A picture that somebody else has decoded. */
typedef struct FilmForeign {
    const uint8_t *plane[3];
    int32_t stride[3]; /* in bytes */
    int32_t width, height;
    int32_t depth; /* bits of every value, which takes two bytes if there are more than 8 */
    /* How many pixels share a colour: 0 if there are no colours, 1 for two by two pixels, 2 for two
     * of them next to each other, and 3 if every pixel has its own. */
    int32_t layout;
    /* What the numbers mean, as H.273 counts that, and whether all of them are used. */
    int32_t primaries, transfer, matrix, is_full;
} FilmForeign;

/* How a film is opened. */
typedef struct FilmWish {
    int32_t threads;
    int32_t adapter;  /* the graphics card, by its place among all of them, -1 for the usual one */
    int32_t has_help; /* whether a graphics card may decode */
    int32_t piece;    /* how many bytes are read at once */
} FilmWish;

/* A place where a film can begin. */
typedef struct FilmKey {
    int64_t time;
    uint64_t offset;
} FilmKey;

int32_t film_open(const FilmSource *source, const FilmWish *wish, Film **film);
void film_close(Film *film);
void film_info(Film *film, FilmInfo *info);
int32_t film_track(Film *film, int32_t track, FilmTrack *info);

/* Decides which track of each kind is decoded, or -1 for none. Returns less than 0 if nobody here
 * knows how to decode it. Its packets can be read nevertheless, because somebody else may know. */
int32_t film_choose(Film *film, int32_t kind, int32_t track);
/* Whether a graphics card decodes the pictures, and what it is called in FFmpeg. */
const char *film_helper(Film *film);
/* Whether a graphics card does not know this kind of pictures after all, which only turns out with the
 * first one of them. Then, the track has to be chosen once more, and no card is asked again. */
int32_t film_is_refused(const Film *film);

/* No picture is going to be painted in a larger size than this, until something else is said. */
void film_room(Film *film, int32_t width, int32_t height);

/* Goes to the last place at or before this time where pictures can begin. Some files say that this is
 * a little earlier than it is, and if this `is_key`, they are believed. That also takes back that
 * somebody has stopped the film. */
int32_t film_go(Film *film, int64_t time, int32_t is_key);
/* The next packet of a track that was chosen. */
int32_t film_read(Film *film, FilmPacket **packet, FilmPacketInfo *info);
void film_forget(FilmPacket *packet);

/* Hands a packet to the decoder for it, or nothing at the end. If it returns FILM_AGAIN, something
 * has to be taken out first. */
int32_t film_feed(Film *film, int32_t kind, const FilmPacket *packet);
/* Only decodes pictures that build on nothing, as fast as possible. */
void film_hurry(Film *film, int32_t is_hurried);

/* The next picture, which stays until the next call. */
int32_t film_picture(Film *film, FilmPicture *picture);
/* Takes a picture that somebody else has decoded, which has to stay where it is until it was
 * painted. */
int32_t film_adopt(Film *film, const FilmForeign *foreign);
/* Paints it in this size: the brightness of every pixel, and two values for the colour of every
 * square of four, like television in high definition. */
int32_t film_paint(Film *film, uint8_t *light, int32_t light_stride, uint8_t *colour,
                   int32_t colour_stride, int32_t width, int32_t height);
/* The next piece of sound: pairs of samples for the left and the right ear, 48000 per second. They
 * stay until the next call. */
int32_t film_sound(Film *film, const float **samples, int32_t *count, int64_t *time);

/* Places where the film can begin, as far as they are known. They can be a few pictures too early.
 * Returns how many there are. */
int32_t film_keys(Film *film, FilmKey *keys, int32_t room);

/* Copies everything between two times into a file of its own, without decoding anything. It begins
 * with the key at or before the first time, and is over with the last picture on which nothing
 * builds that is seen after the second one. `is_mkv` says which kind of file it becomes. */
int32_t film_cut(Film *film, const FilmTarget *target, int64_t from, int64_t to, int32_t is_mkv);

#endif
