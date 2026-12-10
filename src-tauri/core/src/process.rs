//! Child-process helpers. Every external program is started with an argument
//! array (never a shell string), with no console window on Windows, with
//! stdin closed, and with a hard timeout.

use crate::error::{AppError, ErrorCode, Result};
use std::ffi::OsString;
use std::io::Read;
use std::path::Path;
use std::process::{Child, Command, Stdio};
use std::time::{Duration, Instant};

/// Keep at most this much of a child's stderr in memory.
pub const STDERR_LIMIT: usize = 64 * 1024;

pub fn command(program: &Path, args: &[OsString]) -> Command {
    let mut c = Command::new(program);
    c.args(args);
    c.stdin(Stdio::null());
    // A clean environment: FFmpeg reads a few env vars (for example
    // http_proxy, AV_LOG_FORCE_COLOR). Only pass what is needed to run.
    c.env_clear();
    for key in ["PATH", "SYSTEMROOT", "TEMP", "TMP", "HOME", "LANG", "VK_ICD_FILENAMES", "DYLD_LIBRARY_PATH"] {
        if let Some(v) = std::env::var_os(key) {
            c.env(key, v);
        }
    }
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        c.creation_flags(CREATE_NO_WINDOW);
    }
    c
}

pub struct Captured {
    pub status_ok: bool,
    pub stdout: Vec<u8>,
    pub stderr: String,
}

/// Read up to `limit` bytes, then keep draining so the child never blocks on
/// a full pipe.
pub fn drain_limited<R: Read>(mut r: R, limit: usize) -> Vec<u8> {
    let mut out = Vec::new();
    let mut buf = [0u8; 8192];
    loop {
        match r.read(&mut buf) {
            Ok(0) | Err(_) => break,
            Ok(n) => {
                if out.len() < limit {
                    let take = n.min(limit - out.len());
                    out.extend_from_slice(&buf[..take]);
                }
            }
        }
    }
    out
}

/// Run a short command and capture its output. Kills it after `timeout`.
pub fn run_capture(program: &Path, args: &[OsString], timeout: Duration, stdout_limit: usize) -> Result<Captured> {
    let mut cmd = command(program, args);
    cmd.stdout(Stdio::piped()).stderr(Stdio::piped());
    let mut child = spawn(&mut cmd)?;
    let out = child.stdout.take().unwrap();
    let err = child.stderr.take().unwrap();
    let t_out = std::thread::spawn(move || drain_limited(out, stdout_limit));
    let t_err = std::thread::spawn(move || drain_limited(err, STDERR_LIMIT));
    let ok = wait_timeout(&mut child, timeout)?;
    let stdout = t_out.join().unwrap_or_default();
    let stderr = String::from_utf8_lossy(&t_err.join().unwrap_or_default()).into_owned();
    Ok(Captured { status_ok: ok, stdout, stderr })
}

pub fn spawn(cmd: &mut Command) -> Result<Child> {
    cmd.spawn().map_err(|e| match e.kind() {
        std::io::ErrorKind::NotFound | std::io::ErrorKind::PermissionDenied => {
            AppError::new(ErrorCode::EngineMissing)
        }
        _ => AppError::from_io(&e),
    })
}

/// Wait for the child; kill it and return `TimedOut` if it runs too long.
pub fn wait_timeout(child: &mut Child, timeout: Duration) -> Result<bool> {
    let start = Instant::now();
    loop {
        match child.try_wait() {
            Ok(Some(status)) => return Ok(status.success()),
            Ok(None) => {
                if start.elapsed() > timeout {
                    let _ = child.kill();
                    let _ = child.wait();
                    return Err(AppError::new(ErrorCode::TimedOut));
                }
                std::thread::sleep(Duration::from_millis(20));
            }
            Err(e) => return Err(AppError::from_io(&e)),
        }
    }
}
