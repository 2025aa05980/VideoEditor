#!/usr/bin/env python3
"""Fetch and stage the media engine for a Framelark build.

Everything comes from media/manifest.json and is checked against its SHA-256
before use. Nothing here runs at app run time: the shipped app makes no
network calls.

  python3 scripts/fetch_media.py                      # host platform, dev
  python3 scripts/fetch_media.py --platform mac       # build LGPL FFmpeg + stage AI upscaler
  python3 scripts/fetch_media.py --platform win --ffmpeg-from DIR
                                                      # use an FFmpeg built by build_ffmpeg.sh win64
  python3 scripts/fetch_media.py --sources-only       # download + verify sources only
  python3 scripts/fetch_media.py --record-missing     # maintainer only: record hashes still null

Outputs:
  media/models/                       Real-ESRGAN models (bundled as resources)
  src-tauri/binaries/<name>-<triple>  sidecars Tauri bundles (externalBin)
  media/bin/<platform>/               extra files that sit beside the sidecars
"""
import argparse
import hashlib
import json
import os
import platform
import shutil
import stat
import subprocess
import sys
import tempfile
import urllib.request
import zipfile
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
MANIFEST = ROOT / "media" / "manifest.json"
CACHE = ROOT / "media" / "cache"
BIN = ROOT / "src-tauri" / "binaries"
MODELS = ROOT / "media" / "models"
SRC_NAMES = {
    "ffmpeg": "ffmpeg.tar.xz",
    "libvpx": "libvpx.tar.gz",
    "opus": "opus.tar.gz",
    "nv-codec-headers": "nv-codec-headers.tar.gz",
    "zlib": "zlib.tar.gz",
}


def sha256(path: Path) -> str:
    h = hashlib.sha256()
    with open(path, "rb") as f:
        for block in iter(lambda: f.read(1 << 20), b""):
            h.update(block)
    return h.hexdigest()


def host_platform() -> str:
    s = platform.system()
    return {"Darwin": "mac", "Windows": "win"}.get(s, "linux")


def target_triple(plat: str) -> str:
    if plat == "mac":
        return "aarch64-apple-darwin" if platform.machine() == "arm64" else "x86_64-apple-darwin"
    if plat == "win":
        return "x86_64-pc-windows-msvc"
    return f"{platform.machine()}-unknown-linux-gnu"


class Pins:
    def __init__(self, record_missing: bool):
        self.data = json.loads(MANIFEST.read_text())
        self.record_missing = record_missing
        self.dirty = False

    def verify(self, path: Path, entry: dict, label: str) -> None:
        actual = sha256(path)
        expected = entry.get("sha256")
        if expected is None:
            if not self.record_missing:
                sys.exit(
                    f"{label}: no SHA-256 pinned in media/manifest.json yet.\n"
                    f"A maintainer must run `python3 scripts/fetch_media.py --record-missing` once on a "
                    f"trusted connection, check the hash against the publisher, and commit the manifest."
                )
            entry["sha256"] = actual
            self.dirty = True
            print(f"  recorded {label} sha256 {actual}")
        elif actual != expected:
            path.unlink(missing_ok=True)
            sys.exit(f"{label}: SHA-256 mismatch (expected {expected}, got {actual}). File deleted.")
        else:
            print(f"  verified {label}")

    def save(self) -> None:
        if self.dirty:
            MANIFEST.write_text(json.dumps(self.data, indent=2) + "\n")
            print("media/manifest.json updated: review and commit it.")


def download(url: str, dest: Path) -> None:
    if dest.exists():
        return
    if not url.startswith("https://"):
        sys.exit(f"refusing non-HTTPS download {url}")
    dest.parent.mkdir(parents=True, exist_ok=True)
    print(f"  downloading {url}")
    tmp = dest.with_suffix(dest.suffix + ".part")
    with urllib.request.urlopen(url, timeout=120) as r, open(tmp, "wb") as f:
        shutil.copyfileobj(r, f)
    tmp.replace(dest)


def fetch_sources(pins: Pins, plat: str) -> Path:
    out = CACHE / "src"
    for key, name in SRC_NAMES.items():
        if key == "nv-codec-headers" and plat not in ("win", "all"):
            continue
        entry = pins.data["sources"][key]
        dest = out / name
        download(entry["url"], dest)
        pins.verify(dest, entry, key)
    return out


def safe_extract(zf: zipfile.ZipFile, member: str, dest: Path) -> None:
    # Only extract named members, never trust paths inside the archive.
    with zf.open(member) as src, open(dest, "wb") as out:
        shutil.copyfileobj(src, out)


def stage_upscaler(pins: Pins, plat: str) -> None:
    up = pins.data["upscaler"]
    entry = up[plat]
    z = CACHE / f"realesrgan-{plat}.zip"
    download(entry["url"], z)
    pins.verify(z, entry, f"realesrgan-{plat}.zip")
    MODELS.mkdir(parents=True, exist_ok=True)
    BIN.mkdir(parents=True, exist_ok=True)
    extra = ROOT / "media" / "bin" / plat
    extra.mkdir(parents=True, exist_ok=True)
    with zipfile.ZipFile(z) as zf:
        names = {Path(n).as_posix(): n for n in zf.namelist()}
        for model, digest in up["models"].items():
            m = next(n for p, n in names.items() if p.endswith("models/" + model))
            safe_extract(zf, m, MODELS / model)
            pins.verify(MODELS / model, {"sha256": digest}, model)
        exe = "realesrgan-ncnn-vulkan.exe" if plat == "win" else "realesrgan-ncnn-vulkan"
        member = next(n for p, n in names.items() if p.endswith(exe))
        triple = target_triple(plat)
        dest = BIN / (f"realesrgan-ncnn-vulkan-{triple}" + (".exe" if plat == "win" else ""))
        safe_extract(zf, member, dest)
        if exe in entry["files"]:
            pins.verify(dest, {"sha256": entry["files"][exe]}, exe)
        dest.chmod(dest.stat().st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)
        for f, digest in entry["files"].items():
            if f == exe:
                continue
            m = next(n for p, n in names.items() if p.endswith(f))
            safe_extract(zf, m, extra / f)
            pins.verify(extra / f, {"sha256": digest}, f)


def stage_ffmpeg(plat: str, ffmpeg_dir: Path) -> None:
    triple = target_triple(plat)
    ext = ".exe" if plat == "win" else ""
    BIN.mkdir(parents=True, exist_ok=True)
    for tool in ("ffmpeg", "ffprobe"):
        src = ffmpeg_dir / f"{tool}{ext}"
        if not src.exists():
            sys.exit(f"missing {src}")
        dest = BIN / f"{tool}-{triple}{ext}"
        shutil.copy2(src, dest)
        dest.chmod(dest.stat().st_mode | stat.S_IXUSR | stat.S_IXGRP | stat.S_IXOTH)
    info = ffmpeg_dir / "FFMPEG_BUILD.txt"
    if info.exists():
        shutil.copy2(info, ROOT / "media" / "bin" / plat / "FFMPEG_BUILD.txt")
    print(f"  staged ffmpeg/ffprobe for {triple}")


def check_lgpl(plat: str) -> None:
    """Refuse a release whose FFmpeg was configured with GPL or nonfree parts."""
    if plat != host_platform():
        return
    triple = target_triple(plat)
    ext = ".exe" if plat == "win" else ""
    ff = BIN / f"ffmpeg-{triple}{ext}"
    out = subprocess.run([str(ff), "-hide_banner", "-buildconf"], capture_output=True, text=True, timeout=30).stdout
    if "--enable-gpl" in out or "--enable-nonfree" in out:
        sys.exit("FFmpeg build has --enable-gpl or --enable-nonfree; release builds must be LGPL")
    if "--disable-network" not in out:
        sys.exit("FFmpeg build must be configured with --disable-network")
    print("  FFmpeg licence check: LGPL, network compiled out")


def main() -> None:
    ap = argparse.ArgumentParser()
    ap.add_argument("--platform", choices=["mac", "win", "linux"], default=host_platform())
    ap.add_argument("--ffmpeg-from", type=Path, help="directory with ffmpeg/ffprobe from build_ffmpeg.sh")
    ap.add_argument("--sources-only", action="store_true")
    ap.add_argument("--record-missing", action="store_true")
    ap.add_argument("--dev-system-ffmpeg", action="store_true",
                    help="development only: stage the ffmpeg on PATH (not for releases)")
    ap.add_argument("--check-lgpl", action="store_true")
    a = ap.parse_args()
    pins = Pins(a.record_missing)
    plat = a.platform
    try:
        if a.check_lgpl:
            check_lgpl(plat)
            return
        if a.sources_only or a.record_missing:
            fetch_sources(pins, "all" if a.record_missing else plat)
            if a.sources_only:
                return
        stage_upscaler(pins, plat)
        if a.ffmpeg_from:
            stage_ffmpeg(plat, a.ffmpeg_from)
        elif a.dev_system_ffmpeg:
            d = Path(shutil.which("ffmpeg") or sys.exit("ffmpeg not on PATH")).parent
            stage_ffmpeg(plat, d)
        else:
            if plat == "win":
                sys.exit("Windows FFmpeg is cross-built on Linux: run build_ffmpeg.sh win64, then pass --ffmpeg-from")
            src = fetch_sources(pins, plat)
            with tempfile.TemporaryDirectory() as out:
                subprocess.run(["bash", str(ROOT / "scripts" / "build_ffmpeg.sh"),
                                "mac" if plat == "mac" else "linux", str(src), out], check=True)
                stage_ffmpeg(plat, Path(out))
    finally:
        pins.save()


if __name__ == "__main__":
    main()
