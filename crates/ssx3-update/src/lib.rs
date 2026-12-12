//! The port's updates (`docs/updates.md`): a release's signed feed
//! (`latest.json` and its minisign signature `latest.json.minisig`), read
//! and checked against the key built in ([`PUBLIC_KEY`]); the release's zip
//! fetched, its size and SHA-256 checked against the signed feed; the exe
//! taken out of it and put in place of the running one (that one renamed
//! to `.old`, removed at the next start).
//!
//! The port's own, as its display settings are: none of it is the game's,
//! and nothing here touches the simulation. The game (`ssx3-game`'s
//! `update.rs`) asks the player before any of it runs; `ssx3-release`
//! (`src/bin`) makes a release's feed and signs it.

use std::io::{Cursor, Read, Write};
use std::path::{Path, PathBuf};
use std::time::Duration;

use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

/// The key releases are signed with (minisign, Ed25519; key id
/// 7C2972EC9B504161). Its secret half stays with the maintainer and in
/// the release job's protected environment, never in the repository.
pub const PUBLIC_KEY: &str = include_str!("../../../tools/update/ssx3-update.pub");

/// Where the game reads the latest release's feed unless the settings
/// file or `--update-url` names another.
pub const DEFAULT_FEED: &str = "https://github.com/Mrvandalid/SSX3-Bevy/releases/latest/download/latest.json";

/// The exe in a release's zip.
pub const EXE_NAME: &str = if cfg!(windows) { "ssx3-game.exe" } else { "ssx3-game" };

/// The most a feed or its signature may be.
const FEED_LIMIT: u64 = 64 << 10;
/// The most a release's zip may be.
pub const ZIP_LIMIT: u64 = 1 << 30;

/// A release as its `latest.json` describes it.
#[derive(Serialize, Deserialize, Clone, Debug, PartialEq, Eq)]
pub struct Feed {
    /// Its version (semver), the game crate's.
    pub version: String,
    /// The zip's address (GitHub's release download, which redirects).
    pub url: String,
    /// The zip's SHA-256, lower-case hex.
    pub sha256: String,
    /// The zip's size in bytes.
    pub size: u64,
    /// A line or two about what's new.
    #[serde(default)]
    pub notes: String,
    /// The oldest version that may update to this one in place; older ones
    /// are told to download it by hand (a change the swap can't make).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub minimum_version: Option<String>,
    /// The exe's file name in the zip (in any folder of it).
    #[serde(default = "default_exe")]
    pub exe: String,
}

fn default_exe() -> String {
    EXE_NAME.to_string()
}

impl Feed {
    /// A feed read from its JSON and checked for sense.
    pub fn parse(json: &[u8]) -> Result<Feed, String> {
        let f: Feed = serde_json::from_slice(json).map_err(|e| format!("the feed isn't a release's ({e})"))?;
        version(&f.version)?;
        if let Some(m) = &f.minimum_version {
            version(m)?;
        }
        if !(f.url.starts_with("https://") || f.url.starts_with("http://")) {
            return Err(format!("the feed's url isn't a web address: {}", f.url));
        }
        if f.sha256.len() != 64 || !f.sha256.bytes().all(|b| b.is_ascii_hexdigit()) {
            return Err("the feed's sha256 isn't 64 hex digits".into());
        }
        if f.size == 0 || f.size > ZIP_LIMIT {
            return Err(format!("the feed's size ({}) is out of range", f.size));
        }
        if f.exe.is_empty() || f.exe.contains(['/', '\\']) {
            return Err(format!("the feed's exe isn't a file name: {}", f.exe));
        }
        Ok(f)
    }

    /// Its JSON, as `ssx3-release make-feed` writes it.
    pub fn to_json(&self) -> String {
        serde_json::to_string_pretty(self).expect("a feed is always JSON") + "\n"
    }
}

/// A version read as semver.
pub fn version(v: &str) -> Result<semver::Version, String> {
    semver::Version::parse(v.trim_start_matches('v')).map_err(|e| format!("{v:?} isn't a version ({e})"))
}

/// Whether `offered` is newer than `current` (semver: 0.10.0 after 0.9.0,
/// a pre-release before its release).
pub fn is_newer(current: &str, offered: &str) -> Result<bool, String> {
    Ok(version(offered)? > version(current)?)
}

/// A feed's JSON checked against its minisign signature by `key` (a
/// minisign public key file's text, or its base64 line), then read.
pub fn verify(json: &[u8], signature: &str, key: &str) -> Result<Feed, String> {
    let key = minisign_verify::PublicKey::decode(key.trim()).or_else(|_| minisign_verify::PublicKey::from_base64(key.trim())).map_err(|e| format!("the update key can't be read ({e})"))?;
    let sig = minisign_verify::Signature::decode(signature).map_err(|e| format!("the feed's signature can't be read ({e})"))?;
    key.verify(json, &sig, false).map_err(|e| format!("the feed's signature doesn't verify ({e}): not a release of ours"))?;
    Feed::parse(json)
}

/// What a checked feed means for the version running.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verdict {
    /// Nothing newer.
    UpToDate,
    /// A newer release that can be put in place.
    Update(Feed),
    /// A newer release too far ahead for this one to update to
    /// ([`Feed::minimum_version`]): downloaded by hand.
    Manual(Feed),
}

/// What `feed` offers a game at version `current`.
pub fn judge(feed: Feed, current: &str) -> Result<Verdict, String> {
    if !is_newer(current, &feed.version)? {
        return Ok(Verdict::UpToDate);
    }
    match &feed.minimum_version {
        Some(m) if version(current)? < version(m)? => Ok(Verdict::Manual(feed)),
        _ => Ok(Verdict::Update(feed)),
    }
}

fn agent(timeout: Option<Duration>) -> ureq::Agent {
    ureq::Agent::config_builder()
        .timeout_global(timeout)
        .timeout_connect(Some(Duration::from_secs(15)))
        .user_agent(concat!("ssx3-port-updater/", env!("CARGO_PKG_VERSION")))
        .build()
        .into()
}

fn get(agent: &ureq::Agent, url: &str, limit: u64) -> Result<Vec<u8>, String> {
    let once = || -> Result<Vec<u8>, ureq::Error> { agent.get(url).call()?.body_mut().with_config().limit(limit).read_to_vec() };
    // Once more on a failure that isn't the server's answer (a kept
    // connection the server had closed).
    match once() {
        Err(ureq::Error::StatusCode(c)) => Err(format!("{url}: status {c}")),
        Err(_) => once().map_err(|e| format!("{url}: {e}")),
        Ok(b) => Ok(b),
    }
}

/// The feed at `url` and its signature (`url` + `.minisig`) fetched within
/// `timeout`, verified by `key` and judged against `current`.
pub fn check(url: &str, current: &str, key: &str, timeout: Duration) -> Result<Verdict, String> {
    let agent = agent(Some(timeout));
    let json = get(&agent, url, FEED_LIMIT)?;
    let sig = get(&agent, &format!("{url}.minisig"), FEED_LIMIT)?;
    let sig = String::from_utf8(sig).map_err(|_| "the feed's signature isn't text".to_string())?;
    judge(verify(&json, &sig, key)?, current)
}

/// The release's zip fetched (GitHub's redirects followed), checked
/// against the signed feed's size and SHA-256. `progress` hears the bytes
/// so far and the size.
pub fn download(feed: &Feed, mut progress: impl FnMut(u64, u64)) -> Result<Vec<u8>, String> {
    let agent = agent(Some(Duration::from_secs(30 * 60)));
    let mut r = agent.get(&feed.url).call().map_err(|e| format!("{}: {e}", feed.url))?;
    let mut reader = r.body_mut().with_config().limit(feed.size + 1).reader();
    let mut zip = Vec::with_capacity(feed.size as usize);
    let mut hash = Sha256::new();
    let mut buf = vec![0u8; 256 << 10];
    loop {
        let n = reader.read(&mut buf).map_err(|e| format!("the download stopped: {e}"))?;
        if n == 0 {
            break;
        }
        if zip.len() as u64 + n as u64 > feed.size {
            return Err(format!("the download is bigger than the release's {} bytes", feed.size));
        }
        hash.update(&buf[..n]);
        zip.extend_from_slice(&buf[..n]);
        progress(zip.len() as u64, feed.size);
    }
    if zip.len() as u64 != feed.size {
        return Err(format!("the download is {} bytes, the release's {}", zip.len(), feed.size));
    }
    let got = hex(&hash.finalize());
    if !got.eq_ignore_ascii_case(&feed.sha256) {
        return Err(format!("the download's SHA-256 ({got}) isn't the release's"));
    }
    Ok(zip)
}

/// Lower-case hex.
pub fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// A file's SHA-256, lower-case hex.
pub fn sha256(bytes: &[u8]) -> String {
    hex(&Sha256::digest(bytes))
}

/// The exe named `name` in the zip (in any folder; exactly one).
pub fn extract_exe(zip: &[u8], name: &str) -> Result<Vec<u8>, String> {
    let mut z = zip::ZipArchive::new(Cursor::new(zip)).map_err(|e| format!("the download isn't a zip ({e})"))?;
    let same = |a: &str| if cfg!(windows) { a.eq_ignore_ascii_case(name) } else { a == name };
    let found: Vec<String> = z.file_names().filter_map(|n| n.ok().map(|n| n.into_owned())).filter(|n| !n.ends_with('/') && same(n.rsplit('/').next().unwrap_or(n))).collect();
    let [entry] = &found[..] else {
        return Err(format!("the zip has {} files named {name}, not one", found.len()));
    };
    let mut f = z.by_name(entry).map_err(|e| format!("the zip's {name}: {e}"))?;
    let mut exe = Vec::with_capacity(f.size() as usize);
    f.by_ref().take(ZIP_LIMIT * 4).read_to_end(&mut exe).map_err(|e| format!("the zip's {name}: {e}"))?;
    if exe.is_empty() || (cfg!(windows) && !exe.starts_with(b"MZ")) {
        return Err(format!("the zip's {name} isn't a program"));
    }
    Ok(exe)
}

fn with_suffix(exe: &Path, suffix: &str) -> PathBuf {
    let mut p = exe.as_os_str().to_owned();
    p.push(suffix);
    PathBuf::from(p)
}

/// Where the exe replaced goes until the next start.
pub fn old_path(exe: &Path) -> PathBuf {
    with_suffix(exe, ".old")
}

/// Puts `new` in place of the exe at `exe` (the running one, as a rule):
/// written beside it as `.new`, the old one renamed to `.old` (Windows
/// allows that of a running exe, not its removal), the new one renamed
/// into its place. Any failure leaves the old exe where it was.
pub fn swap(exe: &Path, new: &[u8]) -> Result<(), String> {
    let staged = with_suffix(exe, ".new");
    let old = old_path(exe);
    let write = || -> std::io::Result<()> {
        let mut f = std::fs::File::create(&staged)?;
        f.write_all(new)?;
        f.sync_all()?;
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            std::fs::set_permissions(&staged, std::fs::Permissions::from_mode(0o755))?;
        }
        Ok(())
    };
    if let Err(e) = write() {
        let _ = std::fs::remove_file(&staged);
        return Err(format!("the new exe can't be written beside the old one ({e}); is the folder writable?"));
    }
    // An earlier update's, not yet removed (a start that never came).
    if old.exists() && std::fs::remove_file(&old).is_err() {
        let _ = std::fs::remove_file(&staged);
        return Err(format!("{} is in the way and can't be removed", old.display()));
    }
    if let Err(e) = std::fs::rename(exe, &old) {
        let _ = std::fs::remove_file(&staged);
        return Err(format!("the running exe can't be moved aside ({e})"));
    }
    if let Err(e) = std::fs::rename(&staged, exe) {
        let back = std::fs::rename(&old, exe);
        let _ = std::fs::remove_file(&staged);
        return Err(match back {
            Ok(()) => format!("the new exe can't be put in place ({e}); the old one is back"),
            Err(b) => format!("the new exe can't be put in place ({e}), and the old one can't be put back ({b}): it is {}", old.display()),
        });
    }
    Ok(())
}

/// At a start: the exe an update replaced, and a half-written new one,
/// removed. Whether there was an old one.
pub fn clean_up(exe: &Path) -> bool {
    let _ = std::fs::remove_file(with_suffix(exe, ".new"));
    let old = old_path(exe);
    old.exists() && std::fs::remove_file(&old).is_ok()
}

/// [`clean_up`], tried for up to `wait` while the old exe may still be
/// running (the run that started this one ends just after): whether one
/// was removed.
pub fn clean_up_patiently(exe: &Path, wait: Duration) -> bool {
    let start = std::time::Instant::now();
    loop {
        if clean_up(exe) {
            return true;
        }
        if !old_path(exe).exists() || start.elapsed() >= wait {
            return false;
        }
        std::thread::sleep(Duration::from_millis(250));
    }
}

/// Whether `exe` is a build in a Cargo target folder (a developer's `cargo
/// run`): Cargo marks its target folders with a `CACHEDIR.TAG`.
pub fn is_dev_build(exe: &Path) -> bool {
    exe.ancestors().skip(1).take(4).any(|d| d.join("CACHEDIR.TAG").is_file())
}

/// The whole update once the player said yes: download, check, extract,
/// swap. `progress` hears the download's bytes.
pub fn install(feed: &Feed, exe: &Path, progress: impl FnMut(u64, u64)) -> Result<(), String> {
    let zip = download(feed, progress)?;
    let new = extract_exe(&zip, &feed.exe)?;
    swap(exe, &new)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn feed(version: &str) -> Feed {
        Feed { version: version.into(), url: "https://example.org/a.zip".into(), sha256: "ab".repeat(32), size: 10, notes: "n".into(), minimum_version: None, exe: EXE_NAME.into() }
    }

    #[test]
    fn feed_parsing() {
        let f = feed("0.2.0");
        assert_eq!(Feed::parse(f.to_json().as_bytes()), Ok(f.clone()));
        // The optional fields.
        let min = br#"{"version":"1.0.0","url":"http://127.0.0.1:1/x.zip","sha256":"0000000000000000000000000000000000000000000000000000000000000000","size":5}"#;
        let m = Feed::parse(min).unwrap();
        assert_eq!((m.notes.as_str(), m.minimum_version, m.exe.as_str()), ("", None, EXE_NAME));
        for bad in [
            r#"{"version":"x","url":"https://a/b","sha256":"00","size":5}"#.to_string(),
            feed("0.2.0").to_json().replace("https://example.org/a.zip", "file:///c:/a.zip"),
            feed("0.2.0").to_json().replace(&"ab".repeat(32), "abcd"),
            feed("0.2.0").to_json().replace("\"size\": 10", "\"size\": 0"),
            feed("0.2.0").to_json().replace("\"exe\": \"", "\"exe\": \"../"),
            "not json".into(),
        ] {
            assert!(Feed::parse(bad.as_bytes()).is_err(), "{bad}");
        }
    }

    #[test]
    fn versions() {
        assert!(is_newer("0.1.0", "0.2.0").unwrap());
        assert!(is_newer("0.9.0", "0.10.0").unwrap());
        assert!(!is_newer("0.2.0", "0.1.9").unwrap());
        assert!(!is_newer("0.2.0", "0.2.0").unwrap());
        assert!(is_newer("0.2.0-rc.1", "0.2.0").unwrap());
        assert!(is_newer("0.1.0", "v0.1.1").unwrap());
        assert!(is_newer("0.1.0", "zero").is_err());
        assert_eq!(judge(feed("0.1.0"), "0.1.0"), Ok(Verdict::UpToDate));
        assert_eq!(judge(feed("0.2.0"), "0.1.0"), Ok(Verdict::Update(feed("0.2.0"))));
        let far = Feed { minimum_version: Some("0.1.5".into()), ..feed("0.2.0") };
        assert_eq!(judge(far.clone(), "0.1.0"), Ok(Verdict::Manual(far.clone())));
        assert_eq!(judge(far.clone(), "0.1.5"), Ok(Verdict::Update(far)));
    }

    #[test]
    fn the_built_in_key_reads() {
        assert!(minisign_verify::PublicKey::decode(PUBLIC_KEY.trim()).is_ok());
        assert!(PUBLIC_KEY.contains("7C2972EC9B504161"));
    }

    #[test]
    fn swap_and_clean_up() {
        let dir = std::env::temp_dir().join(format!("ssx3-update-swap-{}", std::process::id()));
        let _ = std::fs::remove_dir_all(&dir);
        std::fs::create_dir_all(&dir).unwrap();
        let exe = dir.join(EXE_NAME);
        std::fs::write(&exe, b"MZ old").unwrap();
        swap(&exe, b"MZ new").unwrap();
        assert_eq!(std::fs::read(&exe).unwrap(), b"MZ new");
        assert_eq!(std::fs::read(old_path(&exe)).unwrap(), b"MZ old");
        // Again over the first's leftover.
        swap(&exe, b"MZ newer").unwrap();
        assert_eq!(std::fs::read(old_path(&exe)).unwrap(), b"MZ new");
        assert!(clean_up(&exe));
        assert!(!old_path(&exe).exists() && !clean_up(&exe));
        // No exe to move aside: an error, nothing left behind.
        let gone = dir.join("missing.exe");
        assert!(swap(&gone, b"MZ").is_err());
        assert!(!with_suffix(&gone, ".new").exists());
        let _ = std::fs::remove_dir_all(&dir);
    }

    #[test]
    fn dev_builds() {
        let dir = std::env::temp_dir().join(format!("ssx3-update-dev-{}", std::process::id()));
        let exe = dir.join("target").join("release").join(EXE_NAME);
        std::fs::create_dir_all(exe.parent().unwrap()).unwrap();
        assert!(!is_dev_build(&exe));
        std::fs::write(dir.join("target").join("CACHEDIR.TAG"), "Signature: 8a477f597d28d172789f06886806bc55").unwrap();
        assert!(is_dev_build(&exe));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
