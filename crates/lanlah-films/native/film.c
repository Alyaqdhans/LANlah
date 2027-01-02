/* Opens, decodes and paints films with FFmpeg, see film.h. */

#include <math.h>
#include <stdio.h>
#include <string.h>

#include <libavutil/avstring.h>
#include <libavutil/channel_layout.h>
#include <libavutil/display.h>
#include <libavutil/fifo.h>
#include <libavutil/hwcontext.h>
#include <libavutil/imgutils.h>
#include <libavutil/mathematics.h>
#include <libavutil/mem.h>
#include <libavutil/opt.h>
#include <libavutil/pixdesc.h>

#include "inner.h"

/* How much of a file is looked at to find out what it is. */
#define PROBE (2 * 1024 * 1024)
#define PROBE_TIME (2 * AV_TIME_BASE)
/* Nobody has more of these, and nobody may ask for more memory than that. */
#define MOST_TRACKS 64
#define MOST_PIXELS (16384LL * 8704)
/* Sound comes out like this, whatever it was before. */
#define RATE 48000
/* Nobody looks further than that for the next picture that builds on nothing. */
#define MOST_SEEN 20000

static const AVRational MICROSECONDS = {1, AV_TIME_BASE};

int film_problem(int error)
{
    switch (error) {
    case AVERROR(EAGAIN):
        return FILM_AGAIN;
    case AVERROR_EOF:
        return FILM_OVER;
    case AVERROR_EXIT:
        return FILM_STOPPED;
    case AVERROR(ENOMEM):
        return FILM_NO_MEMORY;
    case AVERROR(ENOSYS):
    case AVERROR_DECODER_NOT_FOUND:
    case AVERROR_DEMUXER_NOT_FOUND:
    case AVERROR_MUXER_NOT_FOUND:
    case AVERROR_PATCHWELCOME:
        return FILM_UNSUPPORTED;
    default:
        return error < 0 ? FILM_BROKEN : error;
    }
}

int64_t film_time(const Film *film, int64_t time, AVRational base)
{
    if (time == AV_NOPTS_VALUE)
        return FILM_UNKNOWN;
    return av_rescale_q(time, base, MICROSECONDS) - film->begin;
}

/* What FFmpeg has to say goes nowhere: it is about the file of somebody, and there is a lot of it. */
static void say_nothing(void *who, int level, const char *format, va_list words)
{
    (void)who, (void)level, (void)format, (void)words;
}

/* --- Reading ------------------------------------------------------------------------------- */

static int read_some(void *owner, uint8_t *into, int size)
{
    Film *film = owner;
    if (film->is_stopped)
        return AVERROR_EXIT;
    int32_t count = film->source.read(film->source.owner, film->at, into, size);
    if (count < 0) {
        film->is_stopped = 1;
        return AVERROR_EXIT;
    }
    if (count == 0)
        return AVERROR_EOF;
    film->at += (uint64_t)count;
    return count;
}

static int64_t go_to(void *owner, int64_t offset, int whence)
{
    Film *film = owner;
    int64_t size = (int64_t)film->source.size;
    switch (whence & ~AVSEEK_FORCE) {
    case AVSEEK_SIZE:
        return size;
    case SEEK_CUR:
        offset += (int64_t)film->at;
        break;
    case SEEK_END:
        offset += size;
        break;
    case SEEK_SET:
        break;
    default:
        return AVERROR(EINVAL);
    }
    if (offset < 0)
        return AVERROR(EINVAL);
    film->at = (uint64_t)offset;
    return offset;
}

static int wants_to_stop(void *owner)
{
    return ((Film *)owner)->is_stopped;
}

int32_t film_open(const FilmSource *source, const FilmWish *wish, Film **out)
{
    *out = NULL;
    av_log_set_callback(say_nothing);
    Film *film = av_mallocz(sizeof *film);
    if (!film)
        return FILM_NO_MEMORY;
    film->source = *source;
    film->wish = *wish;
    for (int kind = 0; kind < 4; kind++)
        film->track[kind] = -1;
    film->helped = AV_PIX_FMT_NONE;
    film->sound_time = FILM_UNKNOWN;

    int error = AVERROR(ENOMEM);
    film->raw = av_frame_alloc();
    film->picture = av_frame_alloc();
    film->painted = av_frame_alloc();
    film->sheet = av_frame_alloc();
    film->bright = av_frame_alloc();
    film->heard = av_frame_alloc();
    film->mixed = av_frame_alloc();
    film->about = av_frame_alloc();
    film->room[0] = film->room[1] = INT_MAX;
    film->file = avformat_alloc_context();
    film->seen = av_fifo_alloc2(64, sizeof(AVPacket *), AV_FIFO_FLAG_AUTO_GROW);
    int piece = av_clip(wish->piece, 4096, 1 << 24);
    uint8_t *room = av_malloc(piece);
    if (room) {
        film->io = avio_alloc_context(room, piece, 0, film, read_some, NULL, go_to);
        if (!film->io)
            av_free(room);
    }
    if (!film->raw || !film->picture || !film->painted || !film->sheet || !film->bright ||
        !film->heard || !film->mixed || !film->file || !film->seen || !film->io)
        goto fail;
    film->file->pb = film->io;
    film->file->flags |= AVFMT_FLAG_CUSTOM_IO | AVFMT_FLAG_GENPTS;
    film->file->interrupt_callback = (AVIOInterruptCB){wants_to_stop, film};
    film->file->probesize = PROBE;
    film->file->max_analyze_duration = PROBE_TIME;
    film->file->max_streams = MOST_TRACKS;
    /* If this fails, the file is gone already. */
    error = avformat_open_input(&film->file, "", NULL, NULL);
    if (error < 0)
        goto fail;
    for (unsigned i = 0; i < film->file->nb_streams; i++)
        film->file->streams[i]->discard = AVDISCARD_DEFAULT;
    error = avformat_find_stream_info(film->file, NULL);
    if (error < 0)
        goto fail;
    if (film->file->start_time != AV_NOPTS_VALUE)
        film->begin = film->file->start_time;
    for (unsigned i = 0; i < film->file->nb_streams; i++)
        film->file->streams[i]->discard = AVDISCARD_ALL;
    film->is_fresh = 1;
    *out = film;
    return 0;

fail:
    error = film->is_stopped ? FILM_STOPPED : film_problem(error);
    film_close(film);
    return error == FILM_AGAIN ? FILM_BROKEN : error;
}

/* Lets go of the packets that were looked at. */
static void forget_seen(Film *film)
{
    AVPacket *packet;
    while (film->seen && av_fifo_read(film->seen, &packet, 1) >= 0)
        av_packet_free(&packet);
}

void film_room(Film *film, int32_t width, int32_t height)
{
    film->room[0] = FFMAX(width, 2);
    film->room[1] = FFMAX(height, 2);
}

void film_close(Film *film)
{
    if (!film)
        return;
    forget_seen(film);
    av_fifo_freep2(&film->seen);
    for (int kind = 0; kind < 4; kind++)
        avcodec_free_context(&film->decoder[kind]);
    card_close(&film->card);
    av_buffer_unref(&film->device);
    avformat_close_input(&film->file);
    if (film->io)
        av_freep(&film->io->buffer);
    avio_context_free(&film->io);
    av_frame_free(&film->raw);
    av_frame_free(&film->picture);
    av_frame_free(&film->painted);
    av_frame_free(&film->sheet);
    av_frame_free(&film->bright);
    glare_close(&film->glare);
    av_frame_free(&film->heard);
    av_frame_free(&film->mixed);
    av_frame_free(&film->about);
    sws_free_context(&film->painter);
    swr_free(&film->mixer);
    av_channel_layout_uninit(&film->layout);
    av_free(film);
}

/* --- What is in it -------------------------------------------------------------------------- */

static int kind_of(const AVStream *stream)
{
    /* The picture on the box of a song is no film. */
    if (stream->disposition & AV_DISPOSITION_ATTACHED_PIC)
        return FILM_OTHER;
    switch (stream->codecpar->codec_type) {
    case AVMEDIA_TYPE_VIDEO:
        return FILM_PICTURES;
    case AVMEDIA_TYPE_AUDIO:
        return FILM_SOUND;
    case AVMEDIA_TYPE_SUBTITLE:
        return FILM_WORDS;
    default:
        return FILM_OTHER;
    }
}

static void copy_word(char *to, size_t room, const AVDictionary *words, const char *name)
{
    const AVDictionaryEntry *entry = av_dict_get(words, name, NULL, 0);
    av_strlcpy(to, entry ? entry->value : "", room);
}

void film_info(Film *film, FilmInfo *info)
{
    memset(info, 0, sizeof *info);
    int64_t duration = film->file->duration;
    info->duration = duration == AV_NOPTS_VALUE || duration <= 0 ? FILM_UNKNOWN : duration;
    info->bits = FFMAX(film->file->bit_rate, 0);
    info->tracks = (int32_t)film->file->nb_streams;
    av_strlcpy(info->container, film->file->iformat->name, sizeof info->container);
}

/* By how many degrees pictures have to be turned to the right. */
static int turn_of(const AVCodecParameters *about)
{
    const AVPacketSideData *side = av_packet_side_data_get(
        about->coded_side_data, about->nb_coded_side_data, AV_PKT_DATA_DISPLAYMATRIX);
    if (!side || side->size < 9 * sizeof(int32_t))
        return 0;
    double left = av_display_rotation_get((const int32_t *)side->data);
    if (isnan(left))
        return 0;
    int quarters = (int)lrint(-left / 90.0);
    return ((quarters % 4 + 4) % 4) * 90;
}

int32_t film_track(Film *film, int32_t track, FilmTrack *info)
{
    memset(info, 0, sizeof *info);
    if (track < 0 || (unsigned)track >= film->file->nb_streams)
        return FILM_OVER;
    AVStream *stream = film->file->streams[track];
    const AVCodecParameters *about = stream->codecpar;
    info->kind = kind_of(stream);
    info->is_default = !!(stream->disposition & AV_DISPOSITION_DEFAULT);
    av_strlcpy(info->codec, avcodec_get_name(about->codec_id), sizeof info->codec);
    copy_word(info->language, sizeof info->language, stream->metadata, "language");
    copy_word(info->title, sizeof info->title, stream->metadata, "title");
    info->width = about->width;
    info->height = about->height;
    AVRational shape = av_guess_sample_aspect_ratio(film->file, stream, NULL);
    info->across = shape.num > 0 && shape.den > 0 ? shape.num : 1;
    info->down = shape.num > 0 && shape.den > 0 ? shape.den : 1;
    info->turn = turn_of(about);
    AVRational rate = av_guess_frame_rate(film->file, stream, NULL);
    info->rate = rate.num > 0 && rate.den > 0 ? rate.num : 0;
    info->per = rate.num > 0 && rate.den > 0 ? rate.den : 1;
    const AVPixFmtDescriptor *format = av_pix_fmt_desc_get(about->format);
    info->depth = about->codec_type == AVMEDIA_TYPE_VIDEO && format ? format->comp[0].depth : 8;
    info->is_bright = about->color_trc == AVCOL_TRC_SMPTE2084 ||
                      about->color_trc == AVCOL_TRC_ARIB_STD_B67;
    info->channels = about->ch_layout.nb_channels;
    info->samples = about->sample_rate;
    return 0;
}

/* When the picture can be seen with an entry of the index, as far as that says so. */
static int64_t indexed_time(const Film *film, AVStream *stream, int place)
{
    const AVIndexEntry *entry = avformat_index_get_entry(stream, place);
    int64_t time = film_time(film, entry->timestamp, stream->time_base);
    return time == FILM_UNKNOWN ? time : time + film->early;
}

int32_t film_keys(Film *film, FilmKey *keys, int32_t room)
{
    int track = film->track[FILM_PICTURES];
    if (track < 0)
        return 0;
    AVStream *stream = film->file->streams[track];
    int count = avformat_index_get_entries_count(stream);
    int32_t found = 0;
    for (int i = 0; i < count; i++) {
        const AVIndexEntry *entry = avformat_index_get_entry(stream, i);
        if (!(entry->flags & AVINDEX_KEYFRAME) || entry->timestamp == AV_NOPTS_VALUE)
            continue;
        if (found < room) {
            keys[found].time = FFMAX(indexed_time(film, stream, i), 0);
            keys[found].offset = (uint64_t)FFMAX(entry->pos, 0);
        }
        found++;
    }
    return found;
}

/* --- Decoders ------------------------------------------------------------------------------- */

static enum AVPixelFormat pick_format(AVCodecContext *decoder, const enum AVPixelFormat *offers)
{
    Film *film = decoder->opaque;
    for (const enum AVPixelFormat *offer = offers; *offer != AV_PIX_FMT_NONE; offer++)
        if (*offer == film->helped)
            return *offer;
    /* The card does not know this kind after all, so the processor does it. */
    film->is_refused = film->helped != AV_PIX_FMT_NONE;
    for (const enum AVPixelFormat *offer = offers; *offer != AV_PIX_FMT_NONE; offer++)
        if (!(av_pix_fmt_desc_get(*offer)->flags & AV_PIX_FMT_FLAG_HWACCEL))
            return *offer;
    return AV_PIX_FMT_NONE;
}

/* Finds a graphics card that can help a decoder. */
static void find_help(Film *film, AVCodecContext *decoder, const AVCodec *codec)
{
#ifdef __APPLE__
    /* A Mac takes two seconds until it begins with this one, and the processor is fast enough. */
    if (codec->id == AV_CODEC_ID_VP9)
        return;
#endif
    for (int i = 0;; i++) {
        const AVCodecHWConfig *way = avcodec_get_hw_config(codec, i);
        if (!way)
            return;
        if (!(way->methods & AV_CODEC_HW_CONFIG_METHOD_HW_DEVICE_CTX))
            continue;
        char place[16];
        snprintf(place, sizeof place, "%d", film->wish.adapter);
        /* A Mac chooses by itself. */
        int is_chosen =
            film->wish.adapter >= 0 && way->device_type != AV_HWDEVICE_TYPE_VIDEOTOOLBOX;
        const char *which = is_chosen ? place : NULL;
        if (!film->device &&
            av_hwdevice_ctx_create(&film->device, way->device_type, which, NULL, 0) < 0)
            continue;
        decoder->hw_device_ctx = av_buffer_ref(film->device);
        if (!decoder->hw_device_ctx)
            return;
        film->helped = way->pix_fmt;
        av_strlcpy(film->helper, av_hwdevice_get_type_name(way->device_type),
                   sizeof film->helper);
        return;
    }
}

static int start_decoder(Film *film, int kind, int track, int has_help)
{
    AVStream *stream = film->file->streams[track];
    const AVCodec *codec = NULL;
    void *place = NULL;
    /* The one for AV1 can only tell a graphics card what to do. */
    while ((codec = av_codec_iterate(&place)))
        if (codec->id == stream->codecpar->codec_id && av_codec_is_decoder(codec))
            break;
    if (!codec)
        return AVERROR_DECODER_NOT_FOUND;
    AVCodecContext *decoder = avcodec_alloc_context3(codec);
    if (!decoder)
        return AVERROR(ENOMEM);
    film->decoder[kind] = decoder;
    int error = avcodec_parameters_to_context(decoder, stream->codecpar);
    if (error < 0)
        return error;
    decoder->pkt_timebase = stream->time_base;
    decoder->max_pixels = MOST_PIXELS;
    decoder->opaque = film;
    /* What is damaged is better than nothing. */
    decoder->err_recognition = 0;
    decoder->thread_count = kind == FILM_PICTURES ? film->wish.threads : 1;
    decoder->thread_type = FF_THREAD_FRAME | FF_THREAD_SLICE;
    if (kind == FILM_PICTURES) {
        film->helped = AV_PIX_FMT_NONE;
        film->helper[0] = '\0';
        film->is_proven = film->is_refused = 0;
        film->ahead = 0;
        card_close(&film->card);
        decoder->get_format = pick_format;
        if (has_help)
            find_help(film, decoder, codec);
        if (film->helped != AV_PIX_FMT_NONE) {
            /* The card has its own, and every one of ours would only wait for it. */
            decoder->thread_count = 1;
            decoder->extra_hw_frames = 4;
            film->card = card_open(film->device);
        } else if (codec->id == AV_CODEC_ID_AV1) {
            return AVERROR_DECODER_NOT_FOUND;
        }
    }
    return avcodec_open2(decoder, codec, NULL);
}

int32_t film_choose(Film *film, int32_t kind, int32_t track)
{
    if (kind != FILM_PICTURES && kind != FILM_SOUND)
        return FILM_UNSUPPORTED;
    avcodec_free_context(&film->decoder[kind]);
    if (film->track[kind] >= 0)
        film->file->streams[film->track[kind]]->discard = AVDISCARD_ALL;
    film->track[kind] = -1;
    if (track < 0)
        return 0;
    if ((unsigned)track >= film->file->nb_streams)
        return FILM_OVER;
    film->track[kind] = track;
    film->file->streams[track]->discard = AVDISCARD_DEFAULT;
    int error = -1;
    if (kind == FILM_PICTURES && film->wish.has_help)
        error = start_decoder(film, kind, track, 1);
    if (error < 0) {
        avcodec_free_context(&film->decoder[kind]);
        error = start_decoder(film, kind, track, 0);
    }
    if (error < 0) {
        /* Its packets can still be read, because somebody else may know it. */
        avcodec_free_context(&film->decoder[kind]);
        return film_problem(error);
    }
    return 0;
}

const char *film_helper(Film *film)
{
    return film->helper;
}

int32_t film_is_refused(const Film *film)
{
    return film->is_refused;
}

int film_belongs(const Film *film, int track)
{
    if (track == film->track[FILM_PICTURES] || track == film->track[FILM_SOUND])
        return 1;
    return film->takes_all_sound && kind_of(film->file->streams[track]) == FILM_SOUND;
}

/* The next packet of a track that was chosen, as it comes out of the file. */
static int read_chosen(Film *film, AVPacket *packet)
{
    for (;;) {
        int error = av_read_frame(film->file, packet);
        if (error < 0)
            return film->is_stopped ? AVERROR_EXIT : error;
        if (film_belongs(film, packet->stream_index))
            return 0;
        av_packet_unref(packet);
    }
}

int film_next(Film *film, AVPacket *packet)
{
    AVPacket *seen;
    if (av_fifo_read(film->seen, &seen, 1) < 0)
        return read_chosen(film, packet);
    av_packet_move_ref(packet, seen);
    av_packet_free(&seen);
    return 0;
}

/* Lets go of everything that was looked at and is over before this time. */
static void forget_before(Film *film, int64_t time)
{
    int track = film->track[FILM_PICTURES];
    for (size_t left = av_fifo_can_read(film->seen); left; left--) {
        AVPacket *packet;
        if (av_fifo_read(film->seen, &packet, 1) < 0)
            return;
        AVRational base = film->file->streams[packet->stream_index]->time_base;
        int64_t end = film_time(film, packet->pts, base);
        if (end != FILM_UNKNOWN)
            end += av_rescale_q(FFMAX(packet->duration, 0), base, MICROSECONDS);
        /* There is room for it, because it has just been in there. */
        if (packet->stream_index == track || (end != FILM_UNKNOWN && end <= time) ||
            av_fifo_write(film->seen, &packet, 1) < 0)
            av_packet_free(&packet);
    }
}

/* Some files only say in their index when a picture has to be decoded, and not when it is seen. */
static void compare_index(Film *film, const AVPacket *packet)
{
    AVStream *stream = film->file->streams[packet->stream_index];
    if (packet->pts == AV_NOPTS_VALUE || packet->dts == AV_NOPTS_VALUE)
        return;
    int place = av_index_search_timestamp(stream, packet->pts, AVSEEK_FLAG_BACKWARD);
    const AVIndexEntry *entry = place < 0 ? NULL : avformat_index_get_entry(stream, place);
    if (entry && entry->timestamp == packet->pts)
        film->early = 0;
    else if (entry && entry->timestamp == packet->dts)
        film->early = av_rescale_q(packet->pts - packet->dts, stream->time_base, MICROSECONDS);
}

/* The last moment before the next key after `time`, as far as the index knows them. Whoever goes
 * there gets to the key before it, even if that is seen a few pictures later than the index says. */
static int64_t end_of_key(const Film *film, int64_t time)
{
    AVStream *stream = film->file->streams[film->track[FILM_PICTURES]];
    int count = avformat_index_get_entries_count(stream);
    int low = 0, high = count;
    while (low < high) {
        int middle = low + (high - low) / 2;
        if (indexed_time(film, stream, middle) > time)
            high = middle;
        else
            low = middle + 1;
    }
    int before = low - 1;
    while (before >= 0 && !(avformat_index_get_entry(stream, before)->flags & AVINDEX_KEYFRAME))
        before--;
    if (before < 0)
        return time;
    for (; low < count; low++)
        if (avformat_index_get_entry(stream, low)->flags & AVINDEX_KEYFRAME)
            return FFMAX(time, indexed_time(film, stream, low) - 1);
    return FFMAX(time, indexed_time(film, stream, before) + AV_TIME_BASE / 3);
}

/* Looks at what comes until there is a picture that builds on nothing and is not seen after `time`.
 * Pictures before that are of no use to anybody. If this `is_far` ahead, it is the last one of them
 * that counts. If this `is_last`, any will do. Returns whether there is one. */
static int look_ahead(Film *film, int64_t time, int is_last, int is_far)
{
    int track = film->track[FILM_PICTURES];
    AVRational base = film->file->streams[track]->time_base;
    int found = 0;
    for (int count = 0; count < MOST_SEEN; count++) {
        AVPacket *packet = av_packet_alloc();
        if (!packet)
            return AVERROR(ENOMEM);
        int error = read_chosen(film, packet);
        if (error < 0) {
            av_packet_free(&packet);
            return error == AVERROR_EOF ? found : error;
        }
        int is_over = 0;
        if (packet->stream_index == track) {
            int64_t shown = packet->pts != AV_NOPTS_VALUE ? packet->pts : packet->dts;
            int64_t decoded = packet->dts != AV_NOPTS_VALUE ? packet->dts : packet->pts;
            shown = film_time(film, shown, base);
            decoded = film_time(film, decoded, base);
            int is_early = shown == FILM_UNKNOWN || shown <= time;
            if ((packet->flags & AV_PKT_FLAG_KEY) && (is_early || (is_last && !found))) {
                compare_index(film, packet);
                if (shown != FILM_UNKNOWN)
                    forget_before(film, shown);
                film->first = shown;
                found = 1;
                is_over = !is_far || !is_early || shown == FILM_UNKNOWN;
            } else if (!found) {
                is_over = !is_last && decoded != FILM_UNKNOWN && decoded > time;
                av_packet_free(&packet);
            } else {
                is_over = decoded != FILM_UNKNOWN && decoded > time;
            }
        }
        if (packet && av_fifo_write(film->seen, &packet, 1) < 0) {
            av_packet_free(&packet);
            return AVERROR(ENOMEM);
        }
        if (is_over)
            return found;
    }
    return found;
}

/* Whether this kind of file has no index, and is only read from one end to the other. */
static int is_stream(const Film *film)
{
    const char *name = film->file->iformat->name;
    return !strcmp(name, "mpegts") || !strcmp(name, "mpeg");
}

/* Goes to a place in the file. The beginning is found by itself, because some files do not say when
 * they begin. */
static int jump(Film *film, int track, int64_t time, int is_beginning)
{
    forget_seen(film);
    film->io->error = 0;
    film->io->eof_reached = 0;
    if (is_beginning && is_stream(film))
        return avformat_seek_file(film->file, -1, INT64_MIN, 0, 0, AVSEEK_FLAG_BYTE);
    AVRational base = film->file->streams[track]->time_base;
    int64_t wanted = av_rescale_q_rnd(FFMAX(time, 0) + film->begin, MICROSECONDS, base,
                                      AV_ROUND_DOWN | AV_ROUND_PASS_MINMAX);
    int error = avformat_seek_file(film->file, track, INT64_MIN, wanted, wanted, 0);
    if (error < 0 && !film->is_stopped) {
        /* There may be nothing before it. */
        error = avformat_seek_file(film->file, track, INT64_MIN, wanted, INT64_MAX, 0);
    }
    return error;
}

/* Lets the graphics card decode the first picture from here on, to see whether it can. */
static void prove_help(Film *film)
{
    AVCodecContext *decoder = film->decoder[FILM_PICTURES];
    if (!decoder || film->helped == AV_PIX_FMT_NONE || film->is_proven)
        return;
    AVPacket *packet = NULL;
    for (size_t i = 0; i < av_fifo_can_read(film->seen); i++) {
        if (av_fifo_peek(film->seen, &packet, 1, i) < 0)
            return;
        if (packet->stream_index == film->track[FILM_PICTURES])
            break;
        packet = NULL;
    }
    AVPacket *copy = packet ? av_packet_clone(packet) : NULL;
    if (!copy)
        return;
    int error = avcodec_send_packet(decoder, copy);
    av_packet_free(&copy);
    avcodec_flush_buffers(decoder);
    film->is_proven = 1;
    /* What is damaged would be so for everybody, and the next picture may be fine. */
    if (error < 0 && error != AVERROR(EAGAIN) && error != AVERROR_INVALIDDATA)
        film->is_refused = 1;
    if (film->is_refused)
        film->wish.has_help = 0;
}

int32_t film_go(Film *film, int64_t time, int32_t is_key)
{
    /* Files without an index only know roughly where something is. If there is nothing to begin with
     * before the picture that is wanted, it is so many seconds further ahead. */
    static const int back[] = {0, 1, 4, 16, 64, -1};
    int track = film->track[FILM_PICTURES];
    if (track < 0)
        track = film->track[FILM_SOUND];
    if (track < 0)
        return FILM_OVER;
    /* Whoever has stopped it wanted something else, which is this. */
    film->is_stopped = 0;
    film->first = time;
    int error = 0;
    /* The index of these only says roughly where something is. */
    int is_rough = is_stream(film) || !strcmp(film->file->iformat->name, "asf");
    if (is_key && !is_rough && film->track[FILM_PICTURES] >= 0)
        time = end_of_key(film, time);
    for (int i = 0; i < FF_ARRAY_ELEMS(back) && !film->is_stopped; i++) {
        int64_t place = time - back[i] * (int64_t)AV_TIME_BASE;
        int is_beginning = back[i] < 0 || place <= 0;
        /* After it was opened, it is at the beginning already. */
        if (!film->is_fresh || !is_beginning)
            error = jump(film, track, place, is_beginning);
        film->is_fresh = 0;
        if (error < 0 || film->track[FILM_PICTURES] < 0)
            break;
        error = look_ahead(film, time, is_beginning, is_rough || i > 0);
        if (error == 0 && is_beginning) {
            /* Nothing says that it can begin anywhere. Maybe it can nevertheless. */
            error = jump(film, track, place, 1);
            film->first = time;
        }
        if (error != 0 || is_beginning)
            break;
    }
    for (int kind = 0; kind < 4; kind++)
        if (film->decoder[kind])
            avcodec_flush_buffers(film->decoder[kind]);
    if (film->mixer)
        swr_free(&film->mixer);
    film->ahead = 0;
    glare_forget(film->glare);
    if (film->card)
        card_forget(film->card);
    film->sound_time = FILM_UNKNOWN;
    if (film->is_stopped)
        return FILM_STOPPED;
    if (error >= 0)
        prove_help(film);
    return error < 0 ? film_problem(error) : 0;
}

int32_t film_read(Film *film, FilmPacket **out, FilmPacketInfo *info)
{
    *out = NULL;
    AVPacket *packet = av_packet_alloc();
    if (!packet)
        return FILM_NO_MEMORY;
    int error = film_next(film, packet);
    if (error < 0) {
        av_packet_free(&packet);
        return film_problem(error);
    }
    AVRational base = film->file->streams[packet->stream_index]->time_base;
    info->track = packet->stream_index;
    info->is_key = !!(packet->flags & AV_PKT_FLAG_KEY);
    int64_t time = packet->pts != AV_NOPTS_VALUE ? packet->pts : packet->dts;
    info->time = film_time(film, time, base);
    info->duration = av_rescale_q(FFMAX(packet->duration, 0), base, MICROSECONDS);
    info->data = packet->data;
    info->size = packet->size;
    *out = (FilmPacket *)packet;
    return 0;
}

void film_forget(FilmPacket *packet)
{
    AVPacket *inner = (AVPacket *)packet;
    av_packet_free(&inner);
}

int32_t film_feed(Film *film, int32_t kind, const FilmPacket *packet)
{
    if (kind < 0 || kind > 3 || !film->decoder[kind])
        return FILM_UNSUPPORTED;
    int error = avcodec_send_packet(film->decoder[kind], (const AVPacket *)packet);
    return error < 0 ? film_problem(error) : 0;
}

void film_hurry(Film *film, int32_t is_hurried)
{
    AVCodecContext *decoder = film->decoder[FILM_PICTURES];
    if (!decoder)
        return;
    decoder->skip_frame = is_hurried ? AVDISCARD_NONKEY : AVDISCARD_DEFAULT;
    decoder->skip_loop_filter = is_hurried ? AVDISCARD_ALL : AVDISCARD_DEFAULT;
}

/* --- Pictures ------------------------------------------------------------------------------- */

static void describe(const Film *film, const AVFrame *frame, FilmPicture *picture)
{
    AVRational base = film->file->streams[film->track[FILM_PICTURES]]->time_base;
    picture->time = film_time(film, frame->best_effort_timestamp, base);
    picture->duration = av_rescale_q(FFMAX(frame->duration, 0), base, MICROSECONDS);
    picture->width = frame->width;
    picture->height = frame->height;
}

/* Hands over the picture that the graphics card has begun with first. */
static int32_t give_picture(Film *film, FilmPicture *picture)
{
    int error = card_give(film->card, film->picture, film->about);
    if (error < 0)
        return film_problem(error);
    /* Nobody waits for the first one longer than necessary, and after that there are some ahead. */
    film->ahead = FFMIN(film->ahead + 1, 3);
    describe(film, film->about, picture);
    return 0;
}

int32_t film_picture(Film *film, FilmPicture *picture)
{
    AVCodecContext *decoder = film->decoder[FILM_PICTURES];
    if (!decoder)
        return FILM_UNSUPPORTED;
    int error;
    for (;;) {
        if (film->card && card_waiting(film->card) > film->ahead)
            return give_picture(film, picture);
        error = avcodec_receive_frame(decoder, film->raw);
        if (error == AVERROR_EOF && film->card && card_waiting(film->card))
            return give_picture(film, picture);
        if (error < 0)
            return film_problem(error);
        if (!film->raw->hw_frames_ctx || !film->card ||
            card_take(film->card, film->raw, film->room[0], film->room[1]) < 0)
            break;
        av_frame_unref(film->raw);
    }
    /* If the card cannot do that once, it cannot do it at all. */
    card_close(&film->card);
    av_frame_unref(film->picture);
    if (film->raw->hw_frames_ctx) {
        error = av_hwframe_transfer_data(film->picture, film->raw, 0);
        if (error >= 0)
            error = av_frame_copy_props(film->picture, film->raw);
        av_frame_unref(film->raw);
        if (error < 0)
            return film_problem(error);
    } else {
        av_frame_move_ref(film->picture, film->raw);
    }
    AVFrame *frame = film->picture;
    if (frame->crop_left || frame->crop_right || frame->crop_top || frame->crop_bottom) {
        error = av_frame_apply_cropping(frame, AV_FRAME_CROP_UNALIGNED);
        if (error < 0)
            return film_problem(error);
    }
    describe(film, frame, picture);
    return 0;
}

int32_t film_adopt(Film *film, const FilmForeign *foreign)
{
    static const enum AVPixelFormat formats[4][3] = {
        {AV_PIX_FMT_GRAY8, AV_PIX_FMT_GRAY10, AV_PIX_FMT_GRAY12},
        {AV_PIX_FMT_YUV420P, AV_PIX_FMT_YUV420P10, AV_PIX_FMT_YUV420P12},
        {AV_PIX_FMT_YUV422P, AV_PIX_FMT_YUV422P10, AV_PIX_FMT_YUV422P12},
        {AV_PIX_FMT_YUV444P, AV_PIX_FMT_YUV444P10, AV_PIX_FMT_YUV444P12},
    };
    int depth = foreign->depth == 8 ? 0 : foreign->depth == 10 ? 1 : foreign->depth == 12 ? 2 : -1;
    if (depth < 0 || foreign->layout < 0 || foreign->layout > 3 || foreign->width <= 0 ||
        foreign->height <= 0)
        return FILM_UNSUPPORTED;
    AVFrame *frame = film->picture;
    av_frame_unref(frame);
    frame->format = formats[foreign->layout][depth];
    frame->width = foreign->width;
    frame->height = foreign->height;
    int planes = foreign->layout == 0 ? 1 : 3;
    for (int i = 0; i < planes; i++) {
        /* Nobody writes to it. */
        frame->data[i] = (uint8_t *)foreign->plane[i];
        frame->linesize[i] = foreign->stride[i];
    }
    frame->color_primaries = foreign->primaries;
    frame->color_trc = foreign->transfer;
    frame->colorspace = foreign->matrix;
    frame->color_range = foreign->is_full ? AVCOL_RANGE_JPEG : AVCOL_RANGE_MPEG;
    return 0;
}

/* Fills in what a file does not say about its colours, as everybody else does. */
static void complete_colours(AVFrame *frame)
{
    const AVPixFmtDescriptor *format = av_pix_fmt_desc_get(frame->format);
    if (format && (format->flags & AV_PIX_FMT_FLAG_RGB))
        return;
    int is_small = frame->height <= 576 && frame->width <= 1024;
    if (frame->colorspace == AVCOL_SPC_UNSPECIFIED || frame->colorspace == AVCOL_SPC_RESERVED)
        frame->colorspace = is_small ? AVCOL_SPC_SMPTE170M : AVCOL_SPC_BT709;
    if (frame->color_range == AVCOL_RANGE_UNSPECIFIED)
        frame->color_range = frame->format == AV_PIX_FMT_YUVJ420P ||
                                     frame->format == AV_PIX_FMT_YUVJ422P ||
                                     frame->format == AV_PIX_FMT_YUVJ444P
                                 ? AVCOL_RANGE_JPEG
                                 : AVCOL_RANGE_MPEG;
    /* The difference between the lamps of old and new screens is nothing that anybody sees. */
    int is_bright = frame->color_trc == AVCOL_TRC_SMPTE2084 ||
                    frame->color_trc == AVCOL_TRC_ARIB_STD_B67;
    if (!is_bright) {
        frame->color_trc = AVCOL_TRC_BT709;
        if (frame->color_primaries != AVCOL_PRI_BT2020)
            frame->color_primaries = AVCOL_PRI_BT709;
    }
    if (frame->color_primaries == AVCOL_PRI_UNSPECIFIED ||
        frame->color_primaries == AVCOL_PRI_RESERVED)
        frame->color_primaries = is_bright ? AVCOL_PRI_BT2020 : AVCOL_PRI_BT709;
}

/* Makes up every second row from those around it. Old cameras for television took them at another
 * moment, and everything that moves would have teeth. */
static int unweave(AVFrame *frame)
{
    const AVPixFmtDescriptor *format = av_pix_fmt_desc_get(frame->format);
    int error = av_frame_make_writable(frame);
    if (!format || error < 0)
        return error;
    int is_wide = format->comp[0].depth > 8;
    for (int plane = 0; plane < 4 && frame->data[plane]; plane++) {
        int is_colour = plane == 1 || plane == 2;
        int rows = is_colour ? AV_CEIL_RSHIFT(frame->height, format->log2_chroma_h)
                             : frame->height;
        int bytes = av_image_get_linesize(frame->format, frame->width, plane);
        ptrdiff_t stride = frame->linesize[plane];
        for (int row = 1; row < rows; row += 2) {
            uint8_t *own = frame->data[plane] + row * stride;
            const uint8_t *above = own - stride;
            const uint8_t *below = row + 1 < rows ? own + stride : above;
            if (is_wide)
                for (int i = 0; i < bytes / 2; i++)
                    ((uint16_t *)own)[i] =
                        (((const uint16_t *)above)[i] + ((const uint16_t *)below)[i] + 1) >> 1;
            else
                for (int i = 0; i < bytes; i++)
                    own[i] = (above[i] + below[i] + 1) >> 1;
        }
    }
    frame->flags &= ~AV_FRAME_FLAG_INTERLACED;
    return 0;
}

/* No processor writes more bytes than this at once. */
#define BLOCK 64

/* Gives a picture memory of its own, unless it has that already. Its rows have a gap between them:
 * some processors only write whole blocks, also at the end of a row, and the next one may be what
 * another thread has just finished. */
static int make_room(AVFrame *frame, enum AVPixelFormat format, int width, int height)
{
    if (frame->data[0] && frame->format == format && frame->width == width &&
        frame->height == height)
        return 0;
    av_frame_unref(frame);
    frame->format = format;
    frame->width = width;
    frame->height = height;
    return av_frame_get_buffer(frame, BLOCK);
}

/* Makes a picture out of another one, whatever is different about them. */
static int convert(Film *film, AVFrame *to, const AVFrame *from)
{
    if (!film->painter) {
        film->painter = sws_alloc_context();
        if (!film->painter)
            return AVERROR(ENOMEM);
        film->painter->flags = SWS_BICUBIC | SWS_ACCURATE_RND;
        film->painter->threads = film->wish.threads;
        film->painter->dither = SWS_DITHER_BAYER;
    }
    /* In another size, small things must not disappear. */
    film->painter->scaler = to->width < from->width ? SWS_SCALE_AREA : SWS_SCALE_AUTO;
    return sws_scale_frame(film->painter, to, from);
}

/* What somebody wants to see: the brightness, and after that both colours. */
typedef struct Target {
    uint8_t *plane[2];
    int stride[2];
    int width, height;
} Target;

/* Paints a picture in HDR. That is done in ten bits, and in the size in which it is seen. */
static int paint_bright(Film *film, const AVFrame *from, const Target *to)
{
    int error = glare_prepare(&film->glare, from, film->wish.threads);
    if (error < 0)
        return error;
    int is_ready = from->format == AV_PIX_FMT_P010LE || from->format == AV_PIX_FMT_YUV420P10LE;
    if (!is_ready || from->width != to->width || from->height != to->height) {
        AVFrame *bright = film->bright;
        error = make_room(bright, AV_PIX_FMT_YUV420P10LE, to->width, to->height);
        /* As long as both are equally bright, nothing happens to the colours. */
        if (error >= 0)
            error = av_frame_copy_props(bright, from);
        if (error >= 0)
            error = convert(film, bright, from);
        if (error < 0)
            return error;
        from = bright;
    }
    glare_paint(film->glare, from, to->plane, to->stride);
    return 0;
}

static int paint(Film *film, const AVFrame *from, const Target *to)
{
    int needs_gap = to->width % BLOCK != 0, error = 0;
    AVFrame *painted = needs_gap ? film->sheet : film->painted;
    if (needs_gap) {
        error = make_room(painted, AV_PIX_FMT_NV12, to->width, to->height);
        if (error < 0)
            return error;
    } else {
        painted->format = AV_PIX_FMT_NV12;
        painted->width = to->width;
        painted->height = to->height;
        for (int plane = 0; plane < 2; plane++) {
            painted->data[plane] = to->plane[plane];
            painted->linesize[plane] = to->stride[plane];
        }
    }
    painted->colorspace = AVCOL_SPC_BT709;
    painted->color_range = AVCOL_RANGE_MPEG;
    painted->color_primaries = AVCOL_PRI_BT709;
    painted->color_trc = AVCOL_TRC_BT709;
    painted->chroma_location = from->chroma_location;
    error = convert(film, painted, from);
    for (int plane = 0; needs_gap && error >= 0 && plane < 2; plane++)
        av_image_copy_plane(to->plane[plane], to->stride[plane], painted->data[plane],
                            painted->linesize[plane], to->width, to->height >> plane);
    return error;
}

int32_t film_paint(Film *film, uint8_t *light, int32_t light_stride, uint8_t *colour,
                   int32_t colour_stride, int32_t width, int32_t height)
{
    AVFrame *from = film->picture;
    if (!from->data[0])
        return FILM_AGAIN;
    complete_colours(from);
    if (from->buf[0] && (from->flags & AV_FRAME_FLAG_INTERLACED)) {
        int woven = unweave(from);
        if (woven < 0)
            return film_problem(woven);
    }
    Target to = {{light, colour}, {light_stride, colour_stride}, width, height};
    int error = glare_is_needed(from) ? paint_bright(film, from, &to) : AVERROR(ENOSYS);
    /* Nothing is known about some rare colours, so they come out as well as FFmpeg can do it. */
    if (error == AVERROR(ENOSYS))
        error = paint(film, from, &to);
    return error < 0 ? film_problem(error) : 0;
}

/* --- Sound ---------------------------------------------------------------------------------- */

static int start_mixer(Film *film, const AVFrame *frame)
{
    swr_free(&film->mixer);
    AVChannelLayout both = AV_CHANNEL_LAYOUT_STEREO;
    AVChannelLayout from = {0};
    if (frame->ch_layout.order == AV_CHANNEL_ORDER_UNSPEC)
        av_channel_layout_default(&from, frame->ch_layout.nb_channels);
    else if (av_channel_layout_copy(&from, &frame->ch_layout) < 0)
        return AVERROR(ENOMEM);
    int error = swr_alloc_set_opts2(&film->mixer, &both, AV_SAMPLE_FMT_FLT, RATE, &from,
                                    frame->format, frame->sample_rate, 0, NULL);
    av_channel_layout_uninit(&from);
    if (error >= 0)
        error = swr_init(film->mixer);
    if (error < 0)
        return error;
    av_channel_layout_uninit(&film->layout);
    error = av_channel_layout_copy(&film->layout, &frame->ch_layout);
    film->format = frame->format;
    film->rate = frame->sample_rate;
    return error;
}

int32_t film_sound(Film *film, const float **samples, int32_t *count, int64_t *time)
{
    *samples = NULL;
    *count = 0;
    AVCodecContext *decoder = film->decoder[FILM_SOUND];
    if (!decoder)
        return FILM_UNSUPPORTED;
    AVFrame *frame = film->heard;
    int error = avcodec_receive_frame(decoder, frame);
    if (error < 0)
        return film_problem(error);
    if (frame->nb_samples <= 0 || frame->sample_rate <= 0 || frame->ch_layout.nb_channels <= 0)
        return FILM_BROKEN;
    int is_new = !film->mixer || film->format != frame->format ||
                 film->rate != frame->sample_rate ||
                 av_channel_layout_compare(&film->layout, &frame->ch_layout);
    if (is_new) {
        error = start_mixer(film, frame);
        if (error < 0)
            return film_problem(error);
    }
    AVRational base = film->file->streams[film->track[FILM_SOUND]]->time_base;
    int64_t said = film_time(film, frame->best_effort_timestamp, base);
    /* Some samples of the last frame are still in the mixer. */
    int64_t late = swr_get_delay(film->mixer, AV_TIME_BASE);
    int64_t begin = said != FILM_UNKNOWN ? said - late : film->sound_time;

    int most = swr_get_out_samples(film->mixer, frame->nb_samples);
    if (most < 0)
        return FILM_BROKEN;
    AVFrame *mixed = film->mixed;
    av_frame_unref(mixed);
    mixed->format = AV_SAMPLE_FMT_FLT;
    mixed->sample_rate = RATE;
    mixed->ch_layout = (AVChannelLayout)AV_CHANNEL_LAYOUT_STEREO;
    mixed->nb_samples = FFMAX(most, 1);
    error = av_frame_get_buffer(mixed, 0);
    if (error < 0)
        return film_problem(error);
    int done = swr_convert(film->mixer, mixed->data, most,
                           (const uint8_t *const *)frame->extended_data, frame->nb_samples);
    av_frame_unref(frame);
    if (done < 0)
        return film_problem(done);
    *samples = (const float *)mixed->data[0];
    *count = done;
    *time = begin;
    if (begin != FILM_UNKNOWN)
        film->sound_time = begin + av_rescale(done, AV_TIME_BASE, RATE);
    return 0;
}
