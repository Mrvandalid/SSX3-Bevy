//! `extract`: writes every file on the disc to a folder, unpacking BIG archives
//! (nested ones too), decompressing RefPack, and converting known formats.

use std::fs;
use std::path::{Path, PathBuf};

use ssx3_formats::big;

use crate::{Result, convert, open_iso};

#[derive(Default)]
struct Stats {
    files: usize,
    bytes: u64,
    converted: usize,
    failed: Vec<String>,
}

pub fn run(iso_path: &str, out: &Path, filter: Option<&str>) -> Result {
    let mut iso = open_iso(iso_path)?;
    let filter = filter.map(|f| f.to_ascii_uppercase());
    let mut stats = Stats::default();
    for entry in iso.walk()? {
        if entry.is_dir || filter.as_deref().is_some_and(|f| !entry.path.to_ascii_uppercase().starts_with(f)) {
            continue;
        }
        let dest = out.join(safe_path(&entry.path));
        let first = iso.read_range(&entry, 0, 16)?;
        if first.starts_with(b"BIGF") || first.starts_with(b"BIG4") {
            let header = iso.read_range(&entry, 0, big::header_len(&first)?)?;
            let index = big::parse_index(&header)?;
            for m in &index.members {
                let raw = iso.read_range(&entry, m.offset.into(), m.size as usize)?;
                write_member(&dest, &m.name, raw, &mut stats);
            }
        } else {
            let data = iso.read(&entry)?;
            write_file(&dest, &data, &mut stats);
        }
        eprintln!("{}  ({} files so far)", entry.path, stats.files);
    }
    println!(
        "wrote {} files ({:.1} MB), converted {}, {} failures",
        stats.files,
        stats.bytes as f64 / 1_048_576.0,
        stats.converted,
        stats.failed.len()
    );
    for f in stats.failed.iter().take(20) {
        println!("  failed: {f}");
    }
    if stats.failed.len() > 20 {
        println!("  … and {} more", stats.failed.len() - 20);
    }
    Ok(())
}

/// Writes one archive member under `dir`, recursing into nested archives.
fn write_member(dir: &Path, name: &str, raw: Vec<u8>, stats: &mut Stats) {
    // Empty members named like `*.mpf` are placeholders, not files.
    if raw.is_empty() && name.contains('*') {
        return;
    }
    let dest = dir.join(safe_path(name));
    let data = match big::unpack(raw) {
        Ok(d) => d,
        Err(e) => {
            stats.failed.push(format!("{}: {e}", dest.display()));
            return;
        }
    };
    if data.starts_with(b"BIGF") || data.starts_with(b"BIG4") {
        match big::parse_index(&data) {
            Ok(index) => {
                for m in &index.members {
                    match data.get(m.offset as usize..m.offset as usize + m.size as usize) {
                        Some(raw) => write_member(&dest, &m.name, raw.to_vec(), stats),
                        None => stats.failed.push(format!("{}/{}: overruns its archive", dest.display(), m.name)),
                    }
                }
            }
            Err(e) => stats.failed.push(format!("{}: {e}", dest.display())),
        }
        return;
    }
    write_file(&dest, &data, stats);
}

fn write_file(dest: &Path, data: &[u8], stats: &mut Stats) {
    let result = (|| -> Result {
        if let Some(parent) = dest.parent() {
            fs::create_dir_all(parent)?;
        }
        fs::write(dest, data)?;
        stats.files += 1;
        stats.bytes += data.len() as u64;
        stats.converted += convert::convert(dest, data)?;
        Ok(())
    })();
    if let Err(e) = result {
        stats.failed.push(format!("{}: {e}", dest.display()));
    }
}

/// A relative path with only normal components: no `..`, roots, drive letters
/// or characters Windows rejects. Some archives name nested archives `*.mpf`.
fn safe_path(name: &str) -> PathBuf {
    name.split(['/', '\\'])
        .filter(|p| !p.is_empty() && *p != "." && *p != "..")
        .map(|p| p.replace([':', '*', '?', '"', '<', '>', '|'], "_"))
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_path_strips_escapes() {
        assert_eq!(safe_path("data\\..\\..\\x/./c:y"), PathBuf::from("data").join("x").join("c_y"));
        assert_eq!(safe_path("/abs"), PathBuf::from("abs"));
        assert_eq!(safe_path("*.mpf"), PathBuf::from("_.mpf"));
    }
}
