//! Framelark core. Four boundaries, as the design asks:
//! the UI (in /app) sends typed requests to the command layer (in the Tauri
//! crate), which validates them and calls this crate. Here, planners turn a
//! typed job into argument arrays ([`jobs`], [`export`], [`split`],
//! [`merge`], [`upscale`]), the [`runner`] executes them as child processes
//! with progress, cancel and timeouts, and [`store`] keeps projects and
//! settings. Nothing in this crate opens a network connection.

pub mod engine;
pub mod error;
pub mod export;
pub mod jobs;
pub mod log;
pub mod merge;
pub mod overlay;
pub mod probe;
pub mod process;
pub mod runner;
pub mod split;
pub mod store;
pub mod upscale;
pub mod validate;

use engine::Engine;
use error::{ErrorCode, Result};
use export::PlannedJob;
use jobs::{JobContext, JobEstimate, JobRequest};
use runner::{CancelToken, Journal};
use std::path::PathBuf;

/// Outcome of a finished job.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct JobResult {
    pub outputs: Vec<PathBuf>,
    pub estimate: JobEstimate,
    /// True when a hardware encoder failed and the job was redone in software.
    pub fell_back_to_software: bool,
    /// True when AI upscaling was unavailable and fast mode was used.
    pub fell_back_to_fast: bool,
}

/// Plan a job without running it (for the "before you export" summary).
pub fn plan(engine: &Engine, req: &JobRequest, ctx: &JobContext) -> Result<PlannedJob> {
    match req {
        JobRequest::Export(j) => {
            let info = probe::probe(engine, &j.source)?;
            export::plan_export(engine, &info, j, ctx)
        }
        JobRequest::Split(j) => {
            let info = probe::probe(engine, &j.source)?;
            split::plan_split(engine, &info, j, ctx)
        }
        JobRequest::Merge(j) => {
            let infos = j.clips.iter().map(|c| probe::probe(engine, c)).collect::<Result<Vec<_>>>()?;
            merge::plan_merge(engine, &infos, j, ctx)
        }
        JobRequest::Upscale(j) => {
            let info = probe::probe(engine, &j.source)?;
            upscale::plan_upscale(engine, &info, j, ctx)
        }
    }
}

/// Plan and run a job. If a hardware encoder fails, the job is planned again
/// with software encoding and re-run once. If AI upscaling fails because no
/// usable GPU is present, it falls back to fast mode.
pub fn execute(
    engine: &Engine,
    req: &JobRequest,
    ctx: &JobContext,
    cancel: &CancelToken,
    on_progress: runner::ProgressFn,
    journal: Option<&Journal>,
) -> Result<JobResult> {
    let planned = plan(engine, req, ctx)?;
    match runner::run(&planned.plan, cancel, on_progress, journal) {
        Ok(outputs) => Ok(JobResult { outputs, estimate: planned.estimate, fell_back_to_software: false, fell_back_to_fast: false }),
        Err(e) if retryable(e.code) && !cancel.is_cancelled() => {
            if let JobRequest::Upscale(u) = req {
                if u.mode == jobs::UpscaleMode::Ai {
                    let mut fast = u.clone();
                    fast.mode = jobs::UpscaleMode::Fast;
                    let fast_req = JobRequest::Upscale(fast);
                    let p = plan(engine, &fast_req, &JobContext { force_software: false, ..ctx.clone() })?;
                    let outputs = runner::run(&p.plan, cancel, on_progress, journal)?;
                    return Ok(JobResult { outputs, estimate: p.estimate, fell_back_to_software: false, fell_back_to_fast: true });
                }
            }
            if !planned.estimate.uses_hardware || ctx.force_software {
                return Err(e);
            }
            let sw_ctx = JobContext { force_software: true, ..ctx.clone() };
            let p = plan(engine, req, &sw_ctx)?;
            let outputs = runner::run(&p.plan, cancel, on_progress, journal)?;
            Ok(JobResult { outputs, estimate: p.estimate, fell_back_to_software: true, fell_back_to_fast: false })
        }
        Err(e) => Err(e),
    }
}

fn retryable(code: ErrorCode) -> bool {
    matches!(code, ErrorCode::EngineFailed | ErrorCode::NotEnoughMemory | ErrorCode::UpscaleUnavailable)
}
