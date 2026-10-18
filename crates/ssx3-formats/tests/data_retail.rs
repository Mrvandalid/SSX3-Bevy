//! The disc image read through `data` gives every file `ssx3-extract extract`
//! wrote, byte for byte (`SSX3_ISO`, the image, and `SSX3_EXTRACTED`, its dump;
//! skipped without them). What `extract` converts (`.png`, `.json`, split
//! speech `.asf`), what `extract audio` makes (`.wav`, `.mpg`, its links
//! `x.mus.bnk` and `x.ssb.l<location>r<rid>.bnk`, vgmstream's `.txtm`) and
//! the tools' own outputs beside the dump aren't on the disc.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ssx3_formats::data::{DISC_ROOT, GameData};

fn derived(rel: &str) -> bool {
    let ext = rel.rsplit('.').next().unwrap_or("").to_ascii_lowercase();
    let audio_link = ext == "bnk" && (rel.ends_with(".mus.bnk") || rel.contains(".ssb.l"));
    matches!(ext.as_str(), "wav" | "mpg" | "png" | "json" | "asf" | "txtm") || audio_link
}

/// Every file under `dir`, by lowercased relative path.
fn walk_disk(dir: &Path, rel: &str, out: &mut BTreeMap<String, PathBuf>) {
    for e in std::fs::read_dir(dir).unwrap().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let r = if rel.is_empty() { name } else { format!("{rel}/{name}") };
        if e.file_type().unwrap().is_dir() {
            walk_disk(&e.path(), &r, out);
        } else {
            out.insert(r.to_ascii_lowercase(), e.path());
        }
    }
}

fn walk_disc(data: &GameData, dir: &Path, rel: &str, out: &mut BTreeMap<String, PathBuf>) {
    for e in data.read_dir(dir).unwrap().flatten() {
        let name = e.file_name().to_string_lossy().into_owned();
        let r = if rel.is_empty() { name } else { format!("{rel}/{name}") };
        if data.is_dir(&e.path()) {
            walk_disc(data, &e.path(), &r, out);
        } else {
            out.insert(r.to_ascii_lowercase(), e.path());
        }
    }
}

#[test]
fn every_extracted_file_reads_the_same_from_the_disc() {
    let (Some(iso), Some(extracted)) = (std::env::var_os("SSX3_ISO"), std::env::var_os("SSX3_EXTRACTED")) else {
        eprintln!("SSX3_ISO or SSX3_EXTRACTED unset; skipping");
        return;
    };
    let extracted = PathBuf::from(extracted);
    let start = std::time::Instant::now();
    let data = GameData::iso(PathBuf::from(iso)).unwrap();
    let opened = start.elapsed();
    let mut disc = BTreeMap::new();
    walk_disc(&data, Path::new(DISC_ROOT), "", &mut disc);
    let indexed = start.elapsed();
    // The installer's list (`GameData::files`) is the same set.
    let files = data.files();
    let listed: Vec<String> = files.iter().map(|f| f.path.to_ascii_lowercase()).collect();
    assert_eq!(listed.iter().collect::<std::collections::BTreeSet<_>>(), disc.keys().collect(), "files() and the folder walk differ");
    eprintln!("files(): {} files, {:.2} GB stored", files.len(), files.iter().map(|f| f.stored).sum::<u64>() as f64 / 1e9);
    let mut disk = BTreeMap::new();
    walk_disk(&extracted, "", &mut disk);
    // The disc's top level: anything else beside the dump (the code map, surveys) is the tools'.
    let top: Vec<String> = data.read_dir(Path::new(DISC_ROOT)).unwrap().flatten().map(|e| e.file_name().to_string_lossy().to_ascii_lowercase()).collect();
    let from_disc = |rel: &str| top.iter().any(|t| rel.split('/').next() == Some(t.as_str()));
    let missing: Vec<&String> = disk.keys().filter(|r| !disc.contains_key(*r) && from_disc(r) && !derived(r)).collect();
    let extra: Vec<&String> = disc.keys().filter(|r| !disk.contains_key(*r)).collect();
    let (mut same, mut bytes, mut differ) = (0, 0u64, Vec::new());
    for (rel, path) in &disc {
        let Some(on_disk) = disk.get(rel) else { continue };
        let a = data.read(path).unwrap();
        let b = std::fs::read(on_disk).unwrap();
        if *a == *b {
            same += 1;
            bytes += a.len() as u64;
        } else {
            differ.push(rel.clone());
        }
    }
    eprintln!(
        "{same} files ({:.2} GB) identical; image opened in {opened:?}, every archive indexed in {indexed:?}, all read in {:?}; {} files on the disk aren't on the disc (converted or the tools')",
        bytes as f64 / 1e9,
        start.elapsed(),
        disk.len() - same - missing.len(),
    );
    assert!(missing.is_empty(), "{} extracted files not on the disc, e.g. {:?}", missing.len(), &missing[..missing.len().min(10)]);
    assert!(extra.is_empty(), "{} disc files not extracted, e.g. {:?}", extra.len(), &extra[..extra.len().min(10)]);
    assert!(differ.is_empty(), "{} files differ, e.g. {:?}", differ.len(), &differ[..differ.len().min(10)]);
    // What the installer says the PAL 1.0 disc's install writes.
    assert_eq!((same, bytes), (ssx3_formats::installer::PAL_FILES, ssx3_formats::installer::PAL_BYTES), "the install's files and bytes");
}
