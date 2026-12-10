# One command per job. See docs/TESTING.md and docs/RELEASE.md.
SHELL := /bin/bash
.PHONY: setup media ui app test test-rust test-ui e2e test-ai audit sbom release-mac release-win release-linux-dev clean

setup:            ## install UI dependencies exactly as locked
	npm --prefix app ci

media:            ## fetch FFmpeg, ffprobe and Real-ESRGAN for this platform (checksummed)
	python3 scripts/fetch_media.py

ui:
	npm --prefix app run build

app: ui           ## debug desktop build with the bundled UI
	cargo build -p framelark --features custom-protocol

test: test-rust test-ui e2e   ## everything that can run on this machine
	python3 scripts/test_report.py

test-rust:
	FRAMELARK_ALLOW_PATH_ENGINE=1 cargo test --workspace -- --test-threads=4 2>&1 | tee tests/reports/rust.txt

test-ui:
	npm --prefix app run typecheck
	npm --prefix app test 2>&1 | tee tests/reports/ui.txt

e2e: app          ## real app, driven by tauri-driver (Linux and Windows)
	node tests/e2e/run.mjs

test-ai:          ## AI upscale quality test; needs the real upscaler and a GPU
	cargo test -p framelark-core --test m4_upscale -- --ignored

audit:            ## dependency audit + secret scan; fails on high/critical
	cargo audit --deny warnings || cargo audit
	npm --prefix app audit --audit-level=high
	python3 scripts/secret_scan.py

sbom:
	python3 scripts/sbom.py > dist-release/sbom.cdx.json

release-mac:      ## test, build, (sign), package .dmg, checksums, SBOM
	bash scripts/release.sh mac

release-win:      ## test, build, (sign), package NSIS/MSI, checksums, SBOM
	bash scripts/release.sh win

clean:
	cargo clean; rm -rf app/dist dist-release
