#!/usr/bin/env python3
"""Fail if anything that looks like a secret is in the repository.

Scans every file git tracks (or every file under the repo when git is not
available), skipping binaries and lock files. Exit 1 on any finding.
Patterns cover private keys, signing material and common token formats.
"""
import re
import subprocess
import sys
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
SKIP_DIRS = {".git", "node_modules", "target", "dist", "dist-release", "cache", "binaries", "models"}
SKIP_SUFFIX = {".png", ".jpg", ".ico", ".icns", ".woff", ".woff2", ".ttf", ".bin", ".param", ".zip", ".gz", ".xz", ".mp4"}
FORBIDDEN_NAMES = re.compile(r"(\.p12|\.pfx|\.pem|\.key|\.keystore|\.jks|\.mobileprovision|\.env)$|^id_(rsa|ed25519|ecdsa)$", re.I)
PATTERNS = {
    "private key block": re.compile(r"-----BEGIN (RSA |EC |DSA |OPENSSH |ENCRYPTED |PGP )?PRIVATE KEY( BLOCK)?-----"),
    "AWS access key": re.compile(r"\b(AKIA|ASIA)[0-9A-Z]{16}\b"),
    "GitHub token": re.compile(r"\bgh[pousr]_[A-Za-z0-9]{36,}\b"),
    "Slack token": re.compile(r"\bxox[abprs]-[A-Za-z0-9-]{10,}\b"),
    "Google API key": re.compile(r"\bAIza[0-9A-Za-z_\-]{35}\b"),
    "Stripe key": re.compile(r"\b(sk|rk)_live_[0-9A-Za-z]{20,}\b"),
    "Anthropic/OpenAI key": re.compile(r"\bsk-(ant-)?[A-Za-z0-9_\-]{32,}\b"),
    "Tauri updater private key": re.compile(r"TAURI_(SIGNING_)?PRIVATE_KEY\s*[=:]\s*['\"]?[A-Za-z0-9+/=]{40,}"),
    "Apple app-specific password": re.compile(r"\b[a-z]{4}-[a-z]{4}-[a-z]{4}-[a-z]{4}\b(?=.*(APPLE|NOTARY|altool))", re.I),
    "password assignment": re.compile(r"(?i)\b(password|passwd|secret|api_?key|token)\s*[=:]\s*['\"][^'\"\s$]{8,}['\"]"),
}
ALLOW = re.compile(r"secret-scan:\s*allow")


def files():
    try:
        out = subprocess.run(["git", "ls-files", "-co", "--exclude-standard"], cwd=ROOT,
                             capture_output=True, text=True, check=True).stdout
        return [ROOT / l for l in out.splitlines() if l]
    except Exception:
        return [p for p in ROOT.rglob("*") if p.is_file() and not (set(p.relative_to(ROOT).parts) & SKIP_DIRS)]


def main() -> int:
    findings = []
    for p in files():
        rel = p.relative_to(ROOT)
        if set(rel.parts) & SKIP_DIRS or not p.is_file():
            continue
        if FORBIDDEN_NAMES.search(p.name):
            findings.append(f"{rel}: file type that usually holds keys or secrets")
            continue
        if p.suffix.lower() in SKIP_SUFFIX or p.name.endswith("-lock.json") or p.name == "Cargo.lock":
            continue
        if rel.as_posix() == "scripts/secret_scan.py":
            continue
        try:
            text = p.read_text(encoding="utf-8")
        except (UnicodeDecodeError, OSError):
            continue
        for n, line in enumerate(text.splitlines(), 1):
            if ALLOW.search(line):
                continue
            for name, rx in PATTERNS.items():
                if rx.search(line):
                    findings.append(f"{rel}:{n}: possible {name}")
    for f in findings:
        print(f)
    print(f"secret scan: {len(findings)} finding(s)")
    return 1 if findings else 0


if __name__ == "__main__":
    sys.exit(main())
