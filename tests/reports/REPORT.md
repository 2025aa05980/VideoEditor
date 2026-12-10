# Framelark test report

Generated 2026-12-10 09:39 UTC on Linux x86_64.
FFmpeg used by the tests: ffmpeg version 6.1.1-3ubuntu5 Copyright (c) 2000-2023 the FFmpeg developers

## Rust: unit, integration, quality, negative, security, performance

| Suite | Passed | Failed | Ignored |
|---|---|---|---|
| app unit tests | 1 | 0 | 0 |
| app main | 0 | 0 | 0 |
| core unit tests | 38 | 0 | 0 |
| m1_open_convert_export | 11 | 0 | 0 |
| m2_split_merge_speed | 12 | 0 | 0 |
| m3_overlays | 6 | 0 | 0 |
| m4_upscale | 6 | 0 | 1 |
| m5_faults_security | 11 | 0 | 0 |
| m6_performance | 1 | 0 | 0 |

Total: 86 passed, 0 failed.

Ignored on this machine:
- `ai_is_sharper_than_plain_scaling`: needs the real Real-ESRGAN binary and a Vulkan/Metal GPU; run `make test-ai` on a machine with a GPU

## UI: component, journey and accessibility (axe) tests

27 passed, 0 failed.

## End to end: the real app driven through WebDriver

App: framelark on linux x64

| Journey | Result | Time |
|---|---|---|
| make a captioned 1.5x meme and export it | pass | 3581 ms |
| undo and redo in the editor | pass | 764 ms |
| join three mismatched clips | pass | 6020 ms |
| split in two | pass | 3564 ms |
| convert to GIF | pass | 1565 ms |
| upscale 2x to 720p | pass | 3625 ms |
| cancel a long job leaves no file | pass | 2821 ms |
| recover after a forced quit | pass | 5501 ms |
| help and about pages | pass | 466 ms |
| no network connections attempted (connection monitor) | pass | 0 ms |

## Performance budgets

| Measure | Seconds | Budget |
|---|---|---|
| probe 60 s 1080p | 0.06 | 2.0 |
| keep-quality convert 60 s 1080p | 0.31 | 10.0 |
| fast trim 10 s of 1080p | 0.26 | 5.0 |
| re-encode 10 s of 1080p (Small) | 3.79 | 60.0 |

## Not covered automatically

See docs/MANUAL_TEST.md: real AI upscaling on a GPU, hardware encoders, macOS/Windows first-run of the unsigned build, screen reader pass, and playback of every format in the system web view.

**Overall: PASS**
