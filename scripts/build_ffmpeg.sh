#!/usr/bin/env bash
# Build an LGPL FFmpeg + ffprobe for Framelark from pinned, checksummed
# sources (fetched by scripts/fetch_media.py into $SRC).
#
#   build_ffmpeg.sh mac   <src-dir> <out-dir>   # native, on macOS (arm64 or x86_64)
#   build_ffmpeg.sh win64 <src-dir> <out-dir>   # cross-compile on Linux with mingw-w64
#   build_ffmpeg.sh linux <src-dir> <out-dir>   # native, for development only
#
# Licence rules enforced here (see docs/DECISIONS.md D3):
#   * never --enable-gpl, never --enable-nonfree
#   * --disable-autodetect so nothing GPL or networked is pulled in by accident
#   * network protocols are compiled out entirely (--disable-network)
set -euo pipefail

TARGET="${1:?target: mac|win64|linux}"
SRC="$(cd "${2:?source dir}" && pwd)"
OUT="$(mkdir -p "${3:?out dir}" && cd "$3" && pwd)"
WORK="$(mktemp -d "${TMPDIR:-/tmp}/framelark-ffbuild.XXXXXX")"
PREFIX="$WORK/prefix"
JOBS="$( (command -v nproc >/dev/null && nproc) || sysctl -n hw.ncpu)"
mkdir -p "$PREFIX/lib" "$PREFIX/include"
trap 'rm -rf "$WORK"' EXIT

unpack() { mkdir -p "$WORK/$1" && tar -xf "$SRC/$2" -C "$WORK/$1" --strip-components=1; }

HOST_FLAGS=()
CROSS=""
case "$TARGET" in
  win64) CROSS="x86_64-w64-mingw32-"; HOST_FLAGS=(--host=x86_64-w64-mingw32) ;;
  mac|linux) ;;
  *) echo "unknown target $TARGET" >&2; exit 2 ;;
esac

# zlib (PNG encode/decode for captions, stickers and AI upscale frames)
unpack zlib zlib.tar.gz
( cd "$WORK/zlib"
  if [ "$TARGET" = win64 ]; then
    make -f win32/Makefile.gcc PREFIX="$CROSS" -j"$JOBS" libz.a
    install -m644 libz.a "$PREFIX/lib/"; install -m644 zlib.h zconf.h "$PREFIX/include/"
  else
    CFLAGS="-O2 -fPIC" ./configure --static --prefix="$PREFIX" && make -j"$JOBS" install
  fi )

# Opus (WebM audio)
unpack opus opus.tar.gz
( cd "$WORK/opus" && ./configure ${HOST_FLAGS[@]+"${HOST_FLAGS[@]}"} --prefix="$PREFIX" --disable-shared --enable-static \
    --disable-doc --disable-extra-programs --with-pic && make -j"$JOBS" install )

# libvpx (VP9 for WebM, and MKV above 4K)
unpack libvpx libvpx.tar.gz
( cd "$WORK/libvpx"
  VPX_TARGET=()
  if [ "$TARGET" = win64 ]; then export CROSS; VPX_TARGET=(--target=x86_64-win64-gcc); fi
  if [ "$TARGET" = mac ] && [ "$(uname -m)" = arm64 ]; then VPX_TARGET=(--target=arm64-darwin21-gcc); fi
  ./configure ${VPX_TARGET[@]+"${VPX_TARGET[@]}"} --prefix="$PREFIX" --enable-static --disable-shared --enable-pic \
    --disable-examples --disable-tools --disable-docs --disable-unit-tests --enable-vp9-highbitdepth \
    && make -j"$JOBS" && make install )

# NVIDIA encoder headers (MIT; the driver is loaded at run time if present)
if [ "$TARGET" = win64 ]; then
  unpack nvheaders nv-codec-headers.tar.gz
  make -C "$WORK/nvheaders" PREFIX="$PREFIX" install
fi

unpack ffmpeg ffmpeg.tar.xz
COMMON=(
  --prefix="$WORK/ffinstall"
  --disable-autodetect --disable-network --disable-doc --disable-ffplay --disable-debug
  --disable-shared --enable-static
  --disable-protocols --enable-protocol=file,pipe
  --enable-zlib --enable-libvpx --enable-libopus
  --pkg-config=pkg-config --pkg-config-flags=--static
  --extra-cflags="-I$PREFIX/include" --extra-ldflags="-L$PREFIX/lib"
)
case "$TARGET" in
  mac)   PLAT=(--enable-videotoolbox --enable-audiotoolbox) ;;
  win64) PLAT=(--target-os=mingw32 --arch=x86_64 --cross-prefix="$CROSS" --enable-cross-compile
               --enable-w32threads --enable-mediafoundation --enable-d3d11va --enable-dxva2
               --enable-ffnvcodec --enable-nvenc --extra-ldflags=-static) ;;
  linux) PLAT=(--enable-pthreads) ;;
esac
( cd "$WORK/ffmpeg"
  PKG_CONFIG_PATH="$PREFIX/lib/pkgconfig" PKG_CONFIG_LIBDIR="$PREFIX/lib/pkgconfig" \
    ./configure "${COMMON[@]}" ${PLAT[@]+"${PLAT[@]}"}
  if grep -q 'CONFIG_GPL 1\|CONFIG_NONFREE 1' config.h; then echo "GPL or nonfree enabled: refusing" >&2; exit 3; fi
  make -j"$JOBS" && make install )

EXE=""; [ "$TARGET" = win64 ] && EXE=".exe"
install -m755 "$WORK/ffinstall/bin/ffmpeg$EXE" "$WORK/ffinstall/bin/ffprobe$EXE" "$OUT/"
{
  echo "Framelark FFmpeg build ($TARGET)"
  echo "Built: $(date -u +%Y-%m-%dT%H:%M:%SZ)"
  echo "Configure: $(grep -m1 FFMPEG_CONFIGURATION "$WORK/ffmpeg/config.h" | sed 's/^#define FFMPEG_CONFIGURATION //')"
  echo "Licence: $(grep -m1 FFMPEG_LICENSE "$WORK/ffmpeg/config.h" | sed 's/^#define FFMPEG_LICENSE //')"
} > "$OUT/FFMPEG_BUILD.txt"
cat "$OUT/FFMPEG_BUILD.txt"
