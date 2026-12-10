#!/usr/bin/env python3
"""Collect the outputs of `make test` into tests/reports/REPORT.md.

Reads tests/reports/rust.txt (cargo test), ui.txt (vitest), e2e.json and
perf.json. Exits 1 if any suite failed or is missing, so `make test` fails.
"""
import json
import platform
import re
import subprocess
import sys
from datetime import datetime, timezone
from pathlib import Path

ROOT = Path(__file__).resolve().parent.parent
REP = ROOT / "tests" / "reports"
ANSI = re.compile(r"\x1b\[[0-9;]*m")


def rust():
    p = REP / "rust.txt"
    if not p.exists():
        return None
    text = ANSI.sub("", p.read_text(errors="replace"))
    suites, cur = [], None
    for line in text.splitlines():
        m = re.match(r"\s*Running (?:unittests )?(\S+) \(([^)]+)\)", line)
        if m:
            src, binary = m.group(1), Path(m.group(2)).name.rsplit("-", 1)[0]
            cur = binary if src.startswith("src/") else Path(src).stem
            cur = {"framelark_core": "core unit tests", "framelark_app": "app unit tests", "framelark": "app main"}.get(cur, cur)
        m = re.match(r"test result: (\w+)\. (\d+) passed; (\d+) failed; (\d+) ignored", line)
        if m and cur:
            suites.append({"suite": cur, "ok": m.group(1) == "ok", "passed": int(m.group(2)),
                           "failed": int(m.group(3)), "ignored": int(m.group(4))})
            cur = None
    ignored = re.findall(r"test (\S+) \.\.\. ignored(?:, (.*))?", text)
    return suites, ignored


def ui():
    p = REP / "ui.txt"
    if not p.exists():
        return None
    text = ANSI.sub("", p.read_text(errors="replace"))
    m = re.search(r"Tests\s+(?:(\d+) failed \| )?(\d+) passed", text)
    if not m:
        return {"ok": False, "passed": 0, "failed": 1}
    failed = int(m.group(1) or 0)
    return {"ok": failed == 0, "passed": int(m.group(2)), "failed": failed}


def load(name):
    p = REP / name
    return json.loads(p.read_text()) if p.exists() else None


def ffmpeg_version():
    try:
        return subprocess.run(["ffmpeg", "-version"], capture_output=True, text=True, timeout=10).stdout.splitlines()[0]
    except Exception:
        return "unknown"


def main():
    lines = ["# Framelark test report", "",
             f"Generated {datetime.now(timezone.utc):%Y-%m-%d %H:%M UTC} on {platform.system()} {platform.machine()}.",
             f"FFmpeg used by the tests: {ffmpeg_version()}", ""]
    ok = True

    r = rust()
    lines += ["## Rust: unit, integration, quality, negative, security, performance", ""]
    if r is None:
        lines.append("Not run."); ok = False
    else:
        suites, ignored = r
        lines += ["| Suite | Passed | Failed | Ignored |", "|---|---|---|---|"]
        for s in suites:
            lines.append(f"| {s['suite']} | {s['passed']} | {s['failed']} | {s['ignored']} |")
            ok &= s["ok"]
        tp = sum(s["passed"] for s in suites); tf = sum(s["failed"] for s in suites)
        lines += ["", f"Total: {tp} passed, {tf} failed."]
        if ignored:
            lines += ["", "Ignored on this machine:"]
            lines += [f"- `{n}`: {why or 'no reason given'}" for n, why in ignored]
    lines.append("")

    u = ui()
    lines += ["## UI: component, journey and accessibility (axe) tests", ""]
    if u is None:
        lines.append("Not run."); ok = False
    else:
        lines.append(f"{u['passed']} passed, {u['failed']} failed.")
        ok &= u["ok"]
    lines.append("")

    e = load("e2e.json")
    lines += ["## End to end: the real app driven through WebDriver", ""]
    if e is None:
        lines.append("Not run on this machine (needs tauri-driver: Linux or Windows).")
    else:
        lines += [f"App: {Path(e['app']).name} on {e['os']}", "", "| Journey | Result | Time |", "|---|---|---|"]
        for t in e["results"]:
            lines.append(f"| {t['name']} | {'pass' if t['ok'] else 'FAIL: ' + t.get('error', '')} | {t['ms']} ms |")
        ok &= e["failed"] == 0
    lines.append("")

    p = load("perf.json")
    lines += ["## Performance budgets", ""]
    if p is None:
        lines.append("Not run.")
    else:
        lines += ["| Measure | Seconds | Budget |", "|---|---|---|"]
        lines += [f"| {x['name']} | {x['seconds']:.2f} | {x['budget_seconds']} |" for x in p]
    lines += ["", "## Not covered automatically", "",
              "See docs/MANUAL_TEST.md: real AI upscaling on a GPU, hardware encoders, macOS/Windows "
              "first-run of the unsigned build, screen reader pass, and playback of every format in the "
              "system web view.", "", f"**Overall: {'PASS' if ok else 'FAIL'}**", ""]
    (REP / "REPORT.md").write_text("\n".join(lines))
    print("\n".join(lines))
    return 0 if ok else 1


if __name__ == "__main__":
    sys.exit(main())
