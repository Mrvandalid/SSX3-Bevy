//! The player's install (`docs/install-plan.md`, step 3): which disc image
//! it is, and the game's files extracted once from it into a folder,
//! resumably, then verified.
//!
//! - [`check_image`]: an ISO 9660 image whose `SYSTEM.CNF` boots
//!   `SLES_516.97` or `SLUS_207.72` and whose executable has PCSX2's CRC
//!   of a release the port reads ([`Release`]: PAL 1.00 `CE942B2A`, the
//!   one `tools/pcsx2`'s cheat file is for, PAL 2.00 `2326C5C8`, NTSC-U
//!   `08FFF00D`); any other version, release, console or file is named and
//!   refused.
//! - [`install`]: [`GameData::files`] written under the folder, each one
//!   hashed as it is written and noted in the folder's manifest
//!   ([`MANIFEST`]) once complete, so an interrupted install skips what's
//!   done; then checked against the notes (every size, the hashes of the
//!   big files and of one small file in sixteen; [`verify`] reads them all), and
//!   only then the manifest's last line, `done`, which [`folder_state`]
//!   looks for: a partial install never counts as installed.

use std::collections::HashMap;
use std::fmt;
use std::fs::File;
use std::io::{self, BufReader, Read, Seek, SeekFrom, Write};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Instant;

use crate::data::{DiscFile, GameData};
use crate::iso::Iso;
pub use crate::release::{PAL_EXE, Release, elf_crc};

/// PCSX2's CRC of the PAL 1.00 executable (`elf_crc`).
pub const PAL_CRC: u32 = 0xCE94_2B2A;
/// What the PAL 1.00 disc's install writes ([`GameData::files`]): its files
/// and their bytes (`tests/data_retail.rs` checks both; the others',
/// [`Release::install_size`]).
pub const PAL_FILES: usize = 10120;
pub const PAL_BYTES: u64 = 3_491_837_295;
/// The manifest's name in an install's folder.
pub const MANIFEST: &str = "ssx3-port-install.txt";
const MANIFEST_HEAD: &str = "# The SSX 3 port's install (docs/install-plan.md): size, hash and path of each file written; `done` when verified.";

/// Releases of SSX 3 the port doesn't read, by the executable their
/// `SYSTEM.CNF` boots (`docs/releases.md`; the Japanese one is
/// `SLPM_652.88`, the Korean `SLKA_250.79` on some lists: named only by the
/// volume's name, below).
const OTHER_RELEASES: [(&str, &str); 0] = [];

/// Why an image can't be played.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum ImageError {
    /// It couldn't be opened or read.
    Unreadable(String),
    /// Not a disc image the port knows at all.
    NotAnImage,
    /// Another console's disc image (what it is).
    OtherConsole(String),
    /// A PS2 disc, but not SSX 3 (the executable it boots, if any).
    NotSsx3(Option<String>),
    /// SSX 3, another release (which).
    OtherRelease(String),
    /// A release's executable the port reads, another version of it (the
    /// executable and its CRC).
    OtherVersion(String, u32),
}

impl fmt::Display for ImageError {
    fn fmt(&self, f: &mut fmt::Formatter) -> fmt::Result {
        match self {
            ImageError::Unreadable(e) => write!(f, "The file can't be read: {e}"),
            ImageError::NotAnImage => write!(f, "That isn't a disc image (an ISO 9660 .iso of the PS2 disc)."),
            ImageError::OtherConsole(what) => write!(f, "That is {what}. The port plays the PS2 disc (PAL SLES-51697 or NTSC-U SLUS-20772)."),
            ImageError::NotSsx3(Some(exe)) => write!(f, "That is a PS2 disc, but not SSX 3 (it boots {exe})."),
            ImageError::NotSsx3(None) => write!(f, "That is a disc image, but not of a PS2 game."),
            ImageError::OtherRelease(what) => write!(f, "That is SSX 3, {what}. The port reads the PAL (SLES-51697, versions 1.00 and 2.00) and NTSC-U (SLUS-20772) releases only, for now."),
            ImageError::OtherVersion(exe, crc) => write!(
                f,
                "That is SSX 3 ({exe}), but a version of its executable the port doesn't know (CRC {crc:08X}; it reads {}).",
                Release::ALL.iter().map(|r| format!("{} {:08X}", r.name(), r.crc())).collect::<Vec<_>>().join(", ")
            ),
        }
    }
}

/// The image at `path` checked: `Ok` with its release for a disc the port
/// reads.
pub fn check_image(path: &Path) -> Result<Release, ImageError> {
    let unreadable = |e: io::Error| ImageError::Unreadable(e.to_string());
    let mut file = File::open(path).map_err(unreadable)?;
    let len = file.metadata().map_err(unreadable)?.len();
    if let Some(what) = other_console(&mut file, len) {
        return Err(ImageError::OtherConsole(what));
    }
    let mut iso = Iso::open(BufReader::new(file)).map_err(|_| ImageError::NotAnImage)?;
    let cnf = iso.find("SYSTEM.CNF").ok().flatten().and_then(|e| iso.read(&e).ok());
    let Some(cnf) = cnf else { return Err(ImageError::NotSsx3(None)) };
    let exe = boot_exe(&String::from_utf8_lossy(&cnf)).ok_or(ImageError::NotSsx3(None))?;
    let known = Release::ALL.iter().any(|r| r.exe().eq_ignore_ascii_case(&exe));
    if !known {
        if let Some((_, what)) = OTHER_RELEASES.iter().find(|(e, _): &&(&str, &str)| e.eq_ignore_ascii_case(&exe)) {
            return Err(ImageError::OtherRelease((*what).into()));
        }
        if iso.volume_id.to_ascii_uppercase().contains("SSX") {
            return Err(ImageError::OtherRelease(format!("another release ({exe})")));
        }
        return Err(ImageError::NotSsx3(Some(exe)));
    }
    let entry = iso.find(&exe).ok().flatten().ok_or_else(|| ImageError::NotSsx3(Some(exe.clone())))?;
    let bytes = iso.read(&entry).map_err(|e| ImageError::Unreadable(e.to_string()))?;
    let crc = elf_crc(&bytes);
    match Release::from_crc(crc) {
        Some(r) if r.exe().eq_ignore_ascii_case(&exe) => Ok(r),
        _ => Err(ImageError::OtherVersion(exe, crc)),
    }
}

/// The executable `SYSTEM.CNF`'s `BOOT2` line names (`cdrom0:\SLES_516.97;1`).
fn boot_exe(cnf: &str) -> Option<String> {
    let line = cnf.lines().find(|l| l.trim_start().to_ascii_uppercase().starts_with("BOOT2"))?;
    let value = line.split_once('=')?.1.trim();
    let name = value.rsplit(['\\', '/', ':']).next()?;
    let name = name.split(';').next()?.trim();
    (!name.is_empty()).then(|| name.to_string())
}

/// A GameCube, Wii or Xbox image, named, by their headers' magic.
fn other_console(file: &mut File, len: u64) -> Option<String> {
    let mut at = |offset: u64, n: usize| -> Option<Vec<u8>> {
        if offset + n as u64 > len {
            return None;
        }
        let mut buf = vec![0; n];
        file.seek(SeekFrom::Start(offset)).ok()?;
        file.read_exact(&mut buf).ok()?;
        Some(buf)
    };
    let head = at(0, 0x60)?;
    let title = String::from_utf8_lossy(&head[0x20..0x60]).trim_end_matches(['\0', ' ']).to_string();
    let named = |console: &str| if title.to_ascii_uppercase().contains("SSX") { format!("{console} disc image ({title})") } else { format!("{console} disc image") };
    if head[0x1C..0x20] == [0xC2, 0x33, 0x9F, 0x3D] {
        return Some(named("a GameCube"));
    }
    if head[0x18..0x1C] == [0x5D, 0x1C, 0x9E, 0xA3] {
        return Some(named("a Wii"));
    }
    for base in [0u64, 0x1830_0000, 0x0FD9_0000] {
        if at(base + 0x10000, 20).is_some_and(|m| m == b"MICROSOFT*XBOX*MEDIA") {
            return Some("an Xbox disc image".into());
        }
    }
    None
}

// ---------------------------------------------------------------------------
// The hash.

/// A fast 64-bit hash of a file's bytes, streamed (not cryptographic: it
/// finds a damaged or short file, which is all an install asks).
#[derive(Clone)]
pub struct Hasher {
    lanes: [u64; 4],
    tail: Vec<u8>,
    len: u64,
}

const P1: u64 = 0x9E37_79B1_85EB_CA87;
const P2: u64 = 0xC2B2_AE3D_27D4_EB4F;

impl Default for Hasher {
    fn default() -> Self {
        Hasher { lanes: [P1, P2, P1 ^ P2, !P1], tail: Vec::with_capacity(32), len: 0 }
    }
}

impl Hasher {
    fn block(&mut self, b: &[u8]) {
        for (lane, w) in self.lanes.iter_mut().zip(b.chunks_exact(8)) {
            let w = u64::from_le_bytes(w.try_into().unwrap());
            *lane = (*lane ^ w.wrapping_mul(P2)).rotate_left(31).wrapping_mul(P1);
        }
    }

    pub fn update(&mut self, mut data: &[u8]) {
        self.len += data.len() as u64;
        if !self.tail.is_empty() {
            let take = (32 - self.tail.len()).min(data.len());
            self.tail.extend_from_slice(&data[..take]);
            data = &data[take..];
            if self.tail.len() < 32 {
                return;
            }
            let t = std::mem::take(&mut self.tail);
            self.block(&t);
            self.tail = t;
            self.tail.clear();
        }
        let mut blocks = data.chunks_exact(32);
        for b in &mut blocks {
            self.block(b);
        }
        self.tail.extend_from_slice(blocks.remainder());
    }

    pub fn finish(&self) -> u64 {
        let mut h = self.len.wrapping_mul(P1);
        for (k, lane) in self.lanes.iter().enumerate() {
            h = (h ^ lane.rotate_left(k as u32 * 13)).wrapping_mul(P2).rotate_left(27);
        }
        for &b in &self.tail {
            h = (h ^ u64::from(b)).wrapping_mul(P1).rotate_left(11);
        }
        h ^= h >> 29;
        h = h.wrapping_mul(P2);
        h ^ (h >> 32)
    }
}

// ---------------------------------------------------------------------------
// The manifest.

/// A file the manifest notes as written whole.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Noted {
    pub size: u64,
    pub hash: u64,
}

/// An install's manifest: the files written, and whether all were verified.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct Manifest {
    pub files: HashMap<String, Noted>,
    /// The order they were noted in.
    pub order: Vec<String>,
    pub done: bool,
}

impl Manifest {
    pub fn parse(text: &str) -> Manifest {
        let mut m = Manifest::default();
        for line in text.lines() {
            let mut parts = line.splitn(4, ' ');
            match parts.next() {
                Some("f") => {
                    let (Some(size), Some(hash), Some(path)) = (parts.next(), parts.next(), parts.next()) else { continue };
                    let (Ok(size), Ok(hash)) = (size.parse(), u64::from_str_radix(hash, 16)) else { continue };
                    if m.files.insert(path.to_string(), Noted { size, hash }).is_none() {
                        m.order.push(path.to_string());
                    }
                    m.done = false;
                }
                Some("done") => m.done = true,
                _ => {}
            }
        }
        m
    }

    /// The manifest in `dir` (empty when there is none).
    pub fn load(dir: &Path) -> Manifest {
        std::fs::read_to_string(dir.join(MANIFEST)).map(|t| Manifest::parse(&t)).unwrap_or_default()
    }

    fn line(path: &str, n: Noted) -> String {
        format!("f {} {:016x} {path}\n", n.size, n.hash)
    }
}

/// What a folder holds, as far as the start-up's choice goes (no hashing).
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum FolderState {
    /// An install, verified (its manifest's `done`).
    Installed,
    /// An install started and not finished (or not verified).
    Partial,
    /// The game's files without a manifest: a developer's `ssx3-extract` dump.
    Dump,
    /// Not the game's files.
    Missing,
}

impl FolderState {
    /// Whether the game can be played from it.
    pub fn playable(self) -> bool {
        matches!(self, FolderState::Installed | FolderState::Dump)
    }
}

pub fn folder_state(dir: &Path) -> FolderState {
    let game = Release::ALL.iter().any(|r| dir.join(r.exe()).is_file()) && dir.join("DATA").is_dir();
    if dir.join(MANIFEST).is_file() {
        if Manifest::load(dir).done && game { FolderState::Installed } else { FolderState::Partial }
    } else if game {
        FolderState::Dump
    } else {
        FolderState::Missing
    }
}

// ---------------------------------------------------------------------------
// The install.

/// How far an install is, for its progress bar.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Progress {
    pub phase: Phase,
    pub files_done: usize,
    pub files: usize,
    /// Bytes of the image read so far ([`DiscFile::stored`]) and in all:
    /// the bar's fraction.
    pub stored_done: u64,
    pub stored: u64,
    /// Bytes written (or verified) so far.
    pub written: u64,
    /// Files and stored bytes found already done by an earlier run.
    pub resumed_files: usize,
    pub resumed_stored: u64,
    /// Seconds since this run's copying started.
    pub seconds: f64,
}

impl Progress {
    /// The fraction done, 0-1 (of the phase).
    pub fn fraction(&self) -> f64 {
        if self.stored == 0 { 0.0 } else { self.stored_done as f64 / self.stored as f64 }
    }

    /// Bytes of the image a second, this run.
    pub fn speed(&self) -> f64 {
        if self.seconds <= 0.0 { 0.0 } else { (self.stored_done - self.resumed_stored) as f64 / self.seconds }
    }

    /// Seconds left at this run's speed.
    pub fn eta(&self) -> Option<f64> {
        let speed = self.speed();
        (speed > 0.0).then(|| (self.stored - self.stored_done) as f64 / speed)
    }
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Phase {
    /// Indexing the image's archives.
    #[default]
    Listing,
    Copying,
    Verifying,
    Done,
}

/// How an install ended without an error.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Ended {
    Done,
    Cancelled,
}

/// Writes `src`'s files under `dir` (skipping those an earlier run wrote
/// whole), verifies them all, and marks the install done. `cancel` stops
/// it between two pieces of a file (the file unfinished isn't noted, so it
/// is written again); `progress` is told after each piece.
pub fn install(src: &GameData, dir: &Path, cancel: &AtomicBool, mut progress: impl FnMut(&Progress)) -> io::Result<Ended> {
    let mut p = Progress::default();
    progress(&p);
    let files = src.files();
    if files.is_empty() {
        return Err(io::Error::other("the image holds no files"));
    }
    std::fs::create_dir_all(dir)?;
    let manifest = Manifest::load(dir);
    p.files = files.len();
    p.stored = files.iter().map(|f| f.stored).sum();
    p.phase = Phase::Copying;
    // A run that finds everything done and verified only verifies again.
    let mut out = std::fs::OpenOptions::new().create(true).append(true).open(dir.join(MANIFEST))?;
    if manifest.files.is_empty() {
        writeln!(out, "{MANIFEST_HEAD}")?;
    }
    let mut noted = manifest.files.clone();
    for f in &files {
        if let Some(n) = noted.get(&f.path)
            && std::fs::metadata(dir.join(&f.path)).is_ok_and(|m| m.len() == n.size)
        {
            p.files_done += 1;
            p.stored_done += f.stored;
            p.written += n.size;
            p.resumed_files += 1;
            p.resumed_stored += f.stored;
        }
    }
    progress(&p);
    let start = Instant::now();
    let mut buf = vec![0u8; 1 << 20];
    for f in &files {
        if let Some(n) = noted.get(&f.path)
            && std::fs::metadata(dir.join(&f.path)).is_ok_and(|m| m.len() == n.size)
        {
            continue;
        }
        let Some(n) = copy(src, f, dir, &mut buf, cancel, &mut p, start, &mut progress)? else {
            return Ok(Ended::Cancelled);
        };
        out.write_all(Manifest::line(&f.path, n).as_bytes())?;
        out.flush()?;
        noted.insert(f.path.clone(), n);
        p.files_done += 1;
        p.seconds = start.elapsed().as_secs_f64();
        progress(&p);
    }
    // Every file of the image checked against its note (sampled: `SMALL`).
    match verify_files(dir, files.iter().map(|f| f.path.as_str()), &noted, true, cancel, &mut progress)? {
        Verified::Cancelled => return Ok(Ended::Cancelled),
        Verified::Bad(bad) => return Err(io::Error::other(format!("{} files didn't verify ({}…); install again", bad.len(), bad[0]))),
        Verified::Ok => {}
    }
    out.write_all(b"done\n")?;
    out.sync_all()?;
    p.phase = Phase::Done;
    progress(&p);
    Ok(Ended::Done)
}

/// One file copied and hashed: its note, or `None` if cancelled.
#[allow(clippy::too_many_arguments)]
fn copy(src: &GameData, f: &DiscFile, dir: &Path, buf: &mut [u8], cancel: &AtomicBool, p: &mut Progress, start: Instant, progress: &mut impl FnMut(&Progress)) -> io::Result<Option<Noted>> {
    let dest = dir.join(&f.path);
    if let Some(parent) = dest.parent() {
        std::fs::create_dir_all(parent)?;
    }
    let mut from = src.open(&src.root().join(&f.path))?;
    let total = from.len();
    let mut to = io::BufWriter::with_capacity(1 << 20, File::create(&dest)?);
    let mut hash = Hasher::default();
    let (mut size, stored_before) = (0u64, p.stored_done);
    loop {
        if cancel.load(Ordering::Relaxed) {
            return Ok(None);
        }
        let n = from.read(buf)?;
        if n == 0 {
            break;
        }
        to.write_all(&buf[..n])?;
        hash.update(&buf[..n]);
        size += n as u64;
        p.written += n as u64;
        // The stored bytes counted in proportion through the file.
        p.stored_done = stored_before + f.stored * size / total.max(1);
        p.seconds = start.elapsed().as_secs_f64();
        progress(p);
    }
    to.flush()?;
    p.stored_done = stored_before + f.stored;
    Ok(Some(Noted { size, hash: hash.finish() }))
}

/// What a verification found.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Verified {
    Ok,
    /// The paths missing, short or changed.
    Bad(Vec<String>),
    Cancelled,
}

/// Files below this are hashed one in [`SAMPLE`] when verifying a fresh
/// install (all are size-checked): opening thousands of small files just
/// written costs far more than reading them (a virus scanner looks at each),
/// 45 s against 5 s for the retail disc's.
const SMALL: u64 = 1 << 20;
const SAMPLE: usize = 16;

/// Every file read back and hashed, or with `sample` the big ones and one
/// small one in [`SAMPLE`] (the rest by their sizes).
fn verify_files<'a>(dir: &Path, paths: impl Iterator<Item = &'a str> + Clone, noted: &HashMap<String, Noted>, sample: bool, cancel: &AtomicBool, progress: &mut impl FnMut(&Progress)) -> io::Result<Verified> {
    let mut p = Progress { phase: Phase::Verifying, ..Progress::default() };
    p.files = paths.clone().count();
    p.stored = paths.clone().filter_map(|path| noted.get(path)).map(|n| n.size).sum();
    let start = Instant::now();
    let mut bad = Vec::new();
    let mut buf = vec![0u8; 1 << 20];
    for (k, path) in paths.enumerate() {
        let Some(n) = noted.get(path) else {
            bad.push(path.to_string());
            continue;
        };
        if sample && n.size < SMALL && k % SAMPLE != 0 {
            if !std::fs::metadata(dir.join(path)).is_ok_and(|m| m.len() == n.size) {
                bad.push(path.to_string());
            }
            p.stored_done += n.size;
            p.files_done += 1;
            continue;
        }
        let ok = (|| -> io::Result<bool> {
            let mut file = File::open(dir.join(path))?;
            if file.metadata()?.len() != n.size {
                return Ok(false);
            }
            let mut hash = Hasher::default();
            loop {
                if cancel.load(Ordering::Relaxed) {
                    return Ok(true);
                }
                let k = file.read(&mut buf)?;
                if k == 0 {
                    break;
                }
                hash.update(&buf[..k]);
                p.stored_done += k as u64;
                p.written = p.stored_done;
            }
            Ok(hash.finish() == n.hash)
        })()
        .unwrap_or(false);
        if cancel.load(Ordering::Relaxed) {
            return Ok(Verified::Cancelled);
        }
        if !ok {
            bad.push(path.to_string());
        }
        p.files_done += 1;
        p.seconds = start.elapsed().as_secs_f64();
        progress(&p);
    }
    Ok(if bad.is_empty() { Verified::Ok } else { Verified::Bad(bad) })
}

/// An install verified again (the settings overlay's *Verify*): every file
/// its manifest notes read back. A file found bad loses its `done`, so the
/// next start offers the install again (which rewrites only the bad files).
pub fn verify(dir: &Path, cancel: &AtomicBool, mut progress: impl FnMut(&Progress)) -> io::Result<Verified> {
    let manifest = Manifest::load(dir);
    if manifest.files.is_empty() {
        return Err(io::Error::other(format!("{} has no install manifest", dir.display())));
    }
    let v = verify_files(dir, manifest.order.iter().map(String::as_str), &manifest.files, false, cancel, &mut progress)?;
    if let Verified::Bad(bad) = &v {
        // The bad files' notes dropped and the `done` with them: the next
        // install writes them again.
        let keep: String = manifest.order.iter().filter(|p| !bad.contains(p)).map(|p| Manifest::line(p, manifest.files[p])).collect();
        let tmp = dir.join(format!("{MANIFEST}.tmp"));
        std::fs::write(&tmp, format!("{MANIFEST_HEAD}\n{keep}"))?;
        std::fs::rename(tmp, dir.join(MANIFEST))?;
    }
    Ok(v)
}

/// The image's path an install came from is not kept: the install stands
/// alone. The default folder for one: `%LOCALAPPDATA%\ssx3-port\data` on
/// Windows, `~/Library/Application Support/ssx3-port/data` on macOS,
/// `$XDG_DATA_HOME/ssx3-port/data` (or `~/.local/share/…`) elsewhere;
/// `SSX3_DATA_DIR` names another (tests, a portable copy).
pub fn default_dir() -> Option<PathBuf> {
    let var = |k: &str| std::env::var_os(k).filter(|v| !v.is_empty()).map(PathBuf::from);
    if let Some(d) = var("SSX3_DATA_DIR") {
        return Some(d);
    }
    let base = if cfg!(windows) {
        var("LOCALAPPDATA")
    } else if cfg!(target_os = "macos") {
        var("HOME").map(|h| h.join("Library/Application Support"))
    } else {
        var("XDG_DATA_HOME").or_else(|| var("HOME").map(|h| h.join(".local/share")))
    };
    base.map(|b| b.join("ssx3-port").join("data"))
}

/// What an install of a release's disc needs on the disk: its written
/// bytes (known), with 1% to spare for the file system.
pub fn space_needed(release: Release) -> u64 {
    let bytes = release.install_size().1;
    bytes + bytes / 100
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A one-directory ISO 9660 image of `files` at its root.
    pub(crate) fn iso_of(files: &[(&str, &[u8])], volume: &str) -> Vec<u8> {
        const S: usize = 2048;
        fn record(name: &[u8], lba: u32, size: u32, dir: bool) -> Vec<u8> {
            let len = 33 + name.len() + (name.len() + 1) % 2;
            let mut r = vec![0u8; len];
            r[0] = len as u8;
            r[2..6].copy_from_slice(&lba.to_le_bytes());
            r[10..14].copy_from_slice(&size.to_le_bytes());
            r[25] = if dir { 2 } else { 0 };
            r[32] = name.len() as u8;
            r[33..33 + name.len()].copy_from_slice(name);
            r
        }
        let first = 19;
        let sectors: Vec<usize> = files.iter().map(|(_, d)| d.len().div_ceil(S).max(1)).collect();
        let mut img = vec![0u8; (first + sectors.iter().sum::<usize>()) * S];
        img[16 * S] = 1;
        img[16 * S + 1..16 * S + 6].copy_from_slice(b"CD001");
        img[16 * S + 40..16 * S + 40 + volume.len()].copy_from_slice(volume.as_bytes());
        img[16 * S + 156..16 * S + 190].copy_from_slice(&record(&[0], 18, S as u32, true));
        img[17 * S] = 255;
        img[17 * S + 1..17 * S + 6].copy_from_slice(b"CD001");
        let mut root = [record(&[0], 18, S as u32, true), record(&[1], 18, S as u32, true)].concat();
        let mut lba = first;
        for ((name, data), n) in files.iter().zip(&sectors) {
            root.extend(record(format!("{name};1").as_bytes(), lba as u32, data.len() as u32, false));
            img[lba * S..lba * S + data.len()].copy_from_slice(data);
            lba += n;
        }
        img[18 * S..18 * S + root.len()].copy_from_slice(&root);
        img
    }

    fn write(name: &str, bytes: &[u8]) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("ssx3-installer-{}-{name}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let p = dir.join("image.iso");
        std::fs::write(&p, bytes).unwrap();
        p
    }

    /// An "executable" whose words XOR to `crc`.
    fn exe_with_crc(crc: u32) -> Vec<u8> {
        let mut e = b"\x7fELF0123abcdefgh".to_vec();
        let c = elf_crc(&e) ^ crc;
        e.extend(c.to_le_bytes());
        assert_eq!(elf_crc(&e), crc);
        e
    }

    #[test]
    fn the_three_releases_pass_and_others_are_named() {
        let cnf = |exe: &str| format!("BOOT2 = cdrom0:\\{exe};1\nVER = 1.00\nVMODE = PAL\n");
        for r in Release::ALL {
            let img = iso_of(&[("SYSTEM.CNF", cnf(r.exe()).as_bytes()), (r.exe(), &exe_with_crc(r.crc()))], "SSX3");
            assert_eq!(check_image(&write(r.id(), &img)), Ok(r));
        }
        let pal = iso_of(&[("SYSTEM.CNF", cnf("SLES_516.97").as_bytes()), ("SLES_516.97", &exe_with_crc(0x1234_5678))], "SSX3");
        assert_eq!(check_image(&write("v3", &pal)), Err(ImageError::OtherVersion("SLES_516.97".into(), 0x1234_5678)));
        // The NTSC executable's CRC under the PAL name: not a release.
        let odd = iso_of(&[("SYSTEM.CNF", cnf("SLES_516.97").as_bytes()), ("SLES_516.97", &exe_with_crc(Release::NtscU.crc()))], "SSX3");
        assert!(matches!(check_image(&write("odd", &odd)), Err(ImageError::OtherVersion(..))));
        let us = iso_of(&[("SYSTEM.CNF", cnf("SLUS_207.72").as_bytes()), ("SLUS_207.72", &exe_with_crc(1))], "SSX3");
        let e = check_image(&write("us", &us)).unwrap_err();
        assert!(matches!(&e, ImageError::OtherVersion(x, 1) if x == "SLUS_207.72"), "{e}");
        let jp = iso_of(&[("SYSTEM.CNF", cnf("SLPM_999.99").as_bytes())], "SSX_3");
        assert_eq!(check_image(&write("jp", &jp)), Err(ImageError::OtherRelease("another release (SLPM_999.99)".into())));
        let other = iso_of(&[("SYSTEM.CNF", cnf("SLES_500.00").as_bytes())], "GAME");
        assert_eq!(check_image(&write("other", &other)), Err(ImageError::NotSsx3(Some("SLES_500.00".into()))));
        let pc = iso_of(&[("README.TXT", b"hi")], "CDROM");
        assert_eq!(check_image(&write("pc", &pc)), Err(ImageError::NotSsx3(None)));
    }

    #[test]
    fn garbage_and_other_consoles_are_refused() {
        assert_eq!(check_image(&write("garbage", &[0x55; 100_000])), Err(ImageError::NotAnImage));
        assert_eq!(check_image(&write("tiny", b"hello")), Err(ImageError::NotAnImage));
        let mut gc = vec![0u8; 0x10_0000];
        gc[0x1C..0x20].copy_from_slice(&[0xC2, 0x33, 0x9F, 0x3D]);
        gc[0x20..0x25].copy_from_slice(b"SSX 3");
        let e = check_image(&write("gc", &gc)).unwrap_err();
        assert_eq!(e, ImageError::OtherConsole("a GameCube disc image (SSX 3)".into()));
        let mut xbox = vec![0u8; 0x20_000];
        xbox[0x10000..0x10014].copy_from_slice(b"MICROSOFT*XBOX*MEDIA");
        assert_eq!(check_image(&write("xbox", &xbox)), Err(ImageError::OtherConsole("an Xbox disc image".into())));
        assert!(matches!(check_image(Path::new("Z:/no/such/image.iso")), Err(ImageError::Unreadable(_))));
    }

    #[test]
    fn the_hash_streams() {
        let data: Vec<u8> = (0..10_000u32).map(|i| (i * 7 + i / 13) as u8).collect();
        let mut whole = Hasher::default();
        whole.update(&data);
        for split in [1, 5, 31, 32, 33, 1000] {
            let mut h = Hasher::default();
            for c in data.chunks(split) {
                h.update(c);
            }
            assert_eq!(h.finish(), whole.finish(), "{split}");
        }
        let mut other = data.clone();
        other[5000] ^= 1;
        let mut h = Hasher::default();
        h.update(&other);
        assert_ne!(h.finish(), whole.finish());
        let mut short = Hasher::default();
        short.update(&data[..9999]);
        assert_ne!(short.finish(), whole.finish());
    }

    #[test]
    fn an_install_resumes_and_only_a_verified_one_counts() {
        let files: Vec<(String, Vec<u8>)> = (0..6).map(|i| (format!("F{i}.BIN"), vec![i as u8; 3000 + i * 5000])).collect();
        let mut list: Vec<(&str, &[u8])> = files.iter().map(|(n, d)| (n.as_str(), d.as_slice())).collect();
        let exe = exe_with_crc(PAL_CRC);
        list.push(("SLES_516.97", &exe));
        let image = write("resume", &iso_of(&list, "SSX3"));
        let dir = image.parent().unwrap().join("install");
        let _ = std::fs::remove_dir_all(&dir);
        let src = GameData::iso(&image).unwrap();
        // Cancelled after the third file's first piece.
        let cancel = AtomicBool::new(false);
        let mut seen = 0;
        let ended = install(&src, &dir, &cancel, |p| {
            if p.phase == Phase::Copying && p.files_done == 3 {
                seen += 1;
                cancel.store(true, Ordering::Relaxed);
            }
        })
        .unwrap();
        assert_eq!((ended, seen > 0), (Ended::Cancelled, true));
        let m = Manifest::load(&dir);
        assert_eq!((m.files.len(), m.done), (3, false));
        // Not a game folder anyway (no DATA), and partial with a manifest.
        assert_eq!(folder_state(&dir), FolderState::Partial);
        // A file noted but since cut short is written again.
        let first = m.order[0].clone();
        std::fs::write(dir.join(&first), b"short").unwrap();
        let cancel = AtomicBool::new(false);
        let mut last = Progress::default();
        let mut resumed = None;
        assert_eq!(install(&src, &dir, &cancel, |p| {
            if p.phase == Phase::Copying && resumed.is_none() {
                resumed = Some(p.resumed_files);
            }
            last = p.clone();
        }).unwrap(), Ended::Done);
        assert_eq!(resumed, Some(2));
        assert_eq!(last.phase, Phase::Done);
        let m = Manifest::load(&dir);
        assert_eq!((m.files.len(), m.done), (7, true));
        for (n, d) in &files {
            assert_eq!(&std::fs::read(dir.join(n)).unwrap(), d);
        }
        std::fs::create_dir_all(dir.join("DATA")).unwrap();
        assert_eq!(folder_state(&dir), FolderState::Installed);
        // A file damaged after: verify finds it, and the install is no
        // longer counted as done.
        let mut bytes = std::fs::read(dir.join("F2.BIN")).unwrap();
        bytes[100] ^= 0xFF;
        std::fs::write(dir.join("F2.BIN"), bytes).unwrap();
        assert_eq!(verify(&dir, &AtomicBool::new(false), |_| {}).unwrap(), Verified::Bad(vec!["F2.BIN".into()]));
        assert_eq!(folder_state(&dir), FolderState::Partial);
        assert_eq!(install(&src, &dir, &AtomicBool::new(false), |_| {}).unwrap(), Ended::Done);
        assert_eq!(folder_state(&dir), FolderState::Installed);
        assert_eq!(verify(&dir, &AtomicBool::new(false), |_| {}).unwrap(), Verified::Ok);
        let _ = std::fs::remove_dir_all(image.parent().unwrap());
    }

    #[test]
    fn boot_lines() {
        assert_eq!(boot_exe("BOOT2 = cdrom0:\\SLES_516.97;1\r\nVER = 1.00").as_deref(), Some("SLES_516.97"));
        assert_eq!(boot_exe("boot2=cdrom0:\\SLUS_207.72;1").as_deref(), Some("SLUS_207.72"));
        assert_eq!(boot_exe("VER = 1.00"), None);
    }

    #[test]
    fn the_retail_image_passes() {
        let Some(path) = crate::test_data::iso_path() else { return };
        assert_eq!(check_image(&path), Ok(Release::PalV1));
    }

    /// The other releases' images, where `SSX3_ISO_PAL_V2` and
    /// `SSX3_ISO_NTSC_U` name them.
    #[test]
    fn the_other_retail_images_pass() {
        for (var, r) in [("SSX3_ISO_PAL_V2", Release::PalV2), ("SSX3_ISO_NTSC_U", Release::NtscU)] {
            if let Some(path) = crate::test_data::iso_path_of(var) {
                assert_eq!(check_image(&path), Ok(r));
            }
        }
    }
}
