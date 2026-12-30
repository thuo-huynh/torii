//! Study lists, and the YouTube playlists they are made from.
use fukikae_api::{ApiError, ListViewDto, Listing, NextDto, PlaylistReadDto, StudyListDto};
use tauri::State;

use crate::{log, ytdlp, App, Res};

#[tauri::command(async)]
pub fn study_lists(app: State<App>, source_id: Option<i64>) -> Res<Vec<StudyListDto>> {
    app.with(|a| a.study_lists(source_id))
}

#[tauri::command(async)]
pub fn study_list(app: State<App>, id: i64) -> Res<ListViewDto> {
    app.with(|a| a.study_list(id))
}

#[tauri::command(async)]
pub fn add_study_list(app: State<App>, name: String) -> Res<i64> {
    app.with(|a| a.add_study_list(&name))
}

#[tauri::command(async)]
pub fn rename_study_list(app: State<App>, id: i64, name: String) -> Res<()> {
    app.with(|a| a.rename_study_list(id, &name))
}

#[tauri::command(async)]
pub fn delete_study_list(app: State<App>, id: i64) -> Res<()> {
    app.with(|a| a.delete_study_list(id))
}

#[tauri::command(async)]
pub fn add_to_study_list(app: State<App>, list_id: i64, source_id: i64) -> Res<bool> {
    app.with(|a| a.add_to_study_list(list_id, source_id))
}

#[tauri::command(async)]
pub fn set_entry_removed(app: State<App>, id: i64, removed: bool) -> Res<()> {
    app.with(|a| a.set_entry_removed(id, removed))
}

#[tauri::command(async)]
pub fn order_study_list(app: State<App>, id: i64, entries: Vec<i64>) -> Res<()> {
    app.with(|a| a.order_study_list(id, &entries))
}

#[tauri::command(async)]
pub fn use_study_list(app: State<App>, id: i64) -> Res<()> {
    app.with(|a| a.use_study_list(id))
}

#[tauri::command(async)]
pub fn next_in_list(app: State<App>, list_id: i64, source_id: i64) -> Res<Option<NextDto>> {
    app.with(|a| a.next_in_list(list_id, source_id))
}

/// Asks YouTube without holding the database.
fn fetch(app: &App, playlist: &str) -> Res<Listing> {
    let tool = ytdlp(&app.paths, &app.models)?.ok_or(ApiError::PartMissing("phần đọc YouTube"))?;
    let listing = fukikae_api::fetch_playlist(playlist, &tool).inspect_err(|e| log::error(&format!("YouTube playlist {playlist}: {e}")))?;
    log::info(&format!("YouTube playlist {playlist}: {} of {:?} videos", listing.videos.len(), listing.total));
    Ok(listing)
}

/// The Study list of a playlist; one made from it before is opened again as it is.
#[tauri::command(async)]
pub fn add_playlist(app: State<App>, link: String) -> Res<PlaylistReadDto> {
    let id = fukikae_api::playlist_id(&link)?;
    if let Some(list_id) = app.with(|a| a.find_playlist(&id))? {
        return Ok(PlaylistReadDto { list_id, added: 0, cut_from: None });
    }
    let listing = fetch(&app, &id)?;
    app.with(|a| a.add_playlist(&id, listing))
}

#[tauri::command(async)]
pub fn update_playlist(app: State<App>, id: i64) -> Res<PlaylistReadDto> {
    let playlist = app.with(|a| a.playlist_of(id))?;
    let listing = fetch(&app, &playlist)?;
    app.with(|a| a.update_playlist(id, listing))
}
