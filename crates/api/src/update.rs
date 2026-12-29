//! A newer Torii: whether GitHub has one, its installer, and how this copy takes it (ADR 0022).
use std::path::{Path, PathBuf};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

use fukikae_models::{Error, FileSpec, Model, Models, Registry};
use serde::{Deserialize, Serialize};

use crate::{ApiError, Result};

/// Where the newest release is described.
pub const RELEASES: &str = "https://api.github.com/repos/thuo-huynh/torii/releases/latest";

#[derive(Deserialize)]
struct Published {
    tag_name: String,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    size: u64,
    /// "sha256:…", worked out by GitHub when the file was uploaded.
    digest: Option<String>,
    browser_download_url: String,
}

/// A published version higher than this one.
#[derive(Debug, Clone)]
pub struct Release {
    pub version: String,
    /// `setup.exe`; `None` when it cannot be checked after the download.
    setup: Option<FileSpec>,
}

/// What Settings shows about updates.
#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct UpdateDto {
    pub current: &'static str,
    /// `None` when this is the newest.
    pub newest: Option<NewestDto>,
    pub can_install: bool,
    /// It is being downloaded already.
    pub installing: bool,
}

#[derive(Serialize)]
pub struct NewestDto {
    pub version: String,
    pub size: Option<u64>,
}

fn numbers(version: &str) -> Option<[u32; 3]> {
    let parts: Vec<u32> = version.split('.').map(|n| n.parse().ok()).collect::<Option<_>>()?;
    parts.try_into().ok()
}

/// The newest release at `address` (`RELEASES`), if it is higher than `current`.
pub fn newer_release(address: &str, current: &str) -> Result<Option<Release>> {
    let agent: ureq::Agent = ureq::Agent::config_builder().user_agent("Torii").timeout_global(Some(Duration::from_secs(20))).build().into();
    let text = agent.get(address).call().and_then(|mut a| a.body_mut().read_to_string()).map_err(|e| match e {
        ureq::Error::StatusCode(code) => ApiError::UpdateRefused(code),
        _ => ApiError::UpdateCheck,
    })?;
    let published: Published = serde_json::from_str(&text).map_err(|_| ApiError::UpdateCheck)?;
    let new = published.tag_name.strip_prefix('v').and_then(numbers).ok_or(ApiError::UpdateCheck)?;
    if Some(new) <= numbers(current) {
        return Ok(None);
    }
    let version = new.map(|n| n.to_string()).join(".");
    let setup = published.assets.into_iter().find(|a| a.name.ends_with("-setup.exe")).and_then(|a| {
        let sha256 = a.digest?.strip_prefix("sha256:")?.to_ascii_lowercase();
        // Never the name from the network: it becomes a path.
        Some(FileSpec { name: format!("Torii-{version}-setup.exe"), url: a.browser_download_url, size: a.size, sha256, unpack: None, os: None })
    });
    Ok(Some(Release { version, setup }))
}

impl Release {
    /// Bytes to download; `None` when there is no installer the app could check.
    pub fn size(&self) -> Option<u64> {
        self.setup.as_ref().map(|s| s.size)
    }

    /// Downloads the installer into `dir`, going on where it stopped, and checks its sha256.
    pub fn download(&self, dir: &Path, progress: &mut dyn FnMut(u64, u64)) -> Result<PathBuf> {
        let setup = self.setup.clone().ok_or(ApiError::UpdateCorrupt)?;
        let name = setup.name.clone();
        let one = Model { id: self.version.clone(), name: name.clone(), part: true, files: vec![setup] };
        let files = Models::new(dir, Registry { models: vec![one] });
        files.download(&self.version, progress, &AtomicBool::new(false)).map_err(|e| match e {
            Error::Network(_) | Error::Paused => ApiError::UpdateDownload,
            Error::Io(e) => ApiError::UpdateDisk(e.to_string()),
            _ => ApiError::UpdateCorrupt,
        })?;
        Ok(dir.join(&self.version).join(name))
    }
}

/// How this copy of Torii came to the computer.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InstalledBy {
    Setup,
    Msi,
    /// The portable copy, or one built for development: nothing to update it with.
    Hand,
}

impl InstalledBy {
    /// Told from the program's own file: setup.exe leaves its uninstaller beside it, and only the
    /// portable copy is called Torii.exe (ADR 0019).
    pub fn look(exe: &Path) -> InstalledBy {
        if !exe.file_name().is_some_and(|n| n.eq_ignore_ascii_case("fukikae.exe")) {
            InstalledBy::Hand
        } else if exe.with_file_name("uninstall.exe").is_file() {
            InstalledBy::Setup
        } else {
            InstalledBy::Msi
        }
    }

    /// What setup.exe is started with: `/P` shows only the progress, `/R` opens Torii again.
    /// `/UPDATE` leaves shortcuts alone, but the .msi takes its own away when setup.exe replaces it.
    pub fn arguments(self) -> Option<&'static [&'static str]> {
        match self {
            InstalledBy::Setup => Some(&["/P", "/UPDATE", "/R"]),
            InstalledBy::Msi => Some(&["/P", "/R"]),
            InstalledBy::Hand => None,
        }
    }
}
