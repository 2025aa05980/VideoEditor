//! The job runner: runs a planned job (one or more child-process steps) with
//! progress, cancel, timeouts and a no-progress watchdog. Outputs are written
//! to hidden partial files and only renamed into place when every step
//! succeeded, so a failed or cancelled job never leaves a half-written file.

use crate::error::{classify_ffmpeg_stderr, AppError, ErrorCode, Result};
use crate::process::{command, drain_limited, spawn, STDERR_LIMIT};
use serde::{Deserialize, Serialize};
use std::ffi::OsString;
use std::io::{BufRead, BufReader};
use std::path::{Path, PathBuf};
use std::process::Stdio;
use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};

#[derive(Clone, Default)]
pub struct CancelToken(Arc<AtomicBool>);

impl CancelToken {
    pub fn new() -> Self {
        Self::default()
    }
    pub fn cancel(&self) {
        self.0.store(true, Ordering::SeqCst);
    }
    pub fn is_cancelled(&self) -> bool {
        self.0.load(Ordering::SeqCst)
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Progress {
    /// 0.0–1.0 over the whole job.
    pub fraction: f64,
    pub step: usize,
    pub steps: usize,
    /// Seconds left, once there is enough data to guess.
    pub eta_secs: Option<f64>,
    /// Short label key for the current step, for the UI ("encoding", "joining").
    pub label: String,
    /// For jobs done in parts (AI upscaling): which part this step belongs
    /// to and how many parts there are, so the UI can say "part 20 of 25"
    /// instead of an opaque step count.
    #[serde(default)]
    pub part: Option<usize>,
    #[serde(default)]
    pub parts: Option<usize>,
}

#[derive(Debug, Clone, Default)]
pub enum ProgressSource {
    /// FFmpeg `-progress pipe:1` output; value is the expected output
    /// duration in seconds.
    Ffmpeg { expected_secs: f64 },
    /// Count files appearing in a folder (used for frame-by-frame upscaling).
    DirCount { dir: PathBuf, total: u64 },
    /// No progress information; the step counts as done when it exits.
    #[default]
    None,
}

#[derive(Debug, Clone, Default)]
pub struct Step {
    pub program: PathBuf,
    pub args: Vec<OsString>,
    pub progress: ProgressSource,
    /// Relative share of total job time.
    pub weight: f64,
    pub label: String,
    /// Seconds without any progress before the step is treated as hung.
    pub stall_secs: u64,
    /// Folders/files of intermediates to delete once this step succeeds
    /// (keeps disk use bounded for long frame-by-frame jobs).
    pub cleanup_after: Vec<PathBuf>,
    /// (part, parts) when the job is split into parts, 1-based.
    pub part: Option<(usize, usize)>,
}

/// A final output and the hidden partial file the steps write to.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct OutputFile {
    pub final_path: PathBuf,
    pub partial_path: PathBuf,
}

impl OutputFile {
    pub fn for_final(final_path: &Path, job_id: &str) -> OutputFile {
        let name = final_path.file_name().and_then(|n| n.to_str()).unwrap_or("output");
        let partial = final_path.with_file_name(format!(".{name}.{job_id}.part"));
        OutputFile { final_path: final_path.to_path_buf(), partial_path: partial }
    }
}

#[derive(Debug, Clone)]
pub struct Plan {
    pub steps: Vec<Step>,
    pub outputs: Vec<OutputFile>,
    /// Private temp folder for intermediates; removed when the job ends.
    pub temp_dir: Option<PathBuf>,
    /// Hard limit on total run time.
    pub timeout: Duration,
    /// Sources that must still exist and be unchanged at the end.
    pub sources: Vec<(PathBuf, u64)>,
}

pub type ProgressFn<'a> = &'a (dyn Fn(Progress) + Send + Sync);

/// Records in-flight partial files so they can be removed after a crash or
/// power loss on the next start.
#[derive(Debug, Clone)]
pub struct Journal {
    path: PathBuf,
    lock: Arc<Mutex<()>>,
}

impl Journal {
    pub fn new(path: PathBuf) -> Self {
        Journal { path, lock: Arc::new(Mutex::new(())) }
    }
    fn read(&self) -> Vec<PathBuf> {
        std::fs::read_to_string(&self.path)
            .ok()
            .and_then(|s| serde_json::from_str(&s).ok())
            .unwrap_or_default()
    }
    fn write(&self, v: &[PathBuf]) {
        let _ = crate::store::atomic_write(&self.path, serde_json::to_string(v).unwrap_or_default().as_bytes());
    }
    pub fn add(&self, paths: &[PathBuf]) {
        let _g = self.lock.lock().unwrap();
        let mut v = self.read();
        v.extend(paths.iter().cloned());
        self.write(&v);
    }
    pub fn remove(&self, paths: &[PathBuf]) {
        let _g = self.lock.lock().unwrap();
        let v: Vec<PathBuf> = self.read().into_iter().filter(|p| !paths.contains(p)).collect();
        self.write(&v);
    }
    /// Delete partial files left by a crashed run. Only removes files whose
    /// name has our `.part` shape, never anything else.
    pub fn recover(&self) -> usize {
        let _g = self.lock.lock().unwrap();
        let mut n = 0;
        for p in self.read() {
            let ok_name = p.file_name().and_then(|f| f.to_str()).is_some_and(|f| f.starts_with('.') && f.ends_with(".part"));
            if ok_name && std::fs::remove_file(&p).is_ok() {
                n += 1;
            }
        }
        self.write(&[]);
        n
    }
}

/// Run a plan to completion. On any failure all partial outputs and the temp
/// folder are removed.
pub fn run(plan: &Plan, cancel: &CancelToken, on_progress: ProgressFn, journal: Option<&Journal>) -> Result<Vec<PathBuf>> {
    let partials: Vec<PathBuf> = plan.outputs.iter().map(|o| o.partial_path.clone()).collect();
    if let Some(j) = journal {
        j.add(&partials);
    }
    let result = run_steps(plan, cancel, on_progress).and_then(|_| {
        check_sources(plan)?;
        finalize(plan)
    });
    if result.is_err() {
        for p in &partials {
            let _ = std::fs::remove_file(p);
        }
    }
    if let Some(t) = &plan.temp_dir {
        let _ = std::fs::remove_dir_all(t);
    }
    if let Some(j) = journal {
        j.remove(&partials);
    }
    result
}

fn check_sources(plan: &Plan) -> Result<()> {
    for (p, size) in &plan.sources {
        match std::fs::metadata(p) {
            Ok(m) if m.len() == *size => {}
            _ => return Err(AppError::new(ErrorCode::SourceChanged)),
        }
    }
    Ok(())
}

fn finalize(plan: &Plan) -> Result<Vec<PathBuf>> {
    let mut done = Vec::new();
    for o in &plan.outputs {
        let meta = std::fs::metadata(&o.partial_path).map_err(|_| AppError::with(ErrorCode::EngineFailed, "no output"))?;
        if meta.len() == 0 {
            return Err(AppError::with(ErrorCode::EngineFailed, "empty output"));
        }
    }
    for o in &plan.outputs {
        std::fs::rename(&o.partial_path, &o.final_path).map_err(|e| AppError::from_io(&e))?;
        done.push(o.final_path.clone());
    }
    Ok(done)
}

fn run_steps(plan: &Plan, cancel: &CancelToken, on_progress: ProgressFn) -> Result<()> {
    let total_weight: f64 = plan.steps.iter().map(|s| s.weight.max(0.0)).sum::<f64>().max(1e-9);
    let started = Instant::now();
    let mut done_weight = 0.0;
    let steps = plan.steps.len();
    for (i, step) in plan.steps.iter().enumerate() {
        let base = done_weight / total_weight;
        let share = step.weight.max(0.0) / total_weight;
        let report = |f: f64| {
            let fraction = (base + share * f.clamp(0.0, 1.0)).clamp(0.0, 1.0);
            let elapsed = started.elapsed().as_secs_f64();
            let eta = if fraction > 0.02 && elapsed > 1.0 { Some(elapsed / fraction - elapsed) } else { None };
            on_progress(Progress {
                fraction,
                step: i + 1,
                steps,
                eta_secs: eta,
                label: step.label.clone(),
                part: step.part.map(|p| p.0),
                parts: step.part.map(|p| p.1),
            });
        };
        report(0.0);
        run_step(step, cancel, &report, plan.timeout.saturating_sub(started.elapsed()))?;
        for p in &step.cleanup_after {
            let _ = if p.is_dir() { std::fs::remove_dir_all(p) } else { std::fs::remove_file(p) };
        }
        done_weight += step.weight.max(0.0);
        report(1.0);
    }
    Ok(())
}

fn run_step(step: &Step, cancel: &CancelToken, report: &dyn Fn(f64), timeout: Duration) -> Result<()> {
    if cancel.is_cancelled() {
        return Err(AppError::new(ErrorCode::Cancelled));
    }
    let mut cmd = command(&step.program, &step.args);
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = spawn(&mut cmd)?;
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();

    // Progress in micro-units (fraction * 1e6) plus a "last change" tick so
    // the watchdog can see stalls.
    let prog = Arc::new(AtomicU64::new(0));
    let ticks = Arc::new(AtomicU64::new(0));
    let reader = {
        let prog = prog.clone();
        let ticks = ticks.clone();
        let source = step.progress.clone();
        std::thread::spawn(move || {
            let mut br = BufReader::new(stdout);
            let mut line = String::new();
            loop {
                line.clear();
                match br.read_line(&mut line) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {}
                }
                if line.len() > 512 {
                    continue;
                }
                ticks.fetch_add(1, Ordering::Relaxed);
                if let ProgressSource::Ffmpeg { expected_secs } = &source {
                    if let Some(f) = parse_ffmpeg_progress(&line, *expected_secs) {
                        prog.store((f * 1e6) as u64, Ordering::Relaxed);
                    }
                }
            }
        })
    };
    let err_reader = {
        let ticks = ticks.clone();
        std::thread::spawn(move || {
            // Count stderr activity as liveness too (the upscaler logs there).
            let mut buf = Vec::new();
            let mut r = BufReader::new(stderr);
            let mut chunk = Vec::new();
            loop {
                chunk.clear();
                match r.read_until(b'\n', &mut chunk) {
                    Ok(0) | Err(_) => break,
                    Ok(_) => {
                        ticks.fetch_add(1, Ordering::Relaxed);
                        if buf.len() < STDERR_LIMIT {
                            buf.extend_from_slice(&chunk[..chunk.len().min(STDERR_LIMIT - buf.len())]);
                        }
                    }
                }
            }
            let _ = drain_limited(r, 0);
            String::from_utf8_lossy(&buf).into_owned()
        })
    };

    let start = Instant::now();
    let mut last_tick = 0u64;
    let mut last_change = Instant::now();
    let mut last_reported = u64::MAX;
    let mut last_dircount = 0u64;
    let outcome: Result<bool> = loop {
        if cancel.is_cancelled() {
            let _ = child.kill();
            let _ = child.wait();
            break Err(AppError::new(ErrorCode::Cancelled));
        }
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status.success()),
            Ok(None) => {}
            Err(e) => break Err(AppError::from_io(&e)),
        }
        if let ProgressSource::DirCount { dir, total } = &step.progress {
            let n = std::fs::read_dir(dir).map(|d| d.count() as u64).unwrap_or(0);
            if n != last_dircount {
                last_dircount = n;
                ticks.fetch_add(1, Ordering::Relaxed);
                prog.store(((n as f64 / (*total).max(1) as f64).min(1.0) * 1e6) as u64, Ordering::Relaxed);
            }
        }
        let t = ticks.load(Ordering::Relaxed);
        if t != last_tick {
            last_tick = t;
            last_change = Instant::now();
        }
        let p = prog.load(Ordering::Relaxed);
        if p != last_reported {
            last_reported = p;
            report(p as f64 / 1e6);
        }
        if start.elapsed() > timeout {
            let _ = child.kill();
            let _ = child.wait();
            break Err(AppError::new(ErrorCode::TimedOut));
        }
        if last_change.elapsed() > Duration::from_secs(step.stall_secs) {
            let _ = child.kill();
            let _ = child.wait();
            break Err(AppError::new(ErrorCode::Stalled));
        }
        std::thread::sleep(Duration::from_millis(50));
    };
    let _ = reader.join();
    let stderr_text = err_reader.join().unwrap_or_default();
    match outcome {
        Ok(true) => Ok(()),
        Ok(false) => {
            if stderr_text.contains("File size limit") || stderr_text.to_ascii_lowercase().contains("filesize limit") {
                return Err(AppError::new(ErrorCode::OutputTooLarge));
            }
            Err(classify_ffmpeg_stderr(&stderr_text))
        }
        Err(e) => Err(e),
    }
}

/// Parse one line of FFmpeg `-progress` output into a 0–1 fraction.
pub fn parse_ffmpeg_progress(line: &str, expected_secs: f64) -> Option<f64> {
    let line = line.trim();
    if line == "progress=end" {
        return Some(1.0);
    }
    // Despite its name, FFmpeg reports out_time_ms in microseconds too.
    let v = line.strip_prefix("out_time_us=").or_else(|| line.strip_prefix("out_time_ms="))?;
    let us = v.parse::<i64>().ok()?;
    if expected_secs <= 0.0 || us < 0 {
        return None;
    }
    Some((us as f64 / 1e6 / expected_secs).clamp(0.0, 1.0))
}

/// Standard progress/logging arguments for FFmpeg steps.
pub fn ffmpeg_prelude() -> Vec<OsString> {
    crate::engine::os(&["-hide_banner", "-nostdin", "-v", "error", "-progress", "pipe:1", "-nostats", "-max_alloc", "4000000000"])
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn progress_parsing() {
        assert_eq!(parse_ffmpeg_progress("out_time_us=5000000", 10.0), Some(0.5));
        assert_eq!(parse_ffmpeg_progress("out_time_ms=20000000\n", 10.0), Some(1.0));
        assert_eq!(parse_ffmpeg_progress("progress=end", 10.0), Some(1.0));
        assert_eq!(parse_ffmpeg_progress("out_time_us=N/A", 10.0), None);
        assert_eq!(parse_ffmpeg_progress("frame=10", 10.0), None);
    }

    #[test]
    fn partial_names_are_hidden_and_tagged() {
        let o = OutputFile::for_final(Path::new("/out/my meme.mp4"), "abc");
        assert_eq!(o.partial_path, PathBuf::from("/out/.my meme.mp4.abc.part"));
    }

    #[test]
    fn journal_recovers_only_part_files() {
        let d = tempfile::tempdir().unwrap();
        let j = Journal::new(d.path().join("journal.json"));
        let part = d.path().join(".x.mp4.1.part");
        let other = d.path().join("keep.mp4");
        std::fs::write(&part, b"1").unwrap();
        std::fs::write(&other, b"1").unwrap();
        j.add(&[part.clone(), other.clone()]);
        assert_eq!(j.recover(), 1);
        assert!(!part.exists());
        assert!(other.exists());
    }
}
