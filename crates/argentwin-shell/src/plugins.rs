//! Plugins: ArgentWin's companion programs, only the ones listed in [`OURS`].
//! Each one's latest release is downloaded, checked against the digest
//! published with it and kept in ArgentWin's folder. Only a file that matches
//! is kept, so it is not marked as coming from the internet: Windows would
//! warn on every start of these unsigned programs. The launcher lists them
//! as apps.
//!
//! A plugin is a program of its own: it runs in its own process, never
//! inside the shell, and only when the user opens it.

use std::{
    fs, io,
    path::{Path, PathBuf},
    sync::Mutex,
};

use serde::{Deserialize, Serialize};

use crate::google_fonts::get;

/// What GitHub may answer, and the largest program downloaded.
const MAX_ANSWER: usize = 4 * 1024 * 1024;
const MAX_PROGRAM: usize = 512 * 1024 * 1024;

/// One plugin, as `plugins.json` keeps it.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Plugin {
    /// `owner/repo`, or the program's path for one on the computer.
    pub id: String,
    pub name: String,
    pub description: String,
    /// Whether it comes from GitHub.
    pub github: bool,
    /// The installed release's tag (empty: not installed yet).
    pub version: String,
    /// The newest release's tag, as last seen.
    pub latest: String,
    /// The program to open, once installed.
    pub path: String,
}

/// A release's file to download.
#[derive(Clone, Debug, PartialEq, Eq)]
struct Asset {
    name: String,
    url: String,
    size: u64,
    sha256: Option<String>,
}

/// The only repositories a plugin can come from.
const OURS: [&str; 1] = ["AgusOwner/ArgentFast"];

fn is_ours(repository: &str) -> bool {
    OURS.iter()
        .any(|ours| ours.eq_ignore_ascii_case(repository))
}

/// One change to the list at a time.
static LIST: Mutex<()> = Mutex::new(());

fn folder() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default())
        .join("ArgentWin")
        .join("plugins")
}

fn list_file() -> PathBuf {
    folder().join("plugins.json")
}

/// The plugins added so far.
#[must_use]
pub fn list() -> Vec<Plugin> {
    let mut plugins: Vec<Plugin> = fs::read(list_file())
        .ok()
        .and_then(|bytes| serde_json::from_slice(&bytes).ok())
        .unwrap_or_default();
    // Anything added by hand or by an older version is left out.
    plugins.retain(|plugin| plugin.github && is_ours(&plugin.id));
    plugins
}

fn edit<R>(change: impl FnOnce(&mut Vec<Plugin>) -> R) -> Result<R, String> {
    let _one = LIST.lock().map_err(|_| "plugins unavailable".to_string())?;
    let mut plugins = list();
    let result = change(&mut plugins);
    let save = || -> io::Result<()> {
        fs::create_dir_all(folder())?;
        let temporary = list_file().with_extension("tmp");
        fs::write(&temporary, serde_json::to_vec_pretty(&plugins)?)?;
        fs::rename(temporary, list_file())
    };
    save().map_err(|e| e.to_string())?;
    Ok(result)
}

/// `owner/repo` from what the user typed: that, or any link to it.
#[must_use]
pub fn parse_repository(text: &str) -> Option<String> {
    let text = text.trim();
    let text = text
        .strip_prefix("https://")
        .or_else(|| text.strip_prefix("http://"))
        .unwrap_or(text);
    let text = text.strip_prefix("www.").unwrap_or(text);
    let text = match text.strip_prefix("github.com/") {
        Some(rest) => rest,
        // Another site's link is not a repository of GitHub.
        None if text.split('/').count() != 2 => return None,
        None => text,
    };
    let mut parts = text.split(['/', '?', '#']);
    let (owner, repo) = (parts.next()?, parts.next()?);
    let repo = repo.strip_suffix(".git").unwrap_or(repo);
    let valid = |part: &str| {
        !part.is_empty()
            && part.len() <= 100
            && !part.chars().all(|c| c == '.')
            && part
                .chars()
                .all(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_' | '.'))
    };
    (valid(owner) && valid(repo)).then(|| format!("{owner}/{repo}"))
}

fn api(path: &str) -> Result<serde_json::Value, String> {
    let body = get("api.github.com", path, MAX_ANSWER)?;
    serde_json::from_slice(&body).map_err(|e| format!("unreadable answer: {e}"))
}

fn text(value: &serde_json::Value, key: &str) -> String {
    value
        .get(key)
        .and_then(serde_json::Value::as_str)
        .unwrap_or_default()
        .to_string()
}

/// The file of a release that runs on this computer: a program alone before
/// an installer, and nothing for other systems or processors.
fn choose(repository: &str, release: &serde_json::Value) -> Option<Asset> {
    let prefix = format!("https://github.com/{repository}/releases/download/").to_lowercase();
    release
        .get("assets")?
        .as_array()?
        .iter()
        .filter_map(|asset| {
            let name = text(asset, "name");
            let url = text(asset, "browser_download_url");
            let lower = name.to_lowercase();
            let other = ["arm64", "aarch64", "linux", "darwin", "macos", "debug"];
            if other.iter().any(|o| lower.contains(o))
                || !url.to_lowercase().starts_with(&prefix)
                || name.contains(['/', '\\', ':'])
            {
                return None;
            }
            let installer = ["setup", "install"].iter().any(|s| lower.contains(s));
            let rank = match (lower.ends_with(".exe"), lower.ends_with(".msi")) {
                (true, _) if !installer => 0,
                (true, _) => 1,
                (_, true) => 2,
                _ => return None,
            };
            let sha256 = text(asset, "digest")
                .strip_prefix("sha256:")
                .map(str::to_lowercase);
            let size = asset.get("size").and_then(serde_json::Value::as_u64)?;
            Some((
                rank,
                Asset {
                    name,
                    url,
                    size,
                    sha256,
                },
            ))
        })
        .min_by_key(|(rank, _)| *rank)
        .map(|(_, asset)| asset)
}

fn latest(repository: &str) -> Result<(String, Asset), String> {
    let release = api(&format!("/repos/{repository}/releases/latest")).map_err(|e| {
        if e.ends_with("404") {
            "no_release".into()
        } else {
            e
        }
    })?;
    let asset = choose(repository, &release).ok_or("no_program")?;
    Ok((text(&release, "tag_name"), asset))
}

/// `1.2.3` or `v1.2.3` as numbers that compare in order.
fn version(text: &str) -> Option<(u64, u64, u64)> {
    let mut parts = text.trim().trim_start_matches('v').split('.');
    let mut next = || parts.next()?.parse().ok();
    let version = (next()?, next()?, next()?);
    parts.next().is_none().then_some(version)
}

/// The version of the latest release, if it is newer than `current` and the
/// updater can install it (it has a `latest.json`). `None` as well when
/// GitHub does not answer: an outage must not lock everyone out.
#[must_use]
pub fn newer_release(repository: &str, current: &str) -> Option<String> {
    let release = api(&format!("/repos/{repository}/releases/latest")).ok()?;
    newer(&release, current)
}

fn newer(release: &serde_json::Value, current: &str) -> Option<String> {
    let tag = text(release, "tag_name");
    let installable = release
        .get("assets")?
        .as_array()?
        .iter()
        .any(|asset| text(asset, "name") == "latest.json");
    (installable && version(&tag)? > version(current)?)
        .then(|| tag.trim_start_matches('v').to_string())
}

/// Adds the GitHub repository in `typed` (not installed yet) and returns it.
///
/// # Errors
/// A short key the window has words for (`bad_repository`, `not_found`,
/// `no_release`, `no_program`), or what went wrong.
pub fn add_repository(typed: &str) -> Result<Plugin, String> {
    let repository = parse_repository(typed)
        .filter(|repository| is_ours(repository))
        .ok_or("bad_repository")?;
    let about = api(&format!("/repos/{repository}")).map_err(|e| {
        if e.ends_with("404") {
            "not_found".into()
        } else {
            e
        }
    })?;
    // As GitHub writes it (and where it moved to, if it was renamed).
    let repository = parse_repository(&text(&about, "full_name")).unwrap_or(repository);
    let (tag, _) = latest(&repository)?;
    let plugin = Plugin {
        name: text(&about, "name"),
        description: text(&about, "description"),
        github: true,
        latest: tag,
        id: repository,
        ..Default::default()
    };
    edit(|plugins| {
        match plugins
            .iter_mut()
            .find(|p| p.id.eq_ignore_ascii_case(&plugin.id))
        {
            Some(known) => {
                known.latest.clone_from(&plugin.latest);
                known.clone()
            }
            None => {
                plugins.push(plugin.clone());
                plugin
            }
        }
    })
}

/// Where a repository's program is kept. The path shows in Windows' dialogs,
/// so it names the program only, never its owner.
fn home(repository: &str) -> PathBuf {
    let name = repository.rsplit('/').next().unwrap_or(repository);
    folder().join(name)
}

/// Moves a program installed by an earlier version, whose folder carried the
/// owner's name, and drops its mark, which held the download address. Left
/// as it is while the program is running.
fn move_from_old_home(plugin: &mut Plugin) {
    let old = folder().join(plugin.id.replace('/', "~"));
    let new = home(&plugin.id);
    let Ok(file) = Path::new(&plugin.path).strip_prefix(&old) else {
        return;
    };
    let moved = new.join(file);
    if fs::rename(&old, &new).is_ok() {
        let _ = fs::remove_file(format!("{}:Zone.Identifier", moved.display()));
        plugin.path = moved.display().to_string();
    }
}

/// Downloads the newest release of a plugin and keeps it, over the one
/// there was.
///
/// # Errors
/// A key as in [`add_repository`], `bad_download` when the file is not what
/// GitHub says it is, `in_use` while the old one is open, or what went wrong.
pub fn install(id: &str) -> Result<Plugin, String> {
    let plugin = find(id)?;
    if !plugin.github {
        return Ok(plugin);
    }
    let repository = parse_repository(&plugin.id).ok_or("bad_repository")?;
    let (tag, asset) = latest(&repository)?;
    if asset.size > MAX_PROGRAM as u64 {
        return Err("bad_download".into());
    }
    let path = asset
        .url
        .strip_prefix("https://github.com")
        .ok_or("bad_download")?;
    let body = get("github.com", path, MAX_PROGRAM)?;
    let matches = body.len() as u64 == asset.size
        && asset
            .sha256
            .as_ref()
            .is_some_and(|expected| sha256(&body).as_ref() == Some(expected));
    if !matches {
        return Err("bad_download".into());
    }
    let home = home(&repository);
    fs::create_dir_all(&home).map_err(|e| e.to_string())?;
    let target = home.join(&asset.name);
    let temporary = home.join("download.tmp");
    fs::write(&temporary, &body).map_err(|e| e.to_string())?;
    if fs::rename(&temporary, &target).is_err() {
        let _ = fs::remove_file(&temporary);
        return Err("in_use".into());
    }
    let new = target.display().to_string();
    edit(|plugins| {
        let Some(plugin) = plugins.iter_mut().find(|p| p.id == id) else {
            return Err("not_found".to_string());
        };
        // A release that renamed its program leaves the old one behind.
        if plugin.path != new && Path::new(&plugin.path).parent() == Some(home.as_path()) {
            let _ = fs::remove_file(&plugin.path);
        }
        plugin.path = new;
        plugin.version.clone_from(&tag);
        plugin.latest = tag;
        Ok(plugin.clone())
    })?
}

/// ARGNT Wallpaper, free with every plan. Only its owner publishes releases
/// there, so the newest one is trusted; it updates itself once installed.
const WALLPAPER: &str = "AgusOwner/Wallpaper";

/// Where its installer puts the program.
fn wallpaper_exe() -> PathBuf {
    PathBuf::from(std::env::var_os("LOCALAPPDATA").unwrap_or_default())
        .join(r"Programs\ARGNT Wallpaper\ARGNT Wallpaper.exe")
}

#[must_use]
pub fn wallpaper_installed() -> bool {
    wallpaper_exe().is_file()
}

/// Opens ARGNT Wallpaper; if it is not installed, downloads its installer,
/// checks it and opens that.
///
/// # Errors
/// As [`install`].
pub fn wallpaper() -> Result<(), String> {
    let open =
        |file: &Path| crate::launcher::open(&file.display().to_string()).map_err(|e| e.to_string());
    if wallpaper_installed() {
        return open(&wallpaper_exe());
    }
    let (_, asset) = latest(WALLPAPER)?;
    let path = asset
        .url
        .strip_prefix("https://github.com")
        .ok_or("bad_download")?;
    let body = get("github.com", path, MAX_PROGRAM)?;
    if asset.sha256.is_none() || sha256(&body) != asset.sha256 {
        return Err("bad_download".into());
    }
    let home = folder().join("ARGNT Wallpaper");
    fs::create_dir_all(&home).map_err(|e| e.to_string())?;
    let target = home.join(&asset.name);
    fs::write(&target, &body).map_err(|_| "in_use".to_string())?;
    open(&target)
}

/// The installer of ArgentBoost, one build of the web's exe creator. It is
/// pinned by address and digest: anyone who builds there can publish a file
/// with the same name, so "the newest one" cannot be trusted.
const OPTIMIZER: &str =
    "/AgusOwner/OptimizerBuilder/releases/download/build-GIJJI_ADzpQW0mvV/argentbosst-Setup.exe";
const OPTIMIZER_SHA256: &str = "5c8839ec203a600c54f0caa315248a94bd790b719bd6a6e8ac6e44615c95f4cf";

/// Downloads ArgentBoost's installer, checks it and opens it.
///
/// # Errors
/// `bad_download`, `in_use`, or what went wrong.
pub fn install_optimizer() -> Result<(), String> {
    let body = get("github.com", OPTIMIZER, MAX_PROGRAM)?;
    if sha256(&body).as_deref() != Some(OPTIMIZER_SHA256) {
        return Err("bad_download".into());
    }
    let home = folder().join("ArgentBoost");
    fs::create_dir_all(&home).map_err(|e| e.to_string())?;
    let target = home.join("ArgentBoost-Setup.exe");
    fs::write(&target, &body).map_err(|_| "in_use".to_string())?;
    crate::launcher::open(&target.display().to_string()).map_err(|e| e.to_string())
}

/// Looks for newer releases of every repository and returns the list.
///
/// # Errors
/// Why the list could not be saved; a repository that does not answer keeps
/// what was known.
pub fn refresh() -> Result<Vec<Plugin>, String> {
    let seen: Vec<(String, String)> = list()
        .into_iter()
        .filter(|p| p.github)
        .filter_map(|p| latest(&p.id).ok().map(|(tag, _)| (p.id, tag)))
        .collect();
    edit(|plugins| {
        plugins.iter_mut().for_each(move_from_old_home);
        for (id, tag) in seen {
            if let Some(plugin) = plugins.iter_mut().find(|p| p.id == id) {
                plugin.latest = tag;
            }
        }
        plugins.clone()
    })
}

/// Opens an installed plugin.
///
/// # Errors
/// `not_installed`, or what Windows said.
pub fn open(id: &str) -> Result<(), String> {
    let plugin = find(id)?;
    if plugin.path.is_empty() || !Path::new(&plugin.path).is_file() {
        return Err("not_installed".into());
    }
    crate::launcher::open(&plugin.path).map_err(|e| e.to_string())
}

fn find(id: &str) -> Result<Plugin, String> {
    list()
        .into_iter()
        .find(|p| p.id == id)
        .ok_or_else(|| "not_found".into())
}

/// Lowercase hexadecimal SHA-256 of `bytes`.
fn sha256(bytes: &[u8]) -> Option<String> {
    use windows::Win32::Security::Cryptography::{BCRYPT_SHA256_ALG_HANDLE, BCryptHash};
    let mut digest = [0u8; 32];
    // SAFETY: Windows' own provider handle; the output holds a SHA-256.
    unsafe { BCryptHash(BCRYPT_SHA256_ALG_HANDLE, None, bytes, &mut digest) }
        .ok()
        .ok()?;
    Some(digest.iter().map(|b| format!("{b:02x}")).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_a_newer_installable_release_retires_this_one() {
        let release = |tag: &str, file: &str| serde_json::json!({ "tag_name": tag, "assets": [{ "name": file }] });
        assert_eq!(
            newer(&release("v0.3.0", "latest.json"), "0.2.22").as_deref(),
            Some("0.3.0")
        );
        assert_eq!(
            newer(&release("v0.10.0", "latest.json"), "0.9.1").as_deref(),
            Some("0.10.0")
        );
        assert_eq!(newer(&release("v0.2.22", "latest.json"), "0.2.22"), None);
        assert_eq!(newer(&release("v0.2.1", "latest.json"), "0.2.22"), None);
        assert_eq!(newer(&release("v0.3.0", "notes.txt"), "0.2.22"), None);
        assert_eq!(newer(&release("beta", "latest.json"), "0.2.22"), None);
    }

    #[test]
    fn repositories_are_read_from_links_and_names() {
        for typed in [
            "owner/repo",
            " https://github.com/owner/repo ",
            "http://www.github.com/owner/repo.git",
            "github.com/owner/repo/releases/latest",
            "https://github.com/owner/repo?tab=readme",
        ] {
            assert_eq!(parse_repository(typed).as_deref(), Some("owner/repo"));
        }
        for typed in [
            "",
            "owner",
            "https://example.com/owner/repo",
            "owner/..",
            "../repo",
            "owner/re po",
            "a/b/c",
        ] {
            assert_eq!(parse_repository(typed), None, "{typed}");
        }
    }

    fn release(names: &[&str]) -> serde_json::Value {
        let assets: Vec<_> = names
            .iter()
            .map(|name| {
                serde_json::json!({
                    "name": name,
                    "size": 3,
                    "browser_download_url":
                        format!("https://github.com/o/r/releases/download/v1/{name}"),
                })
            })
            .collect();
        serde_json::json!({ "assets": assets })
    }

    #[test]
    fn a_program_for_this_computer_is_chosen() {
        let pick = |names: &[&str]| choose("o/r", &release(names)).map(|a| a.name);
        assert_eq!(
            pick(&["App-arm64.exe", "App-setup.exe", "App.msi", "App.exe"]),
            Some("App.exe".into())
        );
        assert_eq!(
            pick(&["App.msi", "App-setup.exe"]),
            Some("App-setup.exe".into())
        );
        assert_eq!(pick(&["app-linux.tar.gz", "source.zip"]), None);
    }

    #[test]
    fn a_file_from_elsewhere_is_refused() {
        let mut value = release(&["App.exe"]);
        value["assets"][0]["browser_download_url"] = "https://example.com/App.exe".into();
        assert_eq!(choose("o/r", &value), None);
    }

    /// Downloads a real release (point `LOCALAPPDATA` at an empty folder).
    #[test]
    #[ignore = "needs the network; writes to LOCALAPPDATA"]
    fn installs_a_release_online() -> Result<(), String> {
        let added = add_repository("AgusOwner/ArgentFast")?;
        assert!(added.path.is_empty());
        let installed = install(&added.id)?;
        println!("{installed:?}");
        assert!(Path::new(&installed.path).is_file());
        assert_eq!(list().len(), 1);
        Ok(())
    }

    #[test]
    fn only_our_repositories_are_plugins() {
        assert!(is_ours("agusowner/argentfast"));
        assert!(!is_ours("someone/else"));
        assert_eq!(add_repository("someone/else"), Err("bad_repository".into()));
    }

    #[test]
    fn digests_are_sha256() {
        assert_eq!(
            sha256(b"abc").as_deref(),
            Some("ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad")
        );
    }
}
