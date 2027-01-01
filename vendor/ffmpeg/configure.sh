#!/usr/bin/env bash
# Lets FFmpeg look at a system: configure.sh SOURCE TARGET
#
# SOURCE is the source of FFmpeg, and TARGET is what Rust calls the system, which is the folder that
# this creates. `take.py` takes over what LANlah needs from there. This only has to run again for
# another version of FFmpeg, another list below, or another target.
#
# On Windows, it needs the environment of Visual Studio (vcvars64.bat) and Git Bash. For Linux,
# VULKAN has to be the folder `include` of https://github.com/KhronosGroup/Vulkan-Headers.
set -euo pipefail
source=$(cd "$1" && pwd)
target=$2

# What films of telephones, cameras, screens and television are made of, and those that people
# download. Nothing is here that only writes films, and nothing that goes to the network by itself.
# Every other name makes LANlah larger, and is one more thing that a film could break.
pictures="h264 hevc vp8 vp9 av1 mpeg1video mpeg2video mpeg4 msmpeg4v1 msmpeg4v2 msmpeg4v3 h263 flv
  wmv1 wmv2 wmv3 vc1 mjpeg prores theora"
sound="aac aac_latm mp2float mp3float ac3 eac3 dca truehd mlp flac alac vorbis opus wmav1 wmav2
  wmapro amrnb amrwb adpcm_ima_qt adpcm_ima_wav adpcm_ms pcm_s16le pcm_s16be pcm_s24le pcm_s24be
  pcm_s32le pcm_s32be pcm_f32le pcm_f32be pcm_u8 pcm_s8 pcm_alaw pcm_mulaw pcm_bluray pcm_dvd"
# The last four are what FFmpeg uses to find out what is in some of the others.
containers="mov matroska avi mpegts mpegps flv asf ogg h264 hevc m4v mpegvideo"
parsers="aac aac_latm ac3 amr av1 dca flac h263 h264 hevc mjpeg mlp mpeg4video mpegaudio mpegvideo
  opus vc1 vorbis vp3 vp8 vp9"
filters="aac_adtstoasc av1_frame_merge av1_frame_split extract_extradata h264_mp4toannexb
  hevc_mp4toannexb vp9_superframe vp9_superframe_split mpeg4_unpack_bframes null"
# What parts of films are written as.
written="mp4 matroska"

options=(--disable-everything --disable-autodetect --disable-programs --disable-doc
  --disable-avdevice --disable-avfilter --disable-network --disable-debug --enable-static
  --disable-shared --enable-pic --disable-unstable)
for name in $pictures $sound; do options+=("--enable-decoder=$name"); done
for name in $containers; do options+=("--enable-demuxer=$name"); done
for name in $parsers; do options+=("--enable-parser=$name"); done
for name in $filters; do options+=("--enable-bsf=$name"); done
for name in $written; do options+=("--enable-muxer=$name"); done

# The graphics card, and the compiler.
helped() { for name in $2; do options+=("--enable-hwaccel=${name}_$1"); done; }
case $target in
  *-windows-msvc)
    options+=(--toolchain=msvc --arch=x86_64 --enable-d3d11va)
    helped d3d11va "h264 hevc vp9 av1 mpeg2 vc1 wmv3"
    helped d3d11va2 "h264 hevc vp9 av1 mpeg2 vc1 wmv3"
    ;;
  *-apple-darwin)
    machine=${target%%-*}
    options+=(--enable-cross-compile --target-os=darwin "--arch=$machine" --enable-videotoolbox
      "--cc=clang -arch ${machine/aarch64/arm64} -mmacosx-version-min=11.0")
    helped videotoolbox "h264 hevc vp9 av1 mpeg1 mpeg2 mpeg4 h263 prores"
    ;;
  *-linux-gnu)
    options+=(--enable-vulkan "--extra-cflags=-I$VULKAN")
    helped vulkan "h264 hevc vp9 av1"
    ;;
esac

rm -rf "$target" && mkdir -p "$target" && cd "$target"
"$source/configure" "${options[@]}"
