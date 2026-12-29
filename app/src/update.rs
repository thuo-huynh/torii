//! Settings, "Cập nhật": looks for a newer Torii when asked, and installs it when told to (ADR 0022).
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Mutex;

use fukikae_api::update::{newer_release, InstalledBy, NewestDto, Release, UpdateDto, RELEASES};
use fukikae_api::ApiError;
use serde::Serialize;
use tauri::{AppHandle, Emitter, Manager, State};
use tauri_plugin_opener::OpenerExt;

use crate::{log, App, Paths, Res};

const CURRENT: &str = env!("CARGO_PKG_VERSION");
const PAGE: &str = "https://github.com/thuo-huynh/torii/releases/latest";

#[derive(Default)]
pub struct Update {
    /// The newer version found last.
    found: Mutex<Option<Release>>,
    installing: AtomicBool,
}

#[derive(Clone, Serialize)]
struct Progress {
    done: u64,
    total: u64,
}

fn folder(paths: &Paths) -> std::path::PathBuf {
    paths.cache.join("update")
}

/// The installer that brought this version is not needed any more.
pub fn sweep(paths: &Paths) {
    let _ = std::fs::remove_dir_all(folder(paths));
}

fn installed_by() -> InstalledBy {
    std::env::current_exe().map_or(InstalledBy::Hand, |exe| InstalledBy::look(&exe))
}

#[tauri::command(async)]
pub fn check_update(app: State<App>) -> Res<UpdateDto> {
    let update = &app.update;
    if !update.installing.load(Ordering::SeqCst) {
        // scripts/try-app.mjs has a release of its own.
        let address = std::env::var("TORII_RELEASES").unwrap_or_else(|_| RELEASES.into());
        let found = newer_release(&address, CURRENT).inspect_err(|e| log::error(&format!("update: {e}")))?;
        *update.found.lock().unwrap_or_else(|p| p.into_inner()) = found;
    }
    let found = update.found.lock().unwrap_or_else(|p| p.into_inner());
    let newest = found.as_ref().map(|r| NewestDto { version: r.version.clone(), size: r.size() });
    Ok(UpdateDto {
        current: CURRENT,
        can_install: installed_by().arguments().is_some() && newest.as_ref().is_some_and(|n| n.size.is_some()),
        newest,
        installing: update.installing.load(Ordering::SeqCst),
    })
}

/// A Job stopped halfway would lose the learner's waiting time.
fn nothing_runs(app: &App) -> Res<()> {
    if app.jobs.lock().unwrap_or_else(|p| p.into_inner()).is_empty() {
        return Ok(());
    }
    Err(ApiError::Busy("Torii đang tạo phụ đề, dịch hoặc chuyển video. Chờ xong hoặc dừng việc đó rồi cập nhật.".into()))
}

/// Downloads the version found last, starts its installer and closes. The way there arrives as
/// `update-progress` events, a failure as `update-failed`.
#[tauri::command(async)]
pub fn install_update(handle: AppHandle, app: State<App>) -> Res<()> {
    nothing_runs(&app)?;
    let release = app.update.found.lock().unwrap_or_else(|p| p.into_inner()).clone().ok_or(ApiError::UpdateCheck)?;
    let arguments = installed_by().arguments().ok_or(ApiError::UpdateCheck)?;
    if app.update.installing.swap(true, Ordering::SeqCst) {
        return Ok(());
    }
    std::thread::spawn(move || {
        let app = handle.state::<App>();
        if let Err(e) = install(&handle, &app, &release, arguments) {
            log::error(&format!("update to {}: {e}", release.version));
            app.update.installing.store(false, Ordering::SeqCst);
            let _ = handle.emit("update-failed", e.to_string());
        }
    });
    Ok(())
}

fn install(handle: &AppHandle, app: &App, release: &Release, arguments: &[&str]) -> Res<()> {
    log::info(&format!("update from {CURRENT} to {}", release.version));
    let mut last = 0;
    let setup = release.download(&folder(&app.paths), &mut |done, total| {
        if done == total || done.saturating_sub(last) >= total / 100 {
            last = done;
            let _ = handle.emit("update-progress", Progress { done, total });
        }
    })?;
    // One may have been started during the download.
    nothing_runs(app)?;
    std::process::Command::new(&setup).args(arguments).spawn().map_err(|e| ApiError::UpdateDisk(e.to_string()))?;
    // Its files must not be in use. The installer opens the new version.
    handle.exit(0);
    Ok(())
}

/// What is new, and the files to download by hand.
#[tauri::command(async)]
pub fn open_release(handle: AppHandle) -> Res<()> {
    handle.opener().open_url(PAGE, None::<&str>).map_err(|e| ApiError::File { path: PAGE.into(), reason: e.to_string() })
}
