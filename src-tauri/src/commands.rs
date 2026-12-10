//! Commands the page may call. Each one validates its input; none accepts a
//! command string, and none touches a path the person has not granted.

use crate::State;
use framelark_core::engine::{file_url, input_args, os, Engine, InputKind};
use framelark_core::error::{AppError, ErrorCode, Result};
use framelark_core::jobs::*;
use framelark_core::probe::{probe, MediaInfo};
use framelark_core::process::run_capture;
use framelark_core::runner::{CancelToken, Progress};
use framelark_core::store::{read_json, write_json, Settings};
use serde::Serialize;
use std::path::{Path, PathBuf};
use std::time::Duration;
use tauri::{AppHandle, Emitter, Manager};
use tauri_plugin_dialog::DialogExt;

/// End-to-end tests cannot click native file dialogs. In debug builds only,
/// when FRAMELARK_E2E_PICKS names a folder, a dialog returns the paths
/// listed in `<folder>/<kind>.txt` instead of opening. Release builds do not
/// contain this code.
#[cfg(debug_assertions)]
fn e2e_pick(kind: &str) -> Option<Vec<PathBuf>> {
    let dir = std::env::var_os("FRAMELARK_E2E_PICKS")?;
    let text = std::fs::read_to_string(Path::new(&dir).join(format!("{kind}.txt"))).ok()?;
    Some(text.lines().filter(|l| !l.trim().is_empty()).map(PathBuf::from).collect())
}
#[cfg(not(debug_assertions))]
fn e2e_pick(_kind: &str) -> Option<Vec<PathBuf>> {
    None
}

const VIDEO_EXTS: &[&str] = &["mp4", "mov", "mkv", "avi", "webm", "m4v", "gif", "MP4", "MOV", "MKV", "AVI", "WEBM", "M4V", "GIF"];

/// The media engine. Right after launch it may still be testing encoders
/// (a few seconds); a command that arrives then (a drop, or restoring work
/// after a crash) waits for it instead of failing.
fn engine(state: &State) -> Result<Engine> {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(60);
    loop {
        if let Some(e) = state.engine.read().unwrap().as_ref() {
            return Ok(e.clone());
        }
        if let Some(err) = state.engine_error.read().unwrap().as_ref() {
            return Err(err.clone());
        }
        if std::time::Instant::now() > deadline {
            return Err(AppError::with(ErrorCode::EngineMissing, "start-up timed out"));
        }
        std::thread::sleep(std::time::Duration::from_millis(50));
    }
}

#[derive(Serialize)]
pub struct AppInfo {
    pub version: String,
    pub engine_ready: bool,
    pub engine_error: Option<AppError>,
    pub ffmpeg_version: String,
    pub encoders: Vec<String>,
    pub hardware_encoding: bool,
    pub ai_upscale: bool,
    pub crashed_last_time: bool,
    pub recovery: Option<serde_json::Value>,
    pub settings: Settings,
    pub os: String,
}

#[tauri::command]
pub fn app_info(app: AppHandle, state: tauri::State<State>) -> AppInfo {
    let e = state.engine.read().unwrap().clone();
    let recovery = state.dirs.load_recovery();
    if let Some(r) = &recovery {
        // The recovered project's files were granted before the crash.
        grant_project_files(&app, state.inner(), r);
    }
    AppInfo {
        version: app.package_info().version.to_string(),
        engine_ready: e.is_some(),
        engine_error: state.engine_error.read().unwrap().clone(),
        ffmpeg_version: e.as_ref().map(|e| e.caps.ffmpeg_version.clone()).unwrap_or_default(),
        encoders: e.as_ref().map(|e| e.caps.video_encoders.iter().map(|v| v.name.clone()).collect()).unwrap_or_default(),
        hardware_encoding: e.as_ref().is_some_and(|e| e.caps.video_encoders.iter().any(|v| v.hardware)),
        ai_upscale: e.as_ref().is_some_and(|e| e.caps.upscaler_available),
        crashed_last_time: state.crashed_last_time,
        recovery,
        settings: state.dirs.load_settings(),
        os: std::env::consts::OS.into(),
    }
}

/// Grant and inspect videos. Returns one entry per file: info or an error.
fn open_paths(app: &AppHandle, state: &State, paths: Vec<PathBuf>) -> Vec<std::result::Result<MediaInfo, (String, AppError)>> {
    let eng = engine(state);
    paths
        .into_iter()
        .take(200)
        .map(|p| {
            let name = p.file_name().map(|n| n.to_string_lossy().into_owned()).unwrap_or_default();
            let eng = eng.as_ref().map_err(|e| (name.clone(), e.clone()))?;
            let info = probe(eng, &p).map_err(|e| (name.clone(), e))?;
            state.grants.lock().unwrap().add_source(info.path.clone());
            let _ = app.asset_protocol_scope().allow_file(&info.path);
            state.logger.log(&format!("opened container={} codec={}", info.container, info.video.as_ref().map(|v| v.codec.as_str()).unwrap_or("none")));
            Ok(info)
        })
        .collect()
}

#[derive(Serialize)]
pub struct Opened {
    pub files: Vec<MediaInfo>,
    pub errors: Vec<OpenError>,
}

#[derive(Serialize)]
pub struct OpenError {
    pub file_name: String,
    pub error: AppError,
}

fn split_opened(v: Vec<std::result::Result<MediaInfo, (String, AppError)>>) -> Opened {
    let mut o = Opened { files: vec![], errors: vec![] };
    for r in v {
        match r {
            Ok(m) => o.files.push(m),
            Err((file_name, error)) => o.errors.push(OpenError { file_name, error }),
        }
    }
    o
}

pub fn handle_drop(app: &AppHandle, paths: Vec<PathBuf>) {
    let Some(state) = app.try_state::<State>() else { return };
    let state: State = state.inner().clone();
    // Images dropped on the editor become overlay candidates.
    let (images, videos): (Vec<PathBuf>, Vec<PathBuf>) = paths.into_iter().partition(|p| {
        matches!(p.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()).as_deref(), Some("png" | "jpg" | "jpeg"))
    });
    let mut granted_images = Vec::new();
    for p in images {
        if let Ok(c) = framelark_core::validate::validate_image(&p) {
            state.grants.lock().unwrap().add_image(c.clone());
            let _ = app.asset_protocol_scope().allow_file(&c);
            granted_images.push(c);
        }
    }
    let opened = split_opened(open_paths(app, &state, videos));
    let _ = app.emit("files-dropped", serde_json::json!({ "videos": opened, "images": granted_images }));
}

#[tauri::command]
pub async fn pick_videos(app: AppHandle, state: tauri::State<'_, State>, multiple: bool) -> Result<Opened> {
    let st: State = state.inner().clone();
    if let Some(p) = e2e_pick("videos") {
        return Ok(split_opened(open_paths(&app, &st, p)));
    }
    let mut d = app.dialog().file().add_filter("Videos", VIDEO_EXTS).set_title("Choose a video");
    if let Some(f) = st.dirs.load_settings().last_folder {
        d = d.set_directory(f);
    }
    let picked = if multiple {
        d.blocking_pick_files().unwrap_or_default()
    } else {
        d.blocking_pick_file().into_iter().collect()
    };
    let paths: Vec<PathBuf> = picked.into_iter().filter_map(|f| f.into_path().ok()).collect();
    Ok(split_opened(open_paths(&app, &st, paths)))
}

#[tauri::command]
pub async fn pick_images(app: AppHandle, state: tauri::State<'_, State>) -> Result<Vec<PathBuf>> {
    if let Some(ps) = e2e_pick("images") {
        let mut out = Vec::new();
        for p in ps {
            let c = framelark_core::validate::validate_image(&p)?;
            state.grants.lock().unwrap().add_image(c.clone());
            let _ = app.asset_protocol_scope().allow_file(&c);
            out.push(c);
        }
        return Ok(out);
    }
    let picked = app
        .dialog()
        .file()
        .add_filter("Pictures", &["png", "jpg", "jpeg", "gif", "PNG", "JPG", "JPEG", "GIF"])
        .set_title("Choose a picture")
        .blocking_pick_files()
        .unwrap_or_default();
    let mut out = Vec::new();
    for f in picked {
        let Ok(p) = f.into_path() else { continue };
        let c = framelark_core::validate::validate_image(&p)?;
        state.grants.lock().unwrap().add_image(c.clone());
        let _ = app.asset_protocol_scope().allow_file(&c);
        out.push(c);
    }
    Ok(out)
}

#[derive(Serialize)]
pub struct PickedOutput {
    pub path: PathBuf,
    /// The system dialog already asked "Replace?" and the person said yes.
    pub replace_confirmed: bool,
}

#[tauri::command]
pub async fn pick_output_file(app: AppHandle, state: tauri::State<'_, State>, suggested_name: String, format: Format) -> Result<Option<PickedOutput>> {
    let st: State = state.inner().clone();
    let name: String = suggested_name.chars().filter(|c| !c.is_control() && !"/\\:*?\"<>|".contains(*c)).take(150).collect();
    let mut d = app
        .dialog()
        .file()
        .set_title("Save the new file")
        .set_file_name(format!("{}.{}", if name.trim().is_empty() { "framelark" } else { name.trim() }, format.ext()))
        .add_filter(format.ext().to_uppercase(), &[format.ext()]);
    let settings = st.dirs.load_settings();
    if let Some(f) = &settings.last_folder {
        d = d.set_directory(f);
    }
    let mut p = if let Some(ps) = e2e_pick("save") {
        let Some(p) = ps.into_iter().next() else { return Ok(None) };
        p
    } else {
        let Some(fp) = d.blocking_save_file() else { return Ok(None) };
        fp.into_path().map_err(|_| AppError::new(ErrorCode::PathInvalid))?
    };
    if p.extension().and_then(|e| e.to_str()).map(|e| e.to_ascii_lowercase()) != Some(format.ext().into()) {
        p.set_extension(format.ext());
    }
    framelark_core::validate::check_path_shape(&p)?;
    let parent = p.parent().ok_or_else(|| AppError::new(ErrorCode::OutputFolderMissing))?;
    let parent = std::fs::canonicalize(parent).map_err(|_| AppError::new(ErrorCode::OutputFolderMissing))?;
    let p = parent.join(p.file_name().unwrap());
    let existed = p.exists();
    st.grants.lock().unwrap().add_output_file(p.clone());
    let mut s = settings;
    s.last_folder = Some(parent);
    let _ = st.dirs.save_settings(&s);
    Ok(Some(PickedOutput { path: p, replace_confirmed: existed }))
}

#[tauri::command]
pub async fn pick_output_folder(app: AppHandle, state: tauri::State<'_, State>) -> Result<Option<PathBuf>> {
    let st: State = state.inner().clone();
    let mut d = app.dialog().file().set_title("Choose a folder for the parts");
    if let Some(f) = st.dirs.load_settings().last_folder {
        d = d.set_directory(f);
    }
    let p = if let Some(ps) = e2e_pick("folder") {
        let Some(p) = ps.into_iter().next() else { return Ok(None) };
        p
    } else {
        let Some(fp) = d.blocking_pick_folder() else { return Ok(None) };
        fp.into_path().map_err(|_| AppError::new(ErrorCode::PathInvalid))?
    };
    let c = std::fs::canonicalize(&p).map_err(|e| AppError::from_io(&e))?;
    st.grants.lock().unwrap().add_output_folder(c.clone());
    let mut s = st.dirs.load_settings();
    s.last_folder = Some(c.clone());
    let _ = st.dirs.save_settings(&s);
    Ok(Some(c))
}

#[tauri::command]
pub async fn probe_granted(state: tauri::State<'_, State>, path: PathBuf) -> Result<MediaInfo> {
    state.grants.lock().unwrap().check_source(&path)?;
    probe(&engine(&state)?, &path)
}

fn own_image_dirs(app: &AppHandle, state: &State) -> Vec<PathBuf> {
    let mut v = vec![state.dirs.temp_root()];
    if let Ok(r) = app.path().resource_dir() {
        v.push(r.join("stickers"));
    }
    v
}

/// Check every path in a request against the grants. Returns the folder the
/// job may write into.
fn authorize(app: &AppHandle, state: &State, req: &mut JobRequest) -> Result<PathBuf> {
    let g = state.grants.lock().unwrap();
    let own = own_image_dirs(app, state);
    match req {
        JobRequest::Export(j) => {
            g.check_source(&j.source)?;
            for o in &j.overlays {
                g.check_image(&o.image, &own)?;
            }
            g.check_output_file(&j.output.path)
        }
        JobRequest::Split(j) => {
            g.check_source(&j.source)?;
            g.check_output_folder(&j.output_folder)
        }
        JobRequest::Merge(j) => {
            for c in &j.clips {
                g.check_source(c)?;
            }
            g.check_output_file(&j.output.path)
        }
        JobRequest::Upscale(j) => {
            g.check_source(&j.source)?;
            g.check_output_file(&j.output.path)
        }
    }
}

fn new_ctx(state: &State, folder: Option<PathBuf>) -> Result<JobContext> {
    let id = uuid::Uuid::new_v4().simple().to_string();
    Ok(JobContext { temp_dir: state.dirs.temp_root().join(format!("job-{id}")), job_id: id, allowed_output_folder: folder, force_software: false })
}

/// The "before you export" summary: quality statement, size, warnings. Runs
/// the real planner against a stand-in output in the temp folder.
#[tauri::command]
pub async fn estimate_job(app: AppHandle, state: tauri::State<'_, State>, mut job: JobRequest) -> Result<JobEstimate> {
    let st: State = state.inner().clone();
    {
        let g = st.grants.lock().unwrap();
        let own = own_image_dirs(&app, &st);
        match &job {
            JobRequest::Export(j) => {
                g.check_source(&j.source)?;
                for o in &j.overlays {
                    g.check_image(&o.image, &own)?;
                }
            }
            JobRequest::Split(j) => g.check_source(&j.source)?,
            JobRequest::Merge(j) => {
                for c in &j.clips {
                    g.check_source(c)?;
                }
            }
            JobRequest::Upscale(j) => g.check_source(&j.source)?,
        }
    }
    let scratch = st.dirs.temp_root().join(format!("estimate-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&scratch)?;
    let set_out = |o: &mut OutputSettings| {
        o.path = scratch.join(format!("estimate.{}", o.format.ext()));
        o.overwrite_confirmed = true;
    };
    match &mut job {
        JobRequest::Export(j) => set_out(&mut j.output),
        JobRequest::Merge(j) => set_out(&mut j.output),
        JobRequest::Upscale(j) => set_out(&mut j.output),
        JobRequest::Split(j) => {
            j.output_folder = scratch.clone();
            j.overwrite_confirmed = true;
        }
    }
    let eng = engine(&st)?;
    let ctx = new_ctx(&st, None)?;
    let r = framelark_core::plan(&eng, &job, &ctx).map(|p| p.estimate);
    let _ = std::fs::remove_dir_all(&scratch);
    let _ = std::fs::remove_dir_all(&ctx.temp_dir);
    r
}

#[derive(Serialize, Clone)]
struct JobEvent<'a, T: Serialize> {
    id: &'a str,
    #[serde(flatten)]
    body: T,
}

#[tauri::command]
pub async fn start_job(app: AppHandle, state: tauri::State<'_, State>, mut job: JobRequest) -> Result<String> {
    let st: State = state.inner().clone();
    let folder = authorize(&app, &st, &mut job)?;
    let eng = engine(&st)?;
    let ctx = new_ctx(&st, Some(folder))?;
    let id = ctx.job_id.clone();
    let cancel = CancelToken::new();
    st.jobs.lock().unwrap().insert(id.clone(), cancel.clone());
    let kind = match &job {
        JobRequest::Export(_) => "export",
        JobRequest::Split(_) => "split",
        JobRequest::Merge(_) => "merge",
        JobRequest::Upscale(_) => "upscale",
    };
    st.logger.log(&format!("job start kind={kind}"));
    let app2 = app.clone();
    std::thread::spawn(move || {
        let started = std::time::Instant::now();
        let jid = ctx.job_id.clone();
        let progress = |p: Progress| {
            let _ = app2.emit("job-progress", JobEvent { id: &jid, body: p });
        };
        let res = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| {
            framelark_core::execute(&eng, &job, &ctx, &cancel, &progress, Some(&st.journal))
        }))
        .unwrap_or_else(|_| Err(AppError::new(ErrorCode::Internal)));
        let _ = std::fs::remove_dir_all(&ctx.temp_dir);
        st.jobs.lock().unwrap().remove(&jid);
        match res {
            Ok(r) => {
                st.logger.log(&format!("job done kind={kind} secs={:.1} sw_fallback={} fast_fallback={}", started.elapsed().as_secs_f64(), r.fell_back_to_software, r.fell_back_to_fast));
                let _ = app2.emit("job-done", JobEvent { id: &jid, body: r });
            }
            Err(e) => {
                st.logger.log(&format!("job failed kind={kind} code={:?}", e.code));
                let _ = app2.emit("job-failed", JobEvent { id: &jid, body: e });
            }
        }
    });
    Ok(id)
}

#[tauri::command]
pub fn cancel_job(state: tauri::State<State>, id: String) -> bool {
    if let Some(c) = state.jobs.lock().unwrap().get(&id) {
        c.cancel();
        true
    } else {
        false
    }
}

/// A caption rendered by the page (raw PNG bytes in the request body). Saved
/// in the private temp folder and returned as a path for an overlay.
#[tauri::command]
pub fn save_caption_png(state: tauri::State<State>, request: tauri::ipc::Request) -> Result<PathBuf> {
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err(AppError::with(ErrorCode::OverlayInvalid, "body"));
    };
    if bytes.len() < 8 || bytes.len() > 40 * 1024 * 1024 || &bytes[..8] != b"\x89PNG\r\n\x1a\n" {
        return Err(AppError::with(ErrorCode::OverlayInvalid, "png"));
    }
    let dir = state.dirs.temp_root().join("captions");
    std::fs::create_dir_all(&dir)?;
    let p = dir.join(format!("caption-{}.png", uuid::Uuid::new_v4().simple()));
    std::fs::write(&p, bytes)?;
    Ok(p)
}

/// Some files (MKV, AVI, HEVC on Windows…) cannot be played by the system
/// web view. Make a small H.264 stand-in for the preview only.
#[tauri::command]
pub async fn preview_proxy(state: tauri::State<'_, State>, path: PathBuf) -> Result<PathBuf> {
    let st: State = state.inner().clone();
    st.grants.lock().unwrap().check_source(&path)?;
    let eng = engine(&st)?;
    let dir = st.dirs.temp_root().join("proxies");
    std::fs::create_dir_all(&dir)?;
    let out = dir.join(format!("proxy-{}.mp4", uuid::Uuid::new_v4().simple()));
    let job = JobRequest::Export(ExportJob {
        source: path,
        trim: None,
        speed: None,
        overlays: vec![],
        fast_cut: false,
        output: OutputSettings {
            path: out,
            format: Format::Mp4,
            quality: Quality::Small,
            max_short_side: Some(540),
            strip_metadata: true,
            overwrite_confirmed: true,
            encoder: None,
            video_kbps: None,
        },
    });
    let ctx = new_ctx(&st, None)?;
    let r = framelark_core::execute(&eng, &job, &ctx, &CancelToken::new(), &|_p: Progress| {}, None)?;
    Ok(r.outputs[0].clone())
}

#[tauri::command]
pub async fn thumbnail(state: tauri::State<'_, State>, path: PathBuf, time: f64) -> Result<PathBuf> {
    let st: State = state.inner().clone();
    st.grants.lock().unwrap().check_source(&path)?;
    let eng = engine(&st)?;
    let dir = st.dirs.temp_root().join("thumbs");
    std::fs::create_dir_all(&dir)?;
    let out = dir.join(format!("thumb-{}.jpg", uuid::Uuid::new_v4().simple()));
    let t = if time.is_finite() && time >= 0.0 { time } else { 0.0 };
    let mut a = os(&["-hide_banner", "-nostdin", "-v", "error", "-ss", &fmt_num(t)]);
    a.extend(input_args(&path, InputKind::Video));
    a.extend(os(&["-frames:v", "1", "-vf", "scale=240:-2", "-f", "image2", "-update", "1", "-y"]));
    a.push(file_url(&out));
    let r = run_capture(&eng.ffmpeg, &a, Duration::from_secs(30), 0)?;
    if !r.status_ok || !out.is_file() {
        return Err(AppError::new(ErrorCode::EngineFailed));
    }
    Ok(out)
}

#[tauri::command]
pub fn upscale_targets(width: u32, height: u32) -> Vec<UpscaleTarget> {
    framelark_core::upscale::available_targets(width, height)
}

#[derive(Serialize)]
pub struct UpscalePreview {
    pub original: PathBuf,
    pub fast: PathBuf,
    pub ai: Option<PathBuf>,
}

#[tauri::command]
pub async fn upscale_preview(state: tauri::State<'_, State>, path: PathBuf, time: f64, target: UpscaleTarget) -> Result<UpscalePreview> {
    let st: State = state.inner().clone();
    st.grants.lock().unwrap().check_source(&path)?;
    let eng = engine(&st)?;
    let info = probe(&eng, &path)?;
    let dir = st.dirs.temp_root().join(format!("upscale-preview-{}", uuid::Uuid::new_v4().simple()));
    let (original, fast, ai) = framelark_core::upscale::preview(&eng, &info, time, target, &dir)?;
    Ok(UpscalePreview { original, fast, ai })
}

/// Auto-save of the open project so work survives a crash.
#[tauri::command]
pub fn save_recovery(state: tauri::State<State>, project: serde_json::Value) -> Result<()> {
    if project.to_string().len() > 4 * 1024 * 1024 {
        return Err(AppError::new(ErrorCode::ProjectInvalid));
    }
    state.dirs.save_recovery(&project)
}

#[tauri::command]
pub fn clear_recovery(state: tauri::State<State>) {
    state.dirs.clear_recovery();
}

#[tauri::command]
pub async fn save_project(app: AppHandle, project: serde_json::Value) -> Result<bool> {
    let Some(fp) = app
        .dialog()
        .file()
        .set_title("Save project")
        .set_file_name("My meme.framelark.json")
        .add_filter("Framelark project", &["json"])
        .blocking_save_file()
    else {
        return Ok(false);
    };
    let p = fp.into_path().map_err(|_| AppError::new(ErrorCode::PathInvalid))?;
    framelark_core::validate::check_path_shape(&p)?;
    write_json(&p, &serde_json::json!({ "framelark_project": framelark_core::store::PROJECT_SCHEMA, "project": project }))?;
    Ok(true)
}

/// Open a saved project. Its video and image files are granted again only if
/// they still exist and pass the same checks as a freshly picked file.
#[tauri::command]
pub async fn open_project(app: AppHandle, state: tauri::State<'_, State>) -> Result<Option<serde_json::Value>> {
    let st: State = state.inner().clone();
    let Some(fp) = app.dialog().file().set_title("Open project").add_filter("Framelark project", &["json"]).blocking_pick_file() else {
        return Ok(None);
    };
    let p = fp.into_path().map_err(|_| AppError::new(ErrorCode::PathInvalid))?;
    let v: serde_json::Value = read_json(&p)?;
    let Some(project) = v.get("project").cloned() else { return Err(AppError::new(ErrorCode::ProjectInvalid)) };
    grant_project_files(&app, &st, &project);
    Ok(Some(project))
}

pub fn grant_project_files(app: &AppHandle, st: &State, project: &serde_json::Value) {
    // Every string in the project that is an existing video or picture file
    // passing the normal checks is granted again; nothing else is.
    fn walk(v: &serde_json::Value, out: &mut Vec<String>) {
        match v {
            serde_json::Value::String(s) if s.len() < 4096 => out.push(s.clone()),
            serde_json::Value::Object(m) => m.values().for_each(|x| walk(x, out)),
            serde_json::Value::Array(a) => a.iter().for_each(|x| walk(x, out)),
            _ => {}
        }
    }
    let mut strings = Vec::new();
    walk(project, &mut strings);
    let temp = st.dirs.temp_root();
    for s in strings.into_iter().take(5000) {
        let p = PathBuf::from(&s);
        if !p.is_absolute() || p.starts_with(&temp) {
            continue;
        }
        if let Ok(c) = framelark_core::validate::validate_source(&p) {
            st.grants.lock().unwrap().add_source(c.clone());
            let _ = app.asset_protocol_scope().allow_file(&c);
        } else if let Ok(c) = framelark_core::validate::validate_image(&p) {
            st.grants.lock().unwrap().add_image(c.clone());
            let _ = app.asset_protocol_scope().allow_file(&c);
        }
    }
}

#[tauri::command]
pub fn get_settings(state: tauri::State<State>) -> Settings {
    state.dirs.load_settings()
}

#[tauri::command]
pub fn set_settings(state: tauri::State<State>, settings: Settings) -> Result<()> {
    let mut s = settings;
    // The page cannot choose the remembered folder; only dialogs set it.
    s.last_folder = state.dirs.load_settings().last_folder;
    if !matches!(s.theme.as_str(), "system" | "light" | "dark") {
        s.theme = "system".into();
    }
    state.dirs.save_settings(&s)
}

#[tauri::command]
pub fn clear_logs(state: tauri::State<State>) {
    state.logger.clear();
}

#[derive(Serialize)]
pub struct Sticker {
    pub name: String,
    pub path: PathBuf,
}

/// Stickers bundled with the app (original artwork, same licence as the app).
#[tauri::command]
pub fn sticker_paths(app: AppHandle) -> Vec<Sticker> {
    let Ok(r) = app.path().resource_dir() else { return vec![] };
    let dir = r.join("stickers");
    let _ = app.asset_protocol_scope().allow_directory(&dir, false);
    let mut v: Vec<Sticker> = std::fs::read_dir(&dir)
        .map(|rd| {
            rd.flatten()
                .map(|e| e.path())
                .filter(|p| p.extension().and_then(|e| e.to_str()) == Some("png"))
                .map(|p| Sticker { name: p.file_stem().unwrap().to_string_lossy().replace('-', " "), path: p })
                .collect()
        })
        .unwrap_or_default();
    v.sort_by(|a, b| a.name.cmp(&b.name));
    v
}

#[allow(dead_code)]
fn _assert_path(_: &Path) {}
