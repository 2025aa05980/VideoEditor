# Framelark by Thani

**Cut it. Caption it. Keep it yours.**

Framelark is a fully offline desktop video editor and meme maker for macOS 12+ and Windows 10 21H2+. It can:
- open and inspect videos
- convert between formats
- upscale up to 8K, with an AI mode
- join, split and trim
- change speed
- add captions, stickers and pictures
- export with an honest quality statement

It never uses the network and never changes your original files.

![Home screen](docs/images/home.png)

## Quick start (development)

Requirements:
- Rust (stable)
- Node 22
- Python 3.11+
- an FFmpeg on PATH (used for development and test fixtures)
- on Linux, the Tauri system packages (`libwebkit2gtk-4.1-dev` and friends)

```sh
make setup        # npm ci (exact, locked versions)
make media-dev    # dev only: stage the system FFmpeg + the pinned AI upscaler
npm --prefix app exec tauri dev
```

The UI also runs in a browser against a mock backend: `npm --prefix app run dev`.

## Commands

| Command | Does |
|---|---|
| `make test` | all tests that run here, then `tests/reports/REPORT.md` |
| `make media` | build LGPL FFmpeg from pinned sources and stage the upscaler (macOS/Linux) |
| `make release-mac` / `make release-win` | test, build, package, smoke test, checksums, SBOM |
| `make audit` | cargo audit, npm audit, secret scan |
| `make sbom` | CycloneDX SBOM to `dist-release/` |

## Layout

```
app/                React + TypeScript UI (screens, components, i18n/en.json)
src-tauri/          Tauri shell: commands, file grants, events
src-tauri/core/     framelark-core: validation, probe, job planners, runner, store (no UI)
media/              manifest.json (pinned downloads), stickers; models and binaries are fetched
scripts/            build_ffmpeg.sh, fetch_media.py, release.sh, sbom.py, secret_scan.py, ...
tests/e2e/          WebDriver journeys + connection monitor
docs/               DECISIONS, SECURITY, TESTING, RELEASE, USER_GUIDE, MANUAL_TEST
licenses/           licence texts shipped with the app
brand.json          name, tagline, colours, publisher, contact (one place)
```

## Docs

- [User guide](docs/USER_GUIDE.md), also shown in the app under Help
- [Decisions](docs/DECISIONS.md): stack, LGPL FFmpeg, output safety, sizes and more
- [Security and threat model](docs/SECURITY.md)
- [Testing](docs/TESTING.md) and the [manual checklist](docs/MANUAL_TEST.md)
- [Releasing and first-run steps for unsigned builds](docs/RELEASE.md)
- [Third-party licences](THIRD_PARTY_LICENSES.md)

## Before the first public release

1. Record the FFmpeg and libvpx tarball hashes (`docs/RELEASE.md`, one-time setup).
2. Set `contact` in `brand.json` for the LGPL source offer.
3. Pin the GitHub Actions to commit SHAs.
4. Run `docs/MANUAL_TEST.md` on a real Mac and a real Windows PC.
