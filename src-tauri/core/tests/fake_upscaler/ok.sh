#!/bin/sh
# Test double for realesrgan-ncnn-vulkan: same arguments, scales with FFmpeg.
# Used only by tests; the real binary is bundled in the installers.
while [ $# -gt 0 ]; do
  case "$1" in
    -i) IN="$2"; shift 2;;
    -o) OUT="$2"; shift 2;;
    -s) S="$2"; shift 2;;
    *) shift;;
  esac
done
if [ -d "$IN" ]; then
  for f in "$IN"/*.png; do
    ffmpeg -v error -y -i "$f" -vf "scale=iw*$S:ih*$S" "$OUT/$(basename "$f")" || exit 1
  done
else
  ffmpeg -v error -y -i "$IN" -vf "scale=iw*$S:ih*$S" "$OUT" || exit 1
fi
