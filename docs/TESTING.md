# Testing

`make test` runs everything this machine can run and writes `tests/reports/REPORT.md`. It fails if any suite fails.

## Running tests

| Command | What it runs | Needs |
|---|---|---|
| `make test-rust` | Rust unit and integration tests (release mode) | an FFmpeg with libx264 on PATH, used to make fixtures |
| `make test-ui` | type check plus Vitest: unit, journeys, axe accessibility | Node 22 |
| `make e2e` | builds the app and drives it with tauri-driver; strace connection monitor | Linux, webkit2gtk-driver, tauri-driver, strace, Xvfb or a display |
| `make test-ai` | real AI upscale quality test | real upscaler (`make media`) and a Vulkan or Metal GPU |
| `make audit` | cargo audit, npm audit, secret scan | cargo-audit |
| `scripts/no_network_smoke.sh APP` / `.ps1 -App APP` | starts the built app and fails on any non-loopback socket | lsof (macOS/Linux) or PowerShell (Windows) |

Test fixtures are made at run time from FFmpeg's test sources. The repository contains no video files. Tests use `FRAMELARK_ALLOW_PATH_ENGINE=1`, so a development FFmpeg on PATH is used. `release.sh` also runs the media tests against the shipped LGPL FFmpeg (`FRAMELARK_MEDIA_DIR`), with `FRAMELARK_FIXTURE_FFMPEG` making the fixtures.

## What is covered, by brief category

**Unit** (in `src-tauri/core/src/*.rs`, `src-tauri/src/grants.rs`, `app/src/test/lib.test.ts`)
- validation
- error classification
- encoder argument building
- progress parsing
- speed graphs
- overlay filters
- cut points
- upscale sizes
- history (undo and redo)
- string table completeness (every error code has text)
- formatting

**Integration** (`src-tauri/core/tests/m1`–`m4`)
- every feature F1–F10 against real FFmpeg: probe, convert, keep quality (bit-identical stream hash), trim (exact and fast), split, merge (copy and re-encode, 55 clips), speed, overlays, upscale (fast and AI pipeline through a test double), preview, export rules

**Quality**
- High preset SSIM ≥ 0.98 against the source (`f2_high_quality_reencode_meets_ssim`)
- the quality statement matches what happened
- speed: duration equals source ÷ speed within one frame, and A/V sync stays within 40 ms over 10 minutes (`f6_sync_over_ten_minutes`)
- frame rate and aspect are kept

**Overlay pixels**
- `m3`: colour sampled where and when each overlay should be, including layer order, opacity, rotation, trim and speed, and GIF and JPEG
- the e2e meme export checks caption pixels in the saved file

**End to end** (`tests/e2e/run.mjs`, 9 journeys plus the monitor)
- make a meme at 1.5x
- undo and redo
- join 3 mismatched clips
- split
- convert to GIF
- upscale
- cancel leaves no file
- recover after a forced quit
- help and about

**Negative**
- bad, empty, corrupt and unsupported files
- out-of-range speed
- zero-length parts
- output equal to the source, outside the chosen folder, or in a read-only folder
- the source deleted mid-job
- AI not available

**Security**
- connection monitor (e2e) and the no-network smoke tests
- hostile names
- 60 fuzzed files
- watchdog
- size cap
- input locked to local files
- path grants
- `cargo audit`, `npm audit` and the secret scan
- LGPL and `--disable-network` check of the shipped FFmpeg

**Performance** (`m6_performance`, writes `tests/reports/perf.json`)
- probe
- keep-quality convert of 60 s of 1080p
- fast trim
- a 10 s 1080p re-encode, each against a budget

**Accessibility**
- axe-core on the screens (`ui.test.tsx`)
- every tool reachable by keyboard
- focus trap and Escape in dialogs (`a11y.test.tsx`)
- WCAG AA contrast of every text and focus colour in both themes (`a11y.test.tsx`), because jsdom cannot compute contrast for axe
- screen-reader pass in `MANUAL_TEST.md`

## Known gaps

These are covered by `MANUAL_TEST.md`:
- real AI upscaling on a GPU (`make test-ai`)
- hardware encoders (NVENC, VideoToolbox hardware)
- first run of the unsigned builds
- VoiceOver and Narrator
- playback in the system web view on macOS and Windows

The Linux container used to build this had no H.264 playback in WebKitGTK, so the e2e screenshots show the preview-copy notice.
