# One command per job. See docs/TESTING.md and docs/RELEASE.md.
SHELL := /bin/bash
PY ?= python3
.PHONY: setup media media-dev secrets ui app test test-rust test-ui e2e test-ai audit sbom release-mac release-win release-linux-dev clean

setup:            ## install UI dependencies exactly as locked
	npm --prefix app ci

media:            ## fetch FFmpeg, ffprobe and Real-ESRGAN for this platform (checksummed)
	$(PY) scripts/fetch_media.py

ui:
	npm --prefix app run build

app: ui           ## debug desktop build with the bundled UI
	cargo build -p framelark --features custom-protocol

test: test-rust test-ui e2e   ## everything that can run on this machine
	$(PY) scripts/test_report.py

test-rust:
	mkdir -p tests/reports
	set -o pipefail; FRAMELARK_FIXTURE_FFMPEG="$$(command -v ffmpeg)" FRAMELARK_ALLOW_PATH_ENGINE=1 cargo test --workspace --release --no-fail-fast -- --test-threads=4 2>&1 | tee tests/reports/rust.txt

test-ui:
	npm --prefix app run typecheck
	set -o pipefail; npm --prefix app test 2>&1 | tee tests/reports/ui.txt

e2e:              ## real app driven by tauri-driver, with an strace connection monitor (Linux; see docs/TESTING.md)
	@if [ "$$(uname)" != Linux ]; then echo "e2e: runs on Linux (CI job e2e-linux). On this OS use scripts/no_network_smoke.*"; rm -f tests/reports/e2e.json; else $(MAKE) app && node tests/e2e/run.mjs; fi

test-ai:          ## AI upscale quality test; needs the real upscaler and a GPU
	cargo test -p framelark-core --test m4_upscale -- --ignored

audit:            ## dependency audit + secret scan; fails on high/critical
	cargo audit
	npm --prefix app audit --audit-level=high
	$(PY) scripts/secret_scan.py

sbom:
	mkdir -p dist-release && $(PY) scripts/sbom.py > dist-release/sbom.cdx.json

secrets:          ## secret scan only
	$(PY) scripts/secret_scan.py

media-dev:        ## development only: stage the system FFmpeg instead of building LGPL FFmpeg
	$(PY) scripts/fetch_media.py --dev-system-ffmpeg

release-mac:      ## test, build, (sign), package .dmg, checksums, SBOM
	bash scripts/release.sh mac

release-win:      ## test, build, (sign), package NSIS/MSI, checksums, SBOM
	bash scripts/release.sh win

clean:
	cargo clean; rm -rf app/dist dist-release
