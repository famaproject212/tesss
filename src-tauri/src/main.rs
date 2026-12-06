//! Shell Tauri 2: jembatan IPC antara UI TypeScript dan motion_core.
//! Scaffold `tauri.conf.json` + `build.rs` dengan `npm create tauri-app` / `cargo tauri init`, lalu salin file ini.
#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use motion_core::{
    engine::{Command, Engine},
    export::{spawn_export, ExportHandle, ExportProgress, ExportSpec, FfmpegSink},
    model::Project,
    render::{render_frame, Providers, RenderOptions},
};
use std::{
    collections::HashMap,
    sync::{Arc, Mutex},
};
use tauri::{ipc::Response, State};

struct AppState {
    engine: Mutex<Engine>,
    providers: Arc<Providers>,
    exports: Mutex<HashMap<String, ExportHandle>>,
}

#[tauri::command]
fn get_project(s: State<AppState>) -> Arc<Project> { s.engine.lock().unwrap().snapshot() }

#[tauri::command]
fn dispatch(s: State<AppState>, command: Command, coalesce: Option<String>) -> Result<Arc<Project>, String> {
    s.engine.lock().unwrap().dispatch(command, coalesce)
}

#[tauri::command]
fn undo(s: State<AppState>) -> Arc<Project> { s.engine.lock().unwrap().undo() }

#[tauri::command]
fn redo(s: State<AppState>) -> Arc<Project> { s.engine.lock().unwrap().redo() }

#[tauri::command]
fn load_project(s: State<AppState>, project: Project) -> Arc<Project> {
    let mut e = s.engine.lock().unwrap();
    e.load(project);
    e.snapshot()
}

/// Frame preview sebagai bytes mentah: [u32 LE width][u32 LE height][RGBA8...]. IPC biner ⇒ tanpa base64/JSON.
/// Dijalankan di blocking pool: thread UI/IPC tidak pernah menunggu render. Lock engine hanya untuk clone Arc.
#[tauri::command]
async fn render_preview(s: State<'_, AppState>, time: f64, scale: f32) -> Result<Response, String> {
    let project = s.engine.lock().unwrap().snapshot();
    let providers = s.providers.clone();
    tauri::async_runtime::spawn_blocking(move || {
        let f = render_frame(&project, time, &providers, RenderOptions { scale });
        let mut out = Vec::with_capacity(8 + f.data.len());
        out.extend_from_slice(&f.width.to_le_bytes());
        out.extend_from_slice(&f.height.to_le_bytes());
        out.extend_from_slice(&f.to_rgba8());
        Response::new(out)
    })
    .await
    .map_err(|e| e.to_string())
}

#[tauri::command]
fn start_export(s: State<AppState>, spec: ExportSpec) -> String {
    let project = s.engine.lock().unwrap().snapshot();
    let h = spawn_export(project, spec, Box::new(FfmpegSink::new()), s.providers.clone());
    let mut ex = s.exports.lock().unwrap();
    let id = format!("export-{}", ex.len() + 1);
    ex.insert(id.clone(), h);
    id
}

#[tauri::command]
fn export_status(s: State<AppState>, id: String) -> Option<ExportProgress> {
    s.exports.lock().unwrap().get(&id).map(|h| h.progress())
}

#[tauri::command]
fn cancel_export(s: State<AppState>, id: String) {
    if let Some(h) = s.exports.lock().unwrap().get(&id) { h.cancel(); }
}

fn main() {
    tauri::Builder::default()
        .manage(AppState {
            engine: Mutex::new(Engine::new(Project::empty(1920, 1080, 30.0))),
            providers: Arc::new(Providers::null()), // ganti: decoder ffmpeg + rasterizer teks
            exports: Mutex::new(HashMap::new()),
        })
        .invoke_handler(tauri::generate_handler![
            get_project, dispatch, undo, redo, load_project, render_preview, start_export, export_status, cancel_export
        ])
        .run(tauri::generate_context!())
        .expect("error while running motion-studio");
}
