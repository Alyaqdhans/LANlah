/* Cuts parts out of films without decoding anything, see film.h. */

#include <math.h>
#include <string.h>

#include <libavutil/mathematics.h>
#include <libavutil/mem.h>

#include "inner.h"

#define PIECE (256 * 1024)

static const AVRational MICROSECONDS = {1, AV_TIME_BASE};

/* The file that a part goes to. */
typedef struct Target {
    FilmTarget to;
    int64_t at, size;
    int is_stopped;
} Target;

static int write_some(void *owner, const uint8_t *from, int size)
{
    Target *target = owner;
    if (target->to.write(target->to.owner, (uint64_t)target->at, from, size) < 0) {
        target->is_stopped = 1;
        return AVERROR_EXIT;
    }
    target->at += size;
    target->size = FFMAX(target->size, target->at);
    return size;
}

static int64_t go_to(void *owner, int64_t offset, int whence)
{
    Target *target = owner;
    switch (whence & ~AVSEEK_FORCE) {
    case AVSEEK_SIZE:
        return target->size;
    case SEEK_CUR:
        offset += target->at;
        break;
    case SEEK_END:
        offset += target->size;
        break;
    case SEEK_SET:
        break;
    default:
        return AVERROR(EINVAL);
    }
    if (offset < 0)
        return AVERROR(EINVAL);
    target->at = offset;
    return offset;
}

/* Takes over everything that belongs to a track. */
static int add_track(AVFormatContext *part, const AVStream *from)
{
    AVStream *to = avformat_new_stream(part, NULL);
    if (!to)
        return AVERROR(ENOMEM);
    int error = avcodec_parameters_copy(to->codecpar, from->codecpar);
    if (error < 0)
        return error;
    /* Every kind of file has its own numbers for this. */
    unsigned tag = from->codecpar->codec_tag;
    const struct AVCodecTag *const *tags = part->oformat->codec_tag;
    if (tags && av_codec_get_id(tags, tag) != from->codecpar->codec_id)
        to->codecpar->codec_tag = 0;
    to->time_base = from->time_base;
    to->avg_frame_rate = from->avg_frame_rate;
    to->r_frame_rate = from->r_frame_rate;
    to->sample_aspect_ratio = from->sample_aspect_ratio;
    to->disposition = from->disposition;
    return av_dict_copy(&to->metadata, from->metadata, 0);
}

/* Whether this kind of file can hold everything that was chosen. */
static int fits(const Film *film, const AVOutputFormat *kind, int is_mkv)
{
    /* Matroska has a way to hold what nobody has thought of when it was made. */
    int strict = is_mkv ? FF_COMPLIANCE_UNOFFICIAL : FF_COMPLIANCE_NORMAL;
    for (int i = FILM_PICTURES; i <= FILM_SOUND; i++) {
        int track = film->track[i];
        if (track < 0)
            continue;
        enum AVCodecID codec = film->file->streams[track]->codecpar->codec_id;
        if (avformat_query_codec(kind, codec, strict) != 1)
            return 0;
    }
    return 1;
}

/* Some files only say when a picture is seen, and not when it has to be decoded. What FFmpeg makes
 * up for that is wrong for the first one if others are seen before it. */
static void order_packet(const AVStream *from, AVPacket *packet, int64_t *last)
{
    int is_guess = packet->dts != AV_NOPTS_VALUE && packet->dts == packet->pts;
    if (*last == AV_NOPTS_VALUE && is_guess)
        packet->dts -= from->codecpar->video_delay * FFMAX(packet->duration, 0);
    if (*last != AV_NOPTS_VALUE && packet->dts != AV_NOPTS_VALUE)
        packet->dts = FFMAX(packet->dts, *last + 1);
    if (packet->pts != AV_NOPTS_VALUE)
        packet->dts = FFMIN(packet->dts, packet->pts);
    *last = packet->dts;
}

static int copy_packets(Film *film, AVFormatContext *part, const int *places, int64_t from,
                        int64_t to)
{
    AVPacket *packet = av_packet_alloc();
    if (!packet)
        return AVERROR(ENOMEM);
    /* Whether a track has come to its end, by kind. */
    int is_over[4] = {1, 1, 1, 1};
    for (int kind = FILM_PICTURES; kind <= FILM_SOUND; kind++)
        is_over[kind] = film->track[kind] < 0;
    int error = 0;
    int has_begun = film->track[FILM_PICTURES] < 0;
    int64_t last = AV_NOPTS_VALUE;
    while (!(is_over[FILM_PICTURES] && is_over[FILM_SOUND])) {
        error = film_next(film, packet);
        if (error < 0) {
            if (error == AVERROR_EOF)
                error = 0;
            break;
        }
        int track = packet->stream_index;
        int kind = track == film->track[FILM_PICTURES] ? FILM_PICTURES : FILM_SOUND;
        if (is_over[kind]) {
            av_packet_unref(packet);
            continue;
        }
        AVRational base = film->file->streams[track]->time_base;
        int64_t shown = packet->pts != AV_NOPTS_VALUE ? packet->pts : packet->dts;
        int64_t time = film_time(film, shown, base);
        int is_wanted = time != FILM_UNKNOWN && time < to;
        if (kind == FILM_PICTURES) {
            /* The first one builds on nothing. Whatever is shown before that builds on something
             * that is not there. */
            if (!has_begun)
                has_begun = !!(packet->flags & AV_PKT_FLAG_KEY) && time >= from;
            is_wanted = is_wanted && has_begun && time >= from;
            /* Whatever comes after this one may build on it, and nobody should get what is not
             * shown to them. So the part may end two or three pictures early. */
            if (time != FILM_UNKNOWN && time >= to)
                is_over[kind] = 1;
        } else {
            /* A piece that is heard across the cut belongs to the part. */
            int64_t length = av_rescale_q(FFMAX(packet->duration, 0), base, MICROSECONDS);
            is_wanted = is_wanted && time + length > from;
            if (time != FILM_UNKNOWN && time >= to)
                is_over[kind] = 1;
        }
        if (!is_wanted) {
            av_packet_unref(packet);
            continue;
        }
        AVStream *target = part->streams[places[kind]];
        /* Some files only count whole pieces of sound, and that is too rough for a difference. */
        av_packet_rescale_ts(packet, base, target->time_base);
        int64_t shift = av_rescale_q(from + film->begin, MICROSECONDS, target->time_base);
        if (packet->pts != AV_NOPTS_VALUE)
            packet->pts -= shift;
        if (packet->dts != AV_NOPTS_VALUE)
            packet->dts -= shift;
        if (kind == FILM_PICTURES)
            order_packet(film->file->streams[track], packet, &last);
        packet->stream_index = target->index;
        packet->pos = -1;
        /* This also lets go of the packet. */
        error = av_interleaved_write_frame(part, packet);
        if (error < 0)
            break;
    }
    av_packet_free(&packet);
    return error;
}

/* How many pieces of a track there are between two times, or -1 if its index does not know. */
static int64_t pieces_between(const Film *film, AVStream *stream, int64_t from, int64_t to)
{
    int count = avformat_index_get_entries_count(stream);
    if (stream->nb_frames <= 0 || count < stream->nb_frames)
        return -1;
    int64_t first = av_rescale_q(from + film->begin, MICROSECONDS, stream->time_base);
    int64_t last = av_rescale_q(to + film->begin, MICROSECONDS, stream->time_base);
    int begin = av_index_search_timestamp(stream, first, AVSEEK_FLAG_ANY | AVSEEK_FLAG_BACKWARD);
    int end = av_index_search_timestamp(stream, last, AVSEEK_FLAG_ANY);
    return (end < 0 ? count : end) - FFMAX(begin, 0) + 1;
}

/* How much room the index of a part needs in front of it, in bytes. */
static int64_t room_for_index(const Film *film, int64_t from, int64_t to, int is_mkv)
{
    double seconds = (to - from) / (double)AV_TIME_BASE;
    if (is_mkv)
        return (int64_t)(seconds * 64) + 8192;
    double samples = 0;
    int64_t setup = 0;
    for (int kind = FILM_PICTURES; kind <= FILM_SOUND; kind++) {
        if (film->track[kind] < 0)
            continue;
        AVStream *stream = film->file->streams[film->track[kind]];
        setup += stream->codecpar->extradata_size;
        int64_t pieces = pieces_between(film, stream, from, to);
        if (pieces >= 0) {
            samples += pieces + 60;
            continue;
        }
        double rate = av_q2d(stream->avg_frame_rate);
        if (kind == FILM_SOUND)
            rate = stream->codecpar->sample_rate / (double)FFMAX(stream->codecpar->frame_size, 480);
        samples += seconds * FFMAX(isfinite(rate) ? rate : 0, 120) + 240;
    }
    return (int64_t)(samples * 24 + seconds * 400) + 2 * setup + 8192;
}

int32_t film_cut(Film *film, const FilmTarget *target, int64_t from, int64_t to, int32_t is_mkv)
{
    Target out = {.to = *target};
    AVFormatContext *part = NULL;
    AVIOContext *io = NULL;
    AVDictionary *wishes = NULL;
    const AVOutputFormat *kind = av_guess_format(is_mkv ? "matroska" : "mp4", NULL, NULL);
    if (!kind || !fits(film, kind, is_mkv))
        return FILM_UNSUPPORTED;
    int error = film_go(film, from, 1);
    if (error < 0)
        return error;
    /* What the index says about that can be a little early. */
    if (film->track[FILM_PICTURES] >= 0 && film->first != FILM_UNKNOWN)
        from = film->first;
    if (to <= from)
        return FILM_OVER;
    error = avformat_alloc_output_context2(&part, kind, NULL, NULL);
    if (error < 0)
        return film_problem(error);

    int places[4] = {-1, -1, -1, -1};
    for (int i = FILM_PICTURES; i <= FILM_SOUND; i++) {
        if (film->track[i] < 0)
            continue;
        places[i] = (int)part->nb_streams;
        error = add_track(part, film->file->streams[film->track[i]]);
        if (error < 0)
            goto end;
    }
    error = AVERROR(ENOMEM);
    uint8_t *room = av_malloc(PIECE);
    if (!room)
        goto end;
    io = avio_alloc_context(room, PIECE, 1, &out, NULL, write_some, go_to);
    if (!io) {
        av_free(room);
        goto end;
    }
    part->pb = io;
    part->flags |= AVFMT_FLAG_CUSTOM_IO;
    part->avoid_negative_ts = AVFMT_AVOID_NEG_TS_MAKE_ZERO;
    /* Nobody has to know with what and when. */
    part->flags |= AVFMT_FLAG_BITEXACT;
    /* The index has to be in front, so that others can begin to watch at once. What is left of the
     * room for it stays empty. */
    int64_t index = FFMIN(room_for_index(film, from, to, is_mkv), INT32_MAX);
    av_dict_set_int(&wishes, is_mkv ? "reserve_index_space" : "moov_size", index, 0);
    part->max_chunk_duration = AV_TIME_BASE / 4;
    error = avformat_write_header(part, &wishes);
    if (error < 0)
        goto end;
    error = copy_packets(film, part, places, from, to);
    if (error >= 0)
        error = av_write_trailer(part);
    avio_flush(io);

end:
    av_dict_free(&wishes);
    if (io)
        av_freep(&io->buffer);
    avio_context_free(&io);
    avformat_free_context(part);
    if (out.is_stopped || film->is_stopped)
        return FILM_STOPPED;
    return error < 0 ? film_problem(error) : 0;
}
