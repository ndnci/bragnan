#!/bin/sh
# Builds, in the folder of ffmpeg's source, an ffmpeg that only turns the sound of a recording or a video into FLAC and
# finds its silences (ADR-0167). Run by server.Dockerfile. Everything is off but what is named: what comes from anyone
# meets as little code as possible. LGPL 2.1: nothing under the GPL is built.
set -eu
./configure \
  --disable-everything --disable-autodetect --disable-network --disable-doc --disable-debug --disable-x86asm \
  --disable-ffplay --disable-ffprobe --disable-avdevice --disable-swscale \
  --enable-protocol=file,pipe \
  --enable-demuxer=mov,matroska,ogg,mp3,aac,flac,wav,w64,aiff,caf,au,amr,asf \
  --enable-decoder=aac,aac_latm,alac,mp3float,mp2float,opus,vorbis,flac,amrnb,amrwb,wmav1,wmav2,ac3,eac3 \
  --enable-decoder=pcm_s16le,pcm_s16be,pcm_s24le,pcm_s24be,pcm_s32le,pcm_s32be,pcm_f32le,pcm_f64le,pcm_u8 \
  --enable-decoder=pcm_alaw,pcm_mulaw,adpcm_ms,adpcm_ima_wav,adpcm_ima_qt,gsm_ms \
  --enable-parser=aac,aac_latm,mpegaudio,opus,vorbis,flac,ac3,amr \
  --enable-encoder=flac,pcm_s16le \
  --enable-muxer=flac,null \
  --enable-filter=aresample,aformat,anull,atrim,silencedetect
make -j"${MAKE_JOBS:-$(nproc)}" ffmpeg
strip ffmpeg
