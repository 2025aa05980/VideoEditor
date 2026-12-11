#!/usr/bin/env bash
# Build a Framelark release for one platform: test, build, package, smoke
# test the shipped FFmpeg, then write checksums and an SBOM.
#
#   scripts/release.sh mac    # on macOS (arm64 or x86_64). Produces .dmg + .app.tar.gz
#   scripts/release.sh win    # on Windows (Git Bash). Produces NSIS .exe + .msi
#
# Expects the media engine to be staged first (`make media`, or in CI the
# FFmpeg artefact plus `fetch_media.py --ffmpeg-from`).
# Signing: if no signing identity is configured the build is an UNSIGNED
# TEST BUILD and every artefact name says so (see docs/RELEASE.md).
set -euo pipefail
PLAT="${1:?mac|win}"
ROOT="$(cd "$(dirname "$0")/.." && pwd)"
cd "$ROOT"
PY="${PYTHON:-python3}"
VERSION="$("$PY" -c 'import json;print(json.load(open("src-tauri/tauri.conf.json"))["version"])')"
OUT="$ROOT/dist-release"
rm -rf "$OUT"; mkdir -p "$OUT"

case "$PLAT" in
  mac) TRIPLE="$( [ "$(uname -m)" = arm64 ] && echo aarch64-apple-darwin || echo x86_64-apple-darwin )"; EXE="" ;;
  win) TRIPLE="x86_64-pc-windows-msvc"; EXE=".exe" ;;
  *) echo "unknown platform $PLAT" >&2; exit 2 ;;
esac
ARCH="${TRIPLE%%-*}"

SIGNED=0
if [ "$PLAT" = mac ] && [ -n "${APPLE_SIGNING_IDENTITY:-}" ]; then SIGNED=1; fi
if [ "$PLAT" = win ] && [ -n "${WINDOWS_CERTIFICATE_THUMBPRINT:-}" ]; then SIGNED=1; fi
LABEL="$( [ $SIGNED = 1 ] && echo "" || echo "-UNSIGNED-TEST-BUILD" )"

echo "== 1/7 secrets and dependency audit"
"$PY" scripts/secret_scan.py
# The advisory database is fetched from GitHub; retry once on a network blip.
cargo audit || { sleep 20; cargo audit; }
npm --prefix app audit --audit-level=high

echo "== 2/7 licence check of the staged FFmpeg"
for f in ffmpeg ffprobe realesrgan-ncnn-vulkan; do
  test -f "src-tauri/binaries/$f-$TRIPLE$EXE" || { echo "missing src-tauri/binaries/$f-$TRIPLE$EXE: run make media" >&2; exit 1; }
done
"$PY" scripts/fetch_media.py --platform "$PLAT" --check-lgpl

echo "== 3/7 tests (development FFmpeg for fixtures)"
npm --prefix app ci
npm --prefix app run typecheck
npm --prefix app test
FRAMELARK_FIXTURE_FFMPEG="$(command -v ffmpeg)" FRAMELARK_ALLOW_PATH_ENGINE=1 cargo test --workspace --release -- --test-threads=4

echo "== 4/7 smoke test: core media tests against the shipped LGPL FFmpeg"
SMOKE="$(mktemp -d)"
cp "src-tauri/binaries/ffmpeg-$TRIPLE$EXE" "$SMOKE/ffmpeg$EXE"
cp "src-tauri/binaries/ffprobe-$TRIPLE$EXE" "$SMOKE/ffprobe$EXE"
# The LGPL build's H.264 encoder is the system's (VideoToolbox or Media
# Foundation). Some CI virtual machines have none; then the smoke test cannot
# run here and MANUAL_TEST.md covers it on real hardware.
H264="$( [ "$PLAT" = mac ] && echo h264_videotoolbox || echo h264_mf )"
if "$SMOKE/ffmpeg$EXE" -hide_banner -v error -f lavfi -i color=s=256x256:r=30:d=0.2 -frames:v 3 -pix_fmt yuv420p -c:v "$H264" -f null - ; then
  FRAMELARK_MEDIA_DIR="$SMOKE" FRAMELARK_FIXTURE_FFMPEG="$(command -v ffmpeg)" \
    cargo test -p framelark-core --release --test m1_open_convert_export --test m2_split_merge_speed --test m3_overlays -- --test-threads=4
else
  echo "WARNING: $H264 does not work on this machine (virtual machine without a media encoder)."
  echo "WARNING: skipping the LGPL smoke test here; run docs/MANUAL_TEST.md on real hardware."
fi
rm -rf "$SMOKE"

echo "== 5/7 build and package"
TAURI_ARGS=(build --target "$TRIPLE")
if [ $SIGNED = 0 ] && [ "$PLAT" = mac ]; then
  # Ad-hoc signature only, so Gatekeeper shows the documented first-run prompt.
  export APPLE_SIGNING_IDENTITY="-"
fi
# Build the UI here, from the repository root, so the Tauri CLI's working
# directory does not matter.
npm --prefix app run build
npm --prefix app exec -- tauri "${TAURI_ARGS[@]}" --config '{"build":{"beforeBuildCommand":""}}'
BUNDLE="target/$TRIPLE/release/bundle"

echo "== 6/7 collect artefacts"
if [ "$PLAT" = mac ]; then
  for f in "$BUNDLE"/dmg/*.dmg; do cp "$f" "$OUT/Framelark-$VERSION-macos-$ARCH$LABEL.dmg"; done
  tar -C "$BUNDLE/macos" -czf "$OUT/Framelark-$VERSION-macos-$ARCH$LABEL.app.tar.gz" Framelark.app
else
  for f in "$BUNDLE"/nsis/*.exe; do cp "$f" "$OUT/Framelark-$VERSION-windows-x64$LABEL-setup.exe"; done
  for f in "$BUNDLE"/msi/*.msi; do cp "$f" "$OUT/Framelark-$VERSION-windows-x64$LABEL.msi"; done
fi
cp THIRD_PARTY_LICENSES.md "$OUT/"
"$PY" scripts/sbom.py > "$OUT/Framelark-$VERSION-$PLAT-sbom.cdx.json"

echo "== 7/7 checksums and sizes"
( cd "$OUT"
  if command -v sha256sum >/dev/null; then sha256sum -- * > SHA256SUMS.txt; else shasum -a 256 -- * > SHA256SUMS.txt; fi
  cat SHA256SUMS.txt
  echo; echo "Installer sizes:"; ls -l -- *.dmg *.exe *.msi 2>/dev/null || true )
echo "Release artefacts are in $OUT"
[ $SIGNED = 1 ] || echo "NOTE: unsigned test build. See docs/RELEASE.md for first-run steps."
