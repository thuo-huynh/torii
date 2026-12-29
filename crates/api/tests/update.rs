//! Looking for a newer Torii and downloading it, against a tiny local server in GitHub's shape.
use std::io::{BufRead, BufReader, Write};
use std::net::TcpListener;
use std::path::Path;

use fukikae_api::update::{newer_release, InstalledBy};
use fukikae_api::ApiError;

/// Serves `pages` (path, status, body) for as long as the test runs.
fn serve(pages: impl FnOnce(&str) -> Vec<(&'static str, u16, Vec<u8>)>) -> String {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let pages = pages(&base);
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let mut stream = stream.unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut first = String::new();
            reader.read_line(&mut first).unwrap();
            let mut line = String::new();
            while reader.read_line(&mut line).unwrap() > 2 {
                line.clear();
            }
            let path = first.split_whitespace().nth(1).unwrap();
            let (status, body) = pages.iter().find(|p| p.0 == path).map(|p| (p.1, p.2.as_slice())).unwrap_or((404, b""));
            let _ = stream.write_all(format!("HTTP/1.1 {status} X\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", body.len()).as_bytes());
            let _ = stream.write_all(body);
        }
    });
    base
}

const SETUP: &[u8] = b"a new Torii";
/// sha256 of `SETUP`.
fn digest() -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(SETUP).iter().map(|b| format!("{b:02x}")).collect()
}

fn release(base: &str, tag: &str, digest: Option<String>) -> Vec<u8> {
    serde_json::json!({ "tag_name": tag, "assets": [
        { "name": "Torii_9_x64-portable.zip", "size": 5, "digest": "sha256:00", "browser_download_url": format!("{base}/zip") },
        { "name": "Torii_9_x64-setup.exe", "size": SETUP.len(), "digest": digest, "browser_download_url": format!("{base}/setup") },
    ] })
    .to_string()
    .into_bytes()
}

fn github(tag: &'static str, digest: Option<String>) -> String {
    serve(move |base| vec![("/latest", 200, release(base, tag, digest)), ("/setup", 200, SETUP.to_vec())]) + "/latest"
}

#[test]
fn only_a_higher_version_is_new() {
    let ten = github("v0.10.0", None);
    assert_eq!(newer_release(&ten, "0.9.3").unwrap().unwrap().version, "0.10.0");
    assert!(newer_release(&ten, "0.10.0").unwrap().is_none());
    assert!(newer_release(&ten, "0.11.0").unwrap().is_none());
}

#[test]
fn a_tag_that_is_no_version_is_refused() {
    assert!(matches!(newer_release(&github("../../evil", None), "0.1.0"), Err(ApiError::UpdateCheck)));
}

#[test]
fn downloads_the_installer_and_checks_it() {
    let dir = tempfile::tempdir().unwrap();
    let new = newer_release(&github("v1.0.0", Some(format!("sha256:{}", digest()))), "0.9.0").unwrap().unwrap();
    assert_eq!(new.size(), Some(SETUP.len() as u64));
    let mut seen = (0, 0);
    let file = new.download(dir.path(), &mut |done, total| seen = (done, total)).unwrap();
    assert_eq!(std::fs::read(&file).unwrap(), SETUP);
    assert_eq!(file.extension().unwrap(), "exe");
    assert_eq!(seen, (SETUP.len() as u64, SETUP.len() as u64));
}

#[test]
fn an_installer_that_is_not_the_published_one_is_never_kept() {
    let dir = tempfile::tempdir().unwrap();
    let new = newer_release(&github("v1.0.0", Some(format!("sha256:{}", "0".repeat(64)))), "0.9.0").unwrap().unwrap();
    assert!(matches!(new.download(dir.path(), &mut |_, _| {}), Err(ApiError::UpdateCorrupt)));
    assert!(std::fs::read_dir(dir.path().join("1.0.0")).unwrap().next().is_none());
}

#[test]
fn without_a_digest_there_is_nothing_to_install() {
    let new = newer_release(&github("v1.0.0", None), "0.9.0").unwrap().unwrap();
    assert_eq!(new.size(), None);
    assert!(new.download(tempfile::tempdir().unwrap().path(), &mut |_, _| {}).is_err());
}

#[test]
fn says_whether_the_network_or_github_is_the_problem() {
    let limited = serve(|_| vec![("/latest", 403, vec![])]) + "/latest";
    assert!(matches!(newer_release(&limited, "0.9.0"), Err(ApiError::UpdateRefused(403))));
    assert!(matches!(newer_release("http://127.0.0.1:1/latest", "0.9.0"), Err(ApiError::UpdateCheck)));
}

#[test]
fn knows_how_this_copy_was_installed() {
    let dir = tempfile::tempdir().unwrap();
    let at = |name: &str| InstalledBy::look(&dir.path().join(name));
    assert_eq!(at("Torii.exe"), InstalledBy::Hand);
    assert_eq!(at("fukikae.exe"), InstalledBy::Msi);
    std::fs::write(dir.path().join("uninstall.exe"), "").unwrap();
    assert_eq!(at("fukikae.exe"), InstalledBy::Setup);
    assert_eq!(InstalledBy::look(Path::new("fukikae")), InstalledBy::Hand);
}

#[test]
fn the_msi_loses_its_shortcuts_so_the_installer_makes_new_ones() {
    assert_eq!(InstalledBy::Setup.arguments(), Some(&["/P", "/UPDATE", "/R"][..]));
    assert_eq!(InstalledBy::Msi.arguments(), Some(&["/P", "/R"][..]));
    assert_eq!(InstalledBy::Hand.arguments(), None);
}
