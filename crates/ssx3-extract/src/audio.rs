//! `audio`: converts the extracted sound and movie files with external tools.
//!
//! - `*.asf` (split speech lines) → `x.asf.wav`, with vgmstream
//! - `*.bnk` sound banks → one `x.bnk.<n>.wav` per subsong, with vgmstream; it
//!   gives a sound's first region only, so each region on samples of its own
//!   → `x.bnk.<n>.r<k>.wav` (`k` its place in the patch), from a temporary
//!   `x.bnk.<n>.r<k>.tmp.bnk` holding that region alone
//! - music maps (`*.mpf` starting `xDFP`; character models share the extension)
//!   → one `x.mpf.<n>.wav` per segment, read from the `.mus` that `MUSIC.INF` names
//! - loop banks (`*.mus` starting `BNKl`) → hard-linked as `x.mus.bnk`, then as banks
//! - `*.mpc` movies' audio (their `SC*` chunks, `ssx3_formats::movie`) →
//!   `x.mpc.wav`, through a temporary `x.mpc.tmp.asf` holding those chunks,
//!   with vgmstream (the port decodes the video itself: `ssx3-game`'s
//!   `movie.rs`); nothing for the three movies without audio
//! - `*.mpc` movies → `x.mpc.mpg` (the MPEG-2 video copied as-is, for
//!   watching outside the port), with ffmpeg
//! - each world's location banks (`.ssb` kind 20, `BNKl`, rid 0 and 1: the
//!   game's banks 8 and 9) → `x.ssb.l<location>r<rid>.bnk`, then as banks
//!
//! Existing outputs are skipped, so the command can be re-run after a failure.

use std::collections::BTreeSet;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use ssx3_formats::ea_audio::Bank;

use crate::Result;

pub struct Tools {
    pub vgmstream: PathBuf,
    pub ffmpeg: Option<PathBuf>,
}

impl Tools {
    /// Each tool from its flag, else its environment variable, else `PATH`.
    pub fn find(vgmstream: Option<&str>, ffmpeg: Option<&str>) -> Result<Self> {
        let vgmstream = locate(vgmstream, "VGMSTREAM_CLI", "vgmstream-cli").ok_or(
            "vgmstream-cli not found: pass --vgmstream <path>, set VGMSTREAM_CLI, or add it to PATH",
        )?;
        let ffmpeg = locate(ffmpeg, "FFMPEG", "ffmpeg");
        if ffmpeg.is_none() {
            eprintln!("ffmpeg not found (--ffmpeg, FFMPEG or PATH): movies will be skipped");
        }
        Ok(Self { vgmstream, ffmpeg })
    }
}

fn locate(flag: Option<&str>, env: &str, exe: &str) -> Option<PathBuf> {
    if let Some(path) = flag.map(PathBuf::from).or_else(|| std::env::var_os(env).map(PathBuf::from)) {
        return path.is_file().then_some(path);
    }
    let names = [format!("{exe}.exe"), exe.to_string()];
    std::env::split_paths(&std::env::var_os("PATH")?)
        .flat_map(|dir| names.iter().map(move |n| dir.join(n)))
        .find(|p| p.is_file())
}

enum Job {
    /// One stream → `x.asf.wav`.
    Single(PathBuf),
    /// Every subsong → `x.bnk.<n>.wav`.
    Subsongs(PathBuf),
    /// A bank's region on samples of its own → `out`, through `tmp`.
    Region { bank: PathBuf, slot: usize, region: usize, tmp: PathBuf, out: PathBuf },
    Movie(PathBuf),
    /// A movie's audio chunks → `x.mpc.wav`, through `x.mpc.tmp.asf`.
    MovieAudio(PathBuf),
}

/// A bank's regions on samples other than their sound's first region's
/// (`Patch::own_samples`), each as a job unless its WAV is there.
fn region_jobs(bank: &Path, files: &BTreeSet<PathBuf>) -> Result<Vec<Job>> {
    let Ok(b) = Bank::parse(&std::fs::read(bank)?) else { return Ok(Vec::new()) };
    let mut jobs = Vec::new();
    for (slot, patch) in b.slots.iter().enumerate() {
        let (Some(patch), Some(n)) = (patch, b.subsong(slot)) else { continue };
        for region in (0..patch.regions.len()).filter(|&k| patch.own_samples(k)) {
            let out = suffixed(bank, &format!(".{n}.r{region}.wav"));
            if !files.contains(&out) {
                let tmp = suffixed(bank, &format!(".{n}.r{region}.tmp.bnk"));
                jobs.push(Job::Region { bank: bank.to_path_buf(), slot, region, tmp, out });
            }
        }
    }
    Ok(jobs)
}

pub fn run(dir: &Path, tools: &Tools, jobs: usize) -> Result {
    let mut files = BTreeSet::new();
    collect(dir, &mut files)?;
    if write_world_banks(&files)? {
        files.clear();
        collect(dir, &mut files)?;
    }
    write_music_maps(&files)?;
    let lower = |p: &Path| p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase());
    let has = |p: &Path, suffix: &str| files.contains(&suffixed(p, suffix));
    let mut todo = Vec::new();
    let mut skipped = 0;
    for f in &files {
        let job = match lower(f).as_deref() {
            // A movie's audio left behind by an interrupted run.
            Some("asf") if f.to_string_lossy().to_ascii_lowercase().ends_with(".mpc.tmp.asf") => {
                std::fs::remove_file(f)?;
                continue;
            }
            Some("asf") => (!has(f, ".wav")).then(|| Job::Single(f.clone())),
            // A region's bank left behind by an interrupted run.
            Some("bnk") if f.to_string_lossy().to_ascii_lowercase().ends_with(".tmp.bnk") => {
                std::fs::remove_file(f)?;
                continue;
            }
            // Subsong numbering starts at 1.
            Some("bnk") => {
                todo.extend(region_jobs(f, &files)?);
                (!has(f, ".1.wav")).then(|| Job::Subsongs(f.clone()))
            }
            Some("mpf") if magic(f)? == *b"xDFP" => (!has(f, ".1.wav")).then(|| Job::Subsongs(f.clone())),
            // vgmstream only opens banks with a bank extension; a hard link costs no space.
            Some("mus") if magic(f)? == *b"BNKl" => {
                let link = suffixed(f, ".bnk");
                if files.contains(&link) {
                    continue; // queued (or done) under its `.bnk` name
                }
                if std::fs::hard_link(f, &link).is_err() {
                    std::fs::copy(f, &link)?;
                }
                todo.extend(region_jobs(&link, &files)?);
                Some(Job::Subsongs(link))
            }
            Some("mpc") => {
                if tools.ffmpeg.is_some() && !has(f, ".mpg") {
                    todo.push(Job::Movie(f.clone()));
                }
                (!has(f, ".wav")).then(|| Job::MovieAudio(f.clone()))
            }
            _ => continue,
        };
        match job {
            Some(j) => todo.push(j),
            None => skipped += 1,
        }
    }
    eprintln!("{} files to convert, {skipped} already done, {jobs} at a time", todo.len());

    let next = AtomicUsize::new(0);
    let done = AtomicUsize::new(0);
    let failed = Mutex::new(Vec::new());
    std::thread::scope(|s| {
        for _ in 0..jobs.max(1) {
            s.spawn(|| {
                while let Some(job) = todo.get(next.fetch_add(1, Ordering::Relaxed)) {
                    if let Err(e) = convert(job, tools) {
                        failed.lock().unwrap().push(e);
                    }
                    let n = done.fetch_add(1, Ordering::Relaxed) + 1;
                    if n.is_multiple_of(500) {
                        eprintln!("{n}/{}", todo.len());
                    }
                }
            });
        }
    });

    let failed = failed.into_inner().unwrap();
    println!("converted {} files, {} failures", todo.len() - failed.len(), failed.len());
    for f in failed.iter().take(20) {
        println!("  failed: {f}");
    }
    if failed.len() > 20 {
        println!("  … and {} more", failed.len() - 20);
    }
    Ok(())
}

fn convert(job: &Job, tools: &Tools) -> std::result::Result<(), String> {
    let (input, mut cmd) = match job {
        Job::Single(f) => {
            let mut c = Command::new(&tools.vgmstream);
            // -i: play once, ignoring loop points (no repeats or fade-out).
            c.arg("-i").arg("-o").arg(suffixed(f, ".wav")).arg(f);
            (f, c)
        }
        Job::Subsongs(f) => {
            let mut c = Command::new(&tools.vgmstream);
            // ?f expands to the input path exactly as given (directory and extension
            // included), ?s to the subsong number, so outputs land next to the input.
            c.args(["-i", "-S", "0", "-o", "?f.?s.wav"]).arg(f);
            (f, c)
        }
        Job::Region { bank, slot, region, tmp, out } => {
            let failed = |e: &dyn std::fmt::Display| format!("{} slot {slot} region {region}: {e}", bank.display());
            let data = std::fs::read(bank).map_err(|e| failed(&e))?;
            std::fs::write(tmp, Bank::region_bank(&data, *slot, *region).map_err(|e| failed(&e))?).map_err(|e| failed(&e))?;
            let mut c = Command::new(&tools.vgmstream);
            c.arg("-i").arg("-o").arg(out).arg(tmp);
            (bank, c)
        }
        Job::MovieAudio(f) => {
            let failed = |e: &dyn std::fmt::Display| format!("{}: {e}", f.display());
            let audio = ssx3_formats::movie::audio_stream(&std::fs::read(f).map_err(|e| failed(&e))?).map_err(|e| failed(&e))?;
            if audio.is_empty() {
                return Ok(()); // a silent movie
            }
            let tmp = suffixed(f, ".tmp.asf");
            std::fs::write(&tmp, audio).map_err(|e| failed(&e))?;
            let mut c = Command::new(&tools.vgmstream);
            c.arg("-i").arg("-o").arg(suffixed(f, ".wav")).arg(&tmp);
            (f, c)
        }
        Job::Movie(f) => {
            let mut c = Command::new(tools.ffmpeg.as_ref().expect("movies are queued only with ffmpeg"));
            c.args(["-hide_banner", "-v", "error", "-n", "-i"]).arg(f).args(["-c:v", "copy"]).arg(suffixed(f, ".mpg"));
            (f, c)
        }
    };
    let out = cmd.output();
    if let Job::Region { tmp, .. } = job {
        let _ = std::fs::remove_file(tmp);
    }
    if let Job::MovieAudio(f) = job {
        let _ = std::fs::remove_file(suffixed(f, ".tmp.asf"));
    }
    let out = out.map_err(|e| format!("{}: {e}", input.display()))?;
    // vgmstream exits 0 even when it can't write its output, so check for the file.
    let expected = match job {
        Job::Single(f) => suffixed(f, ".wav"),
        Job::Subsongs(f) => suffixed(f, ".1.wav"),
        Job::Region { out, .. } => out.clone(),
        Job::Movie(f) => suffixed(f, ".mpg"),
        Job::MovieAudio(f) => suffixed(f, ".wav"),
    };
    if out.status.success() && expected.is_file() {
        return Ok(());
    }
    let text = String::from_utf8_lossy(if out.stderr.is_empty() { &out.stdout } else { &out.stderr }).into_owned();
    let last = text.lines().rev().find(|l| !l.trim().is_empty()).unwrap_or("no output");
    Err(format!("{}: {last}", input.display()))
}

/// The first four bytes of a file (zeros if it is shorter).
fn magic(path: &Path) -> Result<[u8; 4]> {
    use std::io::Read;
    let mut buf = [0u8; 4];
    let _ = std::fs::File::open(path)?.read(&mut buf)?;
    Ok(buf)
}

/// Most music maps read `<name>.mus`; four read a differently named file, given
/// by `PATHDATA`/`MUSDATA` pairs in `CONFIG/MUSIC.INF`. vgmstream takes such
/// pairs from a `.txtm` file (`map.mpf: data.mus`) in the map's folder.
fn write_music_maps(files: &BTreeSet<PathBuf>) -> Result {
    let name_is = |p: &Path, n: &str| p.file_name().is_some_and(|f| f.to_string_lossy().eq_ignore_ascii_case(n));
    let Some(inf) = files.iter().find(|p| name_is(p, "MUSIC.INF")) else { return Ok(()) };
    let text = String::from_utf8_lossy(&std::fs::read(inf)?).into_owned();
    let value = |line: &str, key: &str| -> Option<String> {
        let (k, v) = line.split_once('=')?;
        (k.trim().eq_ignore_ascii_case(key)).then(|| v.trim().trim_matches('"').to_string())
    };
    let mut maps: std::collections::BTreeMap<PathBuf, Vec<String>> = Default::default();
    let mut path_data: Option<String> = None;
    for line in text.lines() {
        if let Some(v) = value(line, "PATHDATA") {
            path_data = Some(v);
        } else if let Some(mus) = value(line, "MUSDATA") {
            let Some(mpf) = path_data.take() else { continue };
            let stem = |n: &str| n.rsplit_once('.').map_or(n, |(s, _)| s).to_ascii_lowercase();
            if stem(&mpf) == stem(&mus) {
                continue;
            }
            for map in files.iter().filter(|p| name_is(p, &mpf)) {
                let dir = map.parent().unwrap_or(Path::new(".")).to_path_buf();
                maps.entry(dir).or_default().push(format!("{mpf}: {mus}"));
            }
        }
    }
    for (dir, lines) in maps {
        std::fs::write(dir.join(".txtm"), lines.join("
") + "
")?;
    }
    Ok(())
}

/// Each `.ssb` world's location banks (kind 20, `BNKl`; `0x2869D0` loads
/// rid r into bank 8 + r) written beside it as `x.ssb.l<location>r<rid>.bnk`
/// for the bank conversion, where missing or changed. True when it wrote one.
fn write_world_banks(files: &BTreeSet<PathBuf>) -> Result<bool> {
    use ssx3_formats::world::ssb;
    let mut wrote = false;
    for f in files.iter().filter(|f| f.extension().is_some_and(|e| e.eq_ignore_ascii_case("ssb"))) {
        let data = std::fs::read(f)?;
        let mut seen = BTreeSet::new();
        for group in ssb::groups(&data)? {
            for b in ssb::blocks(&group)? {
                if b.kind != ssb::kind::AUDIO_BANK || !b.data.starts_with(b"BNKl") || !seen.insert((b.track, b.rid)) {
                    continue;
                }
                let out = suffixed(f, &format!(".l{:02}r{}.bnk", b.track, b.rid));
                if std::fs::read(&out).ok().as_deref() != Some(b.data) {
                    std::fs::write(&out, b.data)?;
                    wrote = true;
                }
            }
        }
    }
    Ok(wrote)
}

fn suffixed(p: &Path, suffix: &str) -> PathBuf {
    let mut s = p.as_os_str().to_owned();
    s.push(suffix);
    s.into()
}

fn collect(dir: &Path, out: &mut BTreeSet<PathBuf>) -> Result {
    for entry in std::fs::read_dir(dir)? {
        let path = entry?.path();
        if path.is_dir() {
            collect(&path, out)?;
        } else {
            out.insert(path);
        }
    }
    Ok(())
}
