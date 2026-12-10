# Security

## What we protect

- **The user's original videos**: they must never be modified or deleted.
- **The user's privacy**: nothing leaves the computer, and files and logs reveal nothing they did not choose to share.
- **The user's computer**: opening a hostile media file or project file must not run code, read or write files the user did not choose, or exhaust the machine.

## Threat model

Each threat below is followed by the controls that answer it, and the tests that check them.

**1. Hostile media file** (malformed container, huge dimensions, decompression bomb)
- **Controls**:
  - FFmpeg runs as a separate process, never in the app.
  - `-protocol_whitelist file` and a format whitelist apply to every input.
  - Every run gets `-max_alloc`, an `-fs` output cap, a timeout, a stall watchdog and an empty environment.
  - Probe output is bounded (`drain_limited`).
- **Tests**: `m5 fuzzed_media_never_crashes_or_hangs` (60 mutated files), `output_size_cap_stops_runaway_files`, `hung_child_is_stopped_by_watchdog`.

**2. Hostile file name** (shell metacharacters, option-looking names, URLs, newlines)
- **Controls**:
  - No shell is ever used. Commands are argument arrays.
  - Paths are passed as absolute `file:` URLs, so `-i.mp4` and `http:x.mp4` are plain names.
  - Newlines, control characters and `..` are rejected.
  - Concat lists use FFmpeg's own quoting.
- **Tests**: `m5 hostile_file_names_are_plain_data`, `names_with_newlines_and_relative_paths_rejected`.

**3. Hostile project or recovery file** (paths to files the user never chose)
- **Controls**: project JSON is parsed into typed structs. Paths in it are granted only if they are existing video or image files, and never inside the app's temp folder. Output paths always come from a new save dialog.
- **Tests**: grants unit tests, e2e "recover after a forced quit".

**4. Script injection into the web view**
- **Controls**:
  - The CSP allows only the app's own scripts.
  - No remote origins are allowed: `connect-src` is IPC only, `object-src`, `frame-src`, `form-action` and `base-uri` are `none`.
  - React escapes text, the Markdown renderer never emits HTML, `freezePrototype` is on and the global Tauri object is off.
- **Tests**: UI tests, CSP review in `MANUAL_TEST.md`.

**5. A compromised page using the backend to reach files**
- **Controls**:
  - Least-privilege capabilities: events, the window title and the app version only. There is no fs, shell, http or clipboard plugin for the page.
  - Every command checks that paths were granted by a native dialog or drop handled in Rust.
  - The asset protocol scope starts empty and only granted files are added.
  - Outputs must be in the folder the user chose and never equal a source.
- **Tests**: `grants.rs` tests, `m5 output_must_stay_in_the_chosen_folder`, `m1 f9_output_rules`.

**6. Network exfiltration or tracking**
- **Controls**:
  - There is no network code: no telemetry, crash reporting, update checks, remote fonts or icons.
  - FFmpeg is built with `--disable-network`.
  - The CSP blocks remote origins.
  - The macOS entitlement `network.client` is false.
- **Tests**: e2e connection monitor (strace on every process, all journeys), `scripts/no_network_smoke.sh` and `.ps1` on the macOS and Windows builds, and `fetch_media.py --check-lgpl` (checks `--disable-network`).

**7. Overwriting or deleting user files**
- **Controls**:
  - The source is opened read-only and checked unchanged after each job.
  - Output goes to a hidden partial file and is renamed on success.
  - Replacing an existing file needs the OS dialog's confirmation.
  - Output symlinks are refused.
  - Cleanup only deletes partial files that the journal recorded.
- **Tests**: `m5 source_never_modified_by_any_job`, `source_deleted_mid_job_leaves_no_output`, `crash_leftovers_cleaned_on_next_start`, `read_only_output_folder`.

**8. Supply chain**
- **Controls**:
  - Exact pins for npm (lock file) and crates (`=` versions plus `Cargo.lock`).
  - SHA-256 pins for every media download (`media/manifest.json`).
  - `cargo audit` and `npm audit --audit-level=high` fail the build.
  - A CycloneDX SBOM and SHA-256 checksums come with every release.
- **Tests**: CI `checks` job, `release.sh` steps 1, 2 and 7.

**9. Leaked secrets**
- **Controls**: no secrets are needed to build. Signing keys are read only from CI secrets or the keychain at release time and are never committed. `scripts/secret_scan.py` runs in CI and in `release.sh`, and `.gitignore` blocks key file types.
- **Tests**: secret scan, which fails on a planted key (checked when the scanner was written).

**10. Privacy in logs and metadata**
- **Controls**: logs redact paths and rotate (1 MB × 3), and the user can clear them. Metadata stripping (location, device) is on by default for every export.
- **Tests**: `m1 f9_metadata_stripped_by_default`, log unit tests.

**11. Resource exhaustion by the user's own big job** (8K upscale)
- **Controls**: a disk space check runs before the job. AI upscaling runs in chunks with bounded temp space. A cancel stops everything in under 2 seconds and removes partials.
- **Tests**: `m4 cancel_mid_job_is_fast_and_leaves_nothing`, e2e cancel journey.

## Supply chain notes for the maintainer

- **GitHub Actions**: `.github/workflows/ci.yml` uses version tags (`@v4`). Pin each one to a full commit SHA when the repository is first pushed. Enable Dependabot for `github-actions`, `npm` and `cargo`.
- **Release media hashes**: record the FFmpeg and libvpx tarball hashes once (see `DECISIONS.md` D4).
- **cargo audit**: it currently reports one allowed warning. `chrono` is marked unmaintained (RUSTSEC-2026-0543) and comes in through Tauri. There are no vulnerabilities.

## Reporting a vulnerability

Contact the address in `brand.json` (`contact`). Please do not open a public issue for security problems.
