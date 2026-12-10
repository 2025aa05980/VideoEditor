#!/usr/bin/env python3
"""Regenerate THIRD_PARTY_LICENSES.md from Cargo metadata, the npm lock file
and media/manifest.json. Run after changing any dependency:

    python3 scripts/third_party.py

The file is shown in the app (About) with a tiny Markdown renderer, so it
uses headings, paragraphs and lists only.
"""
import json
import subprocess
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def crates():
    meta = json.loads(subprocess.run(
        ["cargo", "metadata", "--format-version", "1", "--locked"],
        cwd=ROOT, capture_output=True, text=True, check=True).stdout)
    pkgs = {p["id"]: p for p in meta["packages"]}
    nodes = {n["id"]: n for n in meta["resolve"]["nodes"]}
    roots = [p["id"] for p in meta["packages"] if p["name"] == "framelark"]
    seen, stack = set(), list(roots)
    while stack:
        i = stack.pop()
        if i in seen:
            continue
        seen.add(i)
        for d in nodes[i]["deps"]:
            # Only what ends up in the shipped app: normal deps, not dev/build.
            if any(k["kind"] is None for k in d["dep_kinds"]):
                stack.append(d["pkg"])
    out = []
    for i in seen:
        p = pkgs[i]
        if p["source"] is None:
            continue
        out.append((p["name"], p["version"], p.get("license") or "see crate"))
    return sorted(out)


def npm():
    lock = json.loads((ROOT / "app" / "package-lock.json").read_text())
    out = []
    for path, p in lock["packages"].items():
        if not path or p.get("dev"):
            continue
        out.append((path.split("node_modules/")[-1], p.get("version", ""), p.get("license", "see package")))
    return sorted(out)


def main():
    m = json.loads((ROOT / "media" / "manifest.json").read_text())
    brand = json.loads((ROOT / "brand.json").read_text())
    src = m["sources"]
    lines = [
        "# Third-party licences",
        "",
        f"{brand['name']} is built on the open-source software below. Full licence texts are in the licenses folder that ships with the app and in the source code.",
        "",
        "## FFmpeg (LGPL 2.1 or later)",
        "",
        f"Framelark runs FFmpeg {m['ffmpeg_version']} and ffprobe as separate programs. They are built without any GPL or non-free parts (no --enable-gpl, no --enable-nonfree) and with network support compiled out. The exact configure line is in licenses/FFMPEG_BUILD.txt. Full licence text: licenses/LGPL-2.1.txt.",
        "",
        "FFmpeg is a trademark of Fabrice Bellard, originator of the FFmpeg project. Framelark is not affiliated with or endorsed by the FFmpeg project.",
        "",
        "### Source code offer",
        "",
        f"The complete source of the FFmpeg build is the unmodified release tarball at {src['ffmpeg']['url']} together with scripts/build_ffmpeg.sh and media/manifest.json in the Framelark source code, which pin every input by SHA-256. You may replace the bundled ffmpeg and ffprobe programs with your own build.",
        "",
        f"For at least three years from the date you received this copy, {brand['publisher']} will give anyone who asks a complete copy of that source code and build scripts on a physical medium or by download, for no more than the cost of providing it. Ask at: {brand['contact']}.",
        "",
        "### Libraries built into FFmpeg",
        "",
        f"- zlib: Zlib licence (licenses/zlib.txt). {src['zlib']['url']}",
        f"- libvpx (VP9): BSD-3-Clause and patent grant (licenses/libvpx.txt). {src['libvpx']['url']}",
        f"- Opus: BSD-3-Clause (licenses/opus.txt). {src['opus']['url']}",
        f"- nv-codec-headers (Windows only): MIT (licenses/nv-codec-headers.txt). {src['nv-codec-headers']['url']}",
        "",
        "## AI upscaler",
        "",
        f"- {m['upscaler']['version']}: MIT (licenses/realesrgan-ncnn-vulkan.txt).",
        "- Real-ESRGAN realesr-animevideov3 models: BSD-3-Clause, Copyright (c) 2021 Xintao Wang (licenses/Real-ESRGAN.txt).",
        "- ncnn: BSD-3-Clause, Tencent (licenses/ncnn.txt).",
        "",
        "## Fonts and artwork",
        "",
        "- Anton, Bangers, Comic Neue and Noto Sans, from Fontsource: SIL Open Font License 1.1 (licenses/OFL-*.txt). The fonts are bundled; none are downloaded.",
        "- The stickers and the app icon are original artwork made for Framelark (scripts/make_art.py). The sticker lettering was drawn with DejaVu Sans Bold (Bitstream Vera licence, licenses/DejaVu-fonts.txt); no font file is shipped for it.",
        "",
        "## Web interface packages (npm, shipped in the app)",
        "",
    ]
    lines += [f"- {n} {v}: {l}" for n, v, l in npm()]
    lines += ["", "## Rust crates (compiled into the app)", "",
              "Some of these are used on only one operating system.", ""]
    lines += [f"- {n} {v}: {l}" for n, v, l in crates()]
    lines.append("")
    (ROOT / "THIRD_PARTY_LICENSES.md").write_text("\n".join(lines))
    print(f"THIRD_PARTY_LICENSES.md: {len(npm())} npm packages, {len(crates())} crates")


if __name__ == "__main__":
    main()
