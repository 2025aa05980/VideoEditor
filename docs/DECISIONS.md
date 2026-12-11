# Decisions

Each entry says what was decided, why, and what it costs. Newest last.

## D1. Stack: Tauri 2, React and TypeScript, a Rust core, FFmpeg as sidecar programs

- **Why**: small installers, a native web view instead of a bundled browser, a Rust command layer that can enforce file permissions, and a mature media engine. Tauri's permission system lets the web page do almost nothing on its own.
- **Shape**: four parts, as the brief asks.
  - UI (`app/`): React screens. It never builds a command line and never sees a path it was not given by a native dialog or a drop.
  - Command layer (`src-tauri/src/commands.rs`, `grants.rs`): typed commands, path grants, input validation.
  - Job runner (`src-tauri/core/src/runner.rs`): runs FFmpeg and the upscaler with argument arrays, progress, cancel, timeouts and a stall watchdog.
  - Store (`src-tauri/core/src/store.rs`): settings, auto-save recovery, journal of in-flight jobs, logs.
- **Cost**: two languages. The media core (`framelark-core`) has no Tauri dependency, so it is tested without a window.

## D2. Supported systems

macOS 12 or later (Apple Silicon and Intel, separate builds) and Windows 10 21H2 or later, 64-bit. This is as confirmed in the brief.

## D3. FFmpeg licence: LGPL build

- **Decision**: ship an LGPL FFmpeg 7.1.1, built from the release tarball by `scripts/build_ffmpeg.sh`. It is built with `--disable-autodetect --disable-network --enable-protocol=file,pipe` and never with `--enable-gpl` or `--enable-nonfree`. `fetch_media.py --check-lgpl` refuses a release whose FFmpeg says otherwise.
- **H.264 without x264**:
  - macOS: VideoToolbox, in hardware or in Apple's software encoder (`-require_sw 1`).
  - Windows: NVENC when an NVIDIA card is present, otherwise Media Foundation (`h264_mf`), which ships with Windows.
  - Development builds that have libx264 or libopenh264 use them.
- **Cost**: the H.264 software encoders on the LGPL build give slightly bigger files than x264 at the same quality, which the "High" bitrates allow for. If GPL is ever chosen, D3 must be replaced and the source offer extended to the whole app.
- **Windows builds**: FFmpeg for Windows is cross-compiled on Linux with mingw-w64. That is the standard way, and it keeps one build script.

## D4. Pins and checksums

Every download used in a build is in `media/manifest.json` with its SHA-256. Hashes for the Real-ESRGAN zips and models, zlib, Opus and nv-codec-headers were recorded when this was written.

The FFmpeg and libvpx tarball hashes were recorded on 2026-12-10 by the `pin-media` workflow on a GitHub runner. The FFmpeg tarball's PGP signature checked out against the FFmpeg release key (FCF9 86EA 15E6 E293 A564 4F10 B432 2F04 D676 58D8). `fetch_media.py` refuses any file whose hash is missing or different. npm packages are pinned with exact versions and a lock file; Rust crates with `=` versions and `Cargo.lock`.

## D5. Writing outputs: hidden partial file in the destination folder, then rename

Each job writes `.<name>.<jobid>.part` next to the final file and renames it only on success. The rename is atomic on the same volume, so a crash or cancel never leaves a half-written file under the user's chosen name. A journal records partials in flight, and leftovers are deleted at the next start. The source file is opened read-only and is checked to be unchanged after the job.

## D6. Captions are rendered as images by the UI

Text, emoji, outlines and shadows are drawn by the same canvas code that draws the preview. The result is passed to FFmpeg as a PNG.

- **Why**: what you see is exactly what you get, caption text never appears on an FFmpeg command line or in a filter string (so there is no escaping risk), and FFmpeg needs no font libraries.
- **Cost**: animated text effects would need frame sequences. That is out of scope.

## D7. Media is untrusted

- Every FFmpeg input is limited to local files (`-protocol_whitelist file`, plus a format whitelist for video).
- Every run gets a memory limit (`-max_alloc`), an output size cap (`-fs`), a wall-clock timeout, a stall watchdog and an empty environment.
- Network protocols are not even compiled into the shipped FFmpeg.
- **Memory**: per-allocation limits in FFmpeg plus chunked AI upscaling (frames are processed in batches sized to about 1.5 GB) instead of OS job objects. Job objects and rlimits behave differently on each OS and can kill legitimate 8K work.

## D8. Preview

The web view plays the source directly when it can. When it cannot (for example MKV or AVI in WebKit), Framelark makes a small preview copy in its temp folder and says so on screen. Overlays are drawn live on a canvas over the video.

**Known limit**: an animated GIF sticker shows its first frame in the preview, and animates in the saved file.

## D9. AI upscaling: Real-ESRGAN `realesr-animevideov3` through ncnn and Vulkan

- **Why this model**: it is small (about 1.2 MB per scale), fast enough for video and works offline. It is bundled, as confirmed in the brief.
- **How it works**: AI enlarges up to 4x and Lanczos does the rest. When Vulkan or Metal (through MoltenVK) is not available, Framelark says so and uses fast mode.
- **Cost**: it is tuned for animation and clean footage, so very noisy camera video can look painterly. The before and after preview lets the user judge.

## D10. Unsigned test builds

No signing certificates exist yet, so the release script makes clearly labelled UNSIGNED TEST BUILD artefacts. macOS builds get an ad-hoc signature so they run on Apple Silicon. `docs/RELEASE.md` gives the normal first-run steps and never tells anyone to turn off system security. When certificates exist, setting `APPLE_SIGNING_IDENTITY` or `WINDOWS_CERTIFICATE_THUMBPRINT` makes the same script produce signed builds.

## D11. WebView2 on Windows is bundled

Windows 10 21H2 may not have the WebView2 runtime, and installing it would otherwise need the internet. The installer embeds the offline WebView2 installer. The cost is about 170 MB of installer size.

WebView2 is Microsoft Edge underneath and by default contacts Microsoft services (SmartScreen, component updates, metrics). The window passes `additionalBrowserArgs` that turn those off; the Windows no-network smoke test in CI checks it.

## D12. Installer sizes (estimates; `release.sh` prints the real ones)

- **macOS .dmg**: 37 MB for Apple Silicon in the first CI build. It holds the app, FFmpeg and ffprobe, the upscaler and the models, compressed.
- **Windows setup .exe**: 309 MB in the first CI build (MSI 312 MB). This is the same parts plus the offline WebView2 installer, which is most of the size.

## D13. Naming and branding in one file

The name, tagline, identifier, publisher, contact and colours live in `brand.json`. The UI, About page, licence file and SBOM read it. `tauri.conf.json` repeats the product name and identifier because Tauri needs them there. Change both together.

## D14. Fonts and art

The caption fonts (Anton, Bangers, Comic Neue, Noto Sans) come from Fontsource npm packages under the OFL and are bundled, so nothing is fetched at run time. The stickers and icon are original, generated by `scripts/make_art.py`.

## D15. Framelark's own licence

The app's own code is marked "all rights reserved" (`LicenseRef-Framelark-All-Rights-Reserved`) until the owner picks a licence. Because FFmpeg is LGPL and runs as a separate program, any licence works, including a closed one.

## D16. End-to-end testing on Linux

Tauri's WebDriver support covers Linux and Windows, not macOS. The full e2e suite with an strace connection monitor runs on Linux in CI. macOS and Windows builds get a no-network smoke test (`scripts/no_network_smoke.*`) on the built app, and the manual checklist covers the rest.
