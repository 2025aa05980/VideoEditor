#!/usr/bin/env python3
"""Write a CycloneDX 1.5 SBOM for Framelark to stdout.

Covers every Rust crate in Cargo.lock, every npm package in
app/package-lock.json (marked dev/runtime), and the bundled media engine
from media/manifest.json, with SHA-256 hashes where known.
"""
import json
import sys
import tomllib
import uuid
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent


def brand():
    return json.loads((ROOT / "brand.json").read_text())


def app_version():
    return json.loads((ROOT / "src-tauri" / "tauri.conf.json").read_text())["version"]


def cargo_components():
    lock = tomllib.loads((ROOT / "Cargo.lock").read_text())
    out = []
    for p in lock.get("package", []):
        c = {
            "type": "library",
            "bom-ref": f"pkg:cargo/{p['name']}@{p['version']}",
            "name": p["name"],
            "version": p["version"],
            "purl": f"pkg:cargo/{p['name']}@{p['version']}",
        }
        if "checksum" in p:
            c["hashes"] = [{"alg": "SHA-256", "content": p["checksum"]}]
        if "source" not in p:
            c["type"] = "application"
        out.append(c)
    return out


def npm_components():
    lock = json.loads((ROOT / "app" / "package-lock.json").read_text())
    out = []
    for path, p in lock.get("packages", {}).items():
        if not path:
            continue
        name = p.get("name") or path.split("node_modules/")[-1]
        c = {
            "type": "library",
            "bom-ref": f"pkg:npm/{name}@{p.get('version')}#{path}",
            "name": name,
            "version": p.get("version", ""),
            "purl": f"pkg:npm/{name.replace('@', '%40')}@{p.get('version', '')}",
            "scope": "excluded" if p.get("dev") else "required",
        }
        if p.get("license"):
            c["licenses"] = [{"expression": p["license"]}]
        if p.get("integrity"):
            alg, _, b64 = p["integrity"].partition("-")
            import base64
            c["hashes"] = [{"alg": alg.upper().replace("SHA", "SHA-"), "content": base64.b64decode(b64).hex()}]
        out.append(c)
    return out


def media_components():
    m = json.loads((ROOT / "media" / "manifest.json").read_text())
    out = []
    for name, s in m["sources"].items():
        c = {"type": "library", "bom-ref": f"media:{name}", "name": name,
             "version": s["url"].rsplit("/", 1)[-1],
             "licenses": [{"license": {"name": s["license"]}}],
             "externalReferences": [{"type": "distribution", "url": s["url"]}]}
        if s.get("sha256"):
            c["hashes"] = [{"alg": "SHA-256", "content": s["sha256"]}]
        out.append(c)
    up = m["upscaler"]
    for plat in ("mac", "win", "linux"):
        e = up[plat]
        out.append({"type": "application", "bom-ref": f"media:realesrgan-{plat}",
                    "name": f"realesrgan-ncnn-vulkan ({plat})", "version": up["version"],
                    "licenses": [{"license": {"name": up["license"]}}],
                    "hashes": [{"alg": "SHA-256", "content": e["sha256"]}],
                    "externalReferences": [{"type": "distribution", "url": e["url"]}]})
    for f, h in up["models"].items():
        out.append({"type": "data", "bom-ref": f"model:{f}", "name": f, "version": up["version"],
                    "hashes": [{"alg": "SHA-256", "content": h}]})
    return out


def main():
    b = brand()
    bom = {
        "bomFormat": "CycloneDX",
        "specVersion": "1.5",
        "serialNumber": f"urn:uuid:{uuid.uuid4()}",
        "version": 1,
        "metadata": {
            "timestamp": datetime.now(timezone.utc).strftime("%Y-%m-%dT%H:%M:%SZ"),
            "component": {"type": "application", "name": b["name"], "version": app_version()},
            "tools": [{"name": "framelark scripts/sbom.py"}],
        },
        "components": cargo_components() + npm_components() + media_components(),
    }
    json.dump(bom, sys.stdout, indent=1)
    sys.stdout.write("\n")


if __name__ == "__main__":
    main()
