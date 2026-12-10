// End-to-end tests of the real desktop app (Linux CI and dev machines):
// tauri-driver + WebKitWebDriver drive the built app. No npm dependencies:
// this speaks the W3C WebDriver protocol directly.
//
//   make e2e   (builds the debug app, generates fixtures, runs this)
import { spawn, spawnSync, execFileSync } from "node:child_process";
import { mkdtempSync, writeFileSync, existsSync, readdirSync, readFileSync, rmSync } from "node:fs";
import { tmpdir } from "node:os";
import { join, resolve } from "node:path";

const ROOT = resolve(import.meta.dirname, "../..");
const APP = process.env.FRAMELARK_APP ?? join(ROOT, "target/debug/framelark");
const WORK = mkdtempSync(join(tmpdir(), "framelark-e2e-"));
const PICKS = join(WORK, "picks");
const OUT = join(WORK, "out");
const NETLOG = join(WORK, "netlog");
const DATA = join(WORK, "data");
const results = [];

function sh(cmd, args) {
  return execFileSync(cmd, args, { encoding: "utf8" });
}
function ffmpeg(...args) {
  sh("ffmpeg", ["-hide_banner", "-v", "error", "-y", ...args]);
}
function probe(p) {
  return JSON.parse(sh("ffprobe", ["-v", "error", "-print_format", "json", "-show_format", "-show_streams", p]));
}
const duration = (p) => Number(probe(p).format.duration);
const size = (p) => { const v = probe(p).streams.find((s) => s.codec_type === "video"); return [v.width, v.height]; };
function pick(kind, ...paths) {
  writeFileSync(join(PICKS, `${kind}.txt`), paths.join("\n"));
}

// ---------- WebDriver ----------
const WD = "http://127.0.0.1:4444";
let sid = null;
async function wd(method, path, body) {
  const r = await fetch(`${WD}${path}`, { method, headers: { "content-type": "application/json" }, body: body ? JSON.stringify(body) : undefined });
  const j = await r.json();
  if (j.value && j.value.error) throw new Error(`${j.value.error}: ${j.value.message}`);
  return j.value;
}
async function startApp() {
  const v = await wd("POST", "/session", { capabilities: { alwaysMatch: { "tauri:options": { application: join(ROOT, "tests/e2e/app-under-monitor.sh") } } } });
  sid = v.sessionId;
  await waitFor("//h1[contains(., 'What do you want to make?')]");
}
async function stopApp() {
  if (sid) await wd("DELETE", `/session/${sid}`).catch(() => {});
  sid = null;
}
const sleep = (ms) => new Promise((r) => setTimeout(r, ms));
async function find(xpath) {
  const v = await wd("POST", `/session/${sid}/element`, { using: "xpath", value: xpath });
  return Object.values(v)[0];
}
async function waitFor(xpath, ms = 30000) {
  const end = Date.now() + ms;
  let last;
  while (Date.now() < end) {
    try { return await find(xpath); } catch (e) { last = e; await sleep(200); }
  }
  throw new Error(`timeout waiting for ${xpath}: ${last?.message}`);
}
async function gone(xpath, ms = 10000) {
  const end = Date.now() + ms;
  while (Date.now() < end) {
    try { await find(xpath); await sleep(200); } catch { return; }
  }
  throw new Error(`still present: ${xpath}`);
}
async function click(xpath) {
  const el = await waitFor(xpath);
  for (let i = 0; i < 50; i++) {
    const enabled = await wd("GET", `/session/${sid}/element/${el}/enabled`);
    if (enabled) break;
    await sleep(200);
  }
  await wd("POST", `/session/${sid}/element/${el}/click`, {});
}
const btn = (text) => `//button[contains(normalize-space(.), "${text}")]`;
async function exec(script, args = []) {
  return wd("POST", `/session/${sid}/execute/sync`, { script, args });
}
async function screenshot(name) {
  const b64 = await wd("GET", `/session/${sid}/screenshot`);
  writeFileSync(join(ROOT, "docs/images", `${name}.png`), Buffer.from(b64, "base64"));
}
async function home() {
  try { await click(btn("Back to tools")); } catch { /* already home */ }
  await waitFor("//h1[contains(., 'What do you want to make?')]");
}
async function waitDone(ms = 120000) {
  await waitFor("//h2[@id='modal-title' and (contains(., 'Done!') or contains(., 'did not work') or contains(., 'Cancelled'))]", ms);
  const title = await exec("return document.getElementById('modal-title').textContent");
  const body = await exec("return document.querySelector('.modal').innerText");
  await click(btn("OK"));
  return { title, body };
}

async function test(name, fn) {
  const t0 = Date.now();
  try {
    await fn();
    results.push({ name, ok: true, ms: Date.now() - t0 });
    console.log(`ok   ${name} (${Date.now() - t0} ms)`);
  } catch (e) {
    results.push({ name, ok: false, ms: Date.now() - t0, error: String(e) });
    try {
      const b64 = await wd("GET", `/session/${sid}/screenshot`);
      writeFileSync(join(ROOT, "tests/reports", `fail-${name.replace(/[^a-z0-9]+/gi, "-")}.png`), Buffer.from(b64, "base64"));
    } catch { /* no session */ }
    console.log(`FAIL ${name}: ${e}`);
    try {
      const text = await wd("POST", `/session/${sid}/execute/sync`, { script: "return document.body.innerText", args: [] });
      console.log(`  page text: ${String(text).replace(/\s+/g, " ").slice(0, 600)}`);
    } catch { /* no session */ }
    try { await home(); } catch { /* ignore */ }
  }
}
function assert(c, msg) {
  if (!c) throw new Error(msg);
}

// ---------- fixtures ----------
for (const d of [PICKS, OUT, DATA]) execFileSync("mkdir", ["-p", d]);
const clip = join(WORK, "my clip ünï.mp4");
ffmpeg("-f", "lavfi", "-i", "testsrc2=s=640x360:r=30:d=4", "-f", "lavfi", "-i", "sine=f=440:d=4", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest", clip);
const clip2 = join(WORK, "second.mp4");
ffmpeg("-f", "lavfi", "-i", "testsrc=s=640x360:r=30:d=2", "-f", "lavfi", "-i", "sine=f=660:d=2", "-c:v", "libx264", "-pix_fmt", "yuv420p", "-c:a", "aac", "-shortest", clip2);
const clip3 = join(WORK, "portrait silent.mp4");
ffmpeg("-f", "lavfi", "-i", "mandelbrot=s=360x640:r=25", "-t", "2", "-c:v", "libx264", "-pix_fmt", "yuv420p", clip3);
const long = join(WORK, "long.mp4");
ffmpeg("-f", "lavfi", "-i", "testsrc2=s=640x360:r=30:d=40", "-c:v", "libx264", "-preset", "ultrafast", long);

process.env.FRAMELARK_E2E_PICKS = PICKS;
process.env.FRAMELARK_E2E_NETLOG = NETLOG;
process.env.FRAMELARK_APP = APP;
process.env.XDG_DATA_HOME = DATA;
process.env.FRAMELARK_ALLOW_PATH_ENGINE = "1";

const driver = spawn("tauri-driver", ["--port", "4444"], { stdio: "ignore", env: process.env });
await sleep(1500);

try {
  await startApp();
  await screenshot("home");

  await test("make a captioned 1.5x meme and export it", async () => {
    pick("videos", clip);
    const out = join(OUT, "meme.mp4");
    pick("save", out);
    await click(btn("Make a meme"));
    await click(btn("Add meme caption"));
    await waitFor("//button[contains(., 'Text: TOP TEXT')]");
    await click(btn("1.5x"));
    await waitFor("//*[contains(., 'Speed: 1.5x')]");
    await sleep(800);
    await screenshot("meme-editor");
    await click(btn("Save as new file"));
    const r = await waitDone();
    assert(r.title.includes("Done"), `job: ${r.title} ${r.body}`);
    assert(r.body.includes("Re-encoded at high quality"), "quality statement shown");
    const d = duration(out);
    assert(Math.abs(d - 4 / 1.5) < 0.1, `duration ${d}`);
    // The top caption is drawn on the picture: white pixels near the top middle.
    const st = spawnSync("ffmpeg", ["-v", "info", "-ss", "1", "-i", out, "-frames:v", "1", "-vf", "format=gray,crop=200:30:220:20,signalstats,metadata=print:key=lavfi.signalstats.YMAX", "-f", "null", "-"], { encoding: "utf8" });
    const ymax = Number(/YMAX=(\d+)/.exec(st.stderr)?.[1] ?? 0);
    assert(ymax >= 235, `caption not found in frame (YMAX ${ymax})`);
    await home();
  });

  await test("undo and redo in the editor", async () => {
    pick("videos", clip);
    await click(btn("Make a meme"));
    await click(btn("Add text"));
    await waitFor("//button[contains(., 'Text: Your text')]");
    await click(btn("Undo"));
    await gone("//button[contains(., 'Text: Your text')]");
    await click(btn("Redo"));
    await waitFor("//button[contains(., 'Text: Your text')]");
    await home();
  });

  await test("join three mismatched clips", async () => {
    pick("videos", clip, clip2, clip3);
    const out = join(OUT, "joined.mp4");
    pick("save", out);
    await click(btn("Join clips"));
    await waitFor("//li[contains(., 'Clip 3')]");
    await screenshot("join");
    await click(btn("Save as new file"));
    const r = await waitDone();
    assert(r.title.includes("Done"), r.body);
    const d = duration(out);
    assert(Math.abs(d - 8) < 0.2, `duration ${d}`);
    assert(size(out).join("x") === "640x360", `size ${size(out)}`);
    await home();
  });

  await test("split in two", async () => {
    pick("videos", clip);
    pick("folder", OUT);
    await click(btn("Cut or split"));
    await click("//label[contains(., 'Split into equal parts')]/input");
    await sleep(600);
    await screenshot("split");
    await click(btn("Choose where to save the parts"));
    const r = await waitDone();
    assert(r.title.includes("Done"), r.body);
    const parts = readdirSync(OUT).filter((f) => f.includes(" part "));
    assert(parts.length === 2, `parts ${parts}`);
    const sum = parts.reduce((a, f) => a + duration(join(OUT, f)), 0);
    assert(Math.abs(sum - 4) < 0.15, `sum ${sum}`);
    await home();
  });

  await test("convert to GIF", async () => {
    pick("videos", clip2);
    const out = join(OUT, "clip.gif");
    pick("save", out);
    await click(btn("Change format"));
    await waitFor("//select[@id='export-format']");
    await exec("const s = document.getElementById('export-format'); s.value = 'gif'; s.dispatchEvent(new Event('change', { bubbles: true }));");
    await waitFor("//*[contains(., 'GIFs have only 256 colours')]");
    await click(btn("Save as new file"));
    const r = await waitDone();
    assert(r.title.includes("Done"), r.body);
    assert(probe(out).streams[0].codec_name === "gif", "gif codec");
    await home();
  });

  await test("upscale 2x to 720p", async () => {
    pick("videos", clip2);
    const out = join(OUT, "big.mp4");
    pick("save", out);
    await click(btn("Make it bigger"));
    await click("//label[contains(., '720p')]/input");
    await click(btn("Show before and after"));
    await waitFor("//figcaption[contains(., 'After (fast)')]", 60000);
    await sleep(500);
    await screenshot("upscale");
    await click(btn("Save as new file"));
    const r = await waitDone();
    assert(r.title.includes("Done"), r.body);
    assert(size(out).join("x") === "1280x720", `size ${size(out)}`);
    await home();
  });

  await test("cancel a long job leaves no file", async () => {
    pick("videos", long);
    const out = join(OUT, "cancelled.mp4");
    pick("save", out);
    await click(btn("Make it bigger"));
    await click("//label[contains(., '4K')]/input");
    await click(btn("Save as new file"));
    await waitFor("//progress");
    await sleep(1500);
    const t0 = Date.now();
    await click(btn("Cancel"));
    await waitFor("//h2[@id='modal-title' and contains(., 'Cancelled')]", 5000);
    assert(Date.now() - t0 < 2500, `cancel took ${Date.now() - t0} ms`);
    await click(btn("OK"));
    assert(!existsSync(out), "no output");
    assert(!readdirSync(OUT).some((f) => f.endsWith(".part")), "no partial files");
    await home();
  });

  await test("recover after a forced quit", async () => {
    pick("videos", clip);
    await click(btn("Make a meme"));
    await click(btn("Add meme caption"));
    await waitFor("//button[contains(., 'Text: BOTTOM TEXT')]", 15000).catch(() => { throw new Error("caption not added before the crash"); });
    await sleep(1500); // auto-save
    // Kill the app hard, as a crash or power loss would.
    try { sh("pkill", ["-9", "-f", APP]); } catch { /* ignore */ }
    await sleep(800);
    await wd("DELETE", `/session/${sid}`).catch(() => {});
    sid = null;
    await startApp();
    await waitFor("//h2[contains(., 'closed unexpectedly')]");
    await click(btn("Restore my work"));
    await waitFor("//button[contains(., 'Text: BOTTOM TEXT')]");
    await home();
  });

  await test("help and about pages", async () => {
    await click(btn("Help"));
    await waitFor("//h2");
    await click(btn("About"));
    await waitFor("//*[contains(., 'makes no network connections')]");
    await screenshot("about");
    await home();
  });
} finally {
  await stopApp();
  driver.kill();
}

// ---------- connection monitor ----------
await sleep(500);
const logs = readdirSync(WORK).filter((f) => f.startsWith("netlog.") && !f.startsWith("netlog.env."));
// The automation channel between WebKitWebDriver and the web view (loopback,
// test harness only) is excluded; its address comes from the app's env.
const harness = new Set();
for (const f of readdirSync(WORK).filter((f) => f.startsWith("netlog.env."))) {
  for (const m of readFileSync(join(WORK, f), "utf8").matchAll(/(127\.0\.0\.1|localhost):(\d+)/g)) harness.add(m[2]);
}
console.log(`connection monitor: ${logs.length} process logs, harness ports excluded: ${[...harness].join(",") || "none"}`);
let netCalls = [];
for (const f of logs) {
  for (const line of readFileSync(join(WORK, f), "utf8").split("\n")) {
    if (!/sa_family=AF_INET6?\b/.test(line)) continue;
    const port = /htons\((\d+)\)/.exec(line)?.[1];
    const loop = /inet_addr\("127\.0\.0\.1"\)|::1/.test(line);
    if (loop && port && harness.has(port)) continue;
    netCalls.push(line.trim());
  }
}
results.push({ name: "no network connections attempted (connection monitor)", ok: logs.length > 0 && netCalls.length === 0, ms: 0, error: logs.length === 0 ? "monitor log missing" : netCalls.slice(0, 5).join("\n") });
console.log(netCalls.length === 0 && logs.length ? "ok   no network connections attempted" : `FAIL network: ${netCalls.length} calls\n${netCalls.slice(0, 5).join("\n")}`);

const report = {
  suite: "e2e",
  app: APP,
  os: `${process.platform} ${process.arch}`,
  ffmpeg: sh("ffmpeg", ["-version"]).split("\n")[0],
  passed: results.filter((r) => r.ok).length,
  failed: results.filter((r) => !r.ok).length,
  results,
};
writeFileSync(join(ROOT, "tests/reports/e2e.json"), JSON.stringify(report, null, 2));
rmSync(WORK, { recursive: true, force: true });
process.exit(report.failed ? 1 : 0);
