//! `ssx3-extract`: reads your own SSX 3 disc image and writes its data as plain files.

use std::fs::File;
use std::io::BufReader;
use std::path::Path;
use std::process::ExitCode;

use ssx3_formats::big;
use ssx3_formats::iso::{Entry, Iso};

const USAGE: &str = "\
usage:
  ssx3-extract list <iso>           list every file on the disc (path, sector, size)
  ssx3-extract peek <iso> <path> [offset] [len]
                                    hex dump part of a file on the disc (default 0, 128 bytes)
  ssx3-extract big <iso> <path>     list a BIG archive's members (name, size, first 4 bytes)
  ssx3-extract extract <iso> <out> [prefix]
                                    write every file (or those under a disc path prefix) to <out>,
                                    unpacking archives and converting known formats
  ssx3-extract audio <out> [--vgmstream <exe>] [--ffmpeg <exe>] [--jobs <n>]
                                    convert extracted speech, sound banks and music to .wav
                                    (vgmstream) and movies to .mpg (ffmpeg); tools default to
                                    $VGMSTREAM_CLI / $FFMPEG, then PATH";

mod audio;
mod convert;
mod extract;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["list", iso] => list(iso),
        ["peek", iso, path, rest @ ..] => peek(iso, path, rest),
        ["big", iso, path] => big_list(iso, path),
        ["extract", iso, out] => extract::run(iso, Path::new(out), None),
        ["extract", iso, out, filter] => extract::run(iso, Path::new(out), Some(filter)),
        ["audio", out, opts @ ..] => audio_cmd(out, opts),
        _ => {
            eprintln!("{USAGE}");
            return ExitCode::from(2);
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

type Result<T = ()> = std::result::Result<T, Box<dyn std::error::Error>>;

fn open_iso(path: &str) -> Result<Iso<BufReader<File>>> {
    Ok(Iso::open(BufReader::new(File::open(path)?))?)
}

fn audio_cmd(out: &str, opts: &[&str]) -> Result {
    let (mut vgmstream, mut ffmpeg, mut jobs) = (None, None, None);
    let mut it = opts.iter();
    while let Some(&flag) = it.next() {
        let value = *it.next().ok_or_else(|| format!("{flag} needs a value"))?;
        match flag {
            "--vgmstream" => vgmstream = Some(value),
            "--ffmpeg" => ffmpeg = Some(value),
            "--jobs" => jobs = Some(value.parse::<usize>()?),
            _ => return Err(format!("unknown option {flag}").into()),
        }
    }
    let tools = audio::Tools::find(vgmstream, ffmpeg)?;
    let jobs = jobs.unwrap_or_else(|| std::thread::available_parallelism().map_or(4, |n| n.get().min(8)));
    audio::run(Path::new(out), &tools, jobs)
}

fn parse_num(s: &str) -> Result<u64> {
    Ok(match s.strip_prefix("0x") {
        Some(hex) => u64::from_str_radix(hex, 16)?,
        None => s.parse()?,
    })
}

fn peek(iso_path: &str, path: &str, rest: &[&str]) -> Result {
    let offset = rest.first().map(|s| parse_num(s)).transpose()?.unwrap_or(0);
    let len = rest.get(1).map(|s| parse_num(s)).transpose()?.unwrap_or(128) as usize;
    let mut iso = open_iso(iso_path)?;
    let entry = iso.find(path)?.ok_or_else(|| format!("{path}: not on the disc"))?;
    let data = iso.read_range(&entry, offset, len)?;
    print!("{}", hexdump(&data, offset));
    Ok(())
}

fn hexdump(data: &[u8], base: u64) -> String {
    let mut out = String::new();
    for (i, row) in data.chunks(16).enumerate() {
        let hex: Vec<String> = row.iter().map(|b| format!("{b:02x}")).collect();
        let text: String = row.iter().map(|&b| if b.is_ascii_graphic() || b == b' ' { b as char } else { '.' }).collect();
        out += &format!("{:08x}  {:<47}  {text}\n", base + 16 * i as u64, hex.join(" "));
    }
    out
}

fn big_list(iso_path: &str, path: &str) -> Result {
    let mut iso = open_iso(iso_path)?;
    let entry = iso.find(path)?.ok_or_else(|| format!("{path}: not on the disc"))?;
    let index = read_big_index(&mut iso, &entry)?;
    for m in &index.members {
        let head = iso.read_range(&entry, m.offset.into(), 4)?;
        let hex: Vec<String> = head.iter().map(|b| format!("{b:02x}")).collect();
        println!("{}\t{}\t{}", m.name, m.size, hex.join(" "));
    }
    Ok(())
}

fn read_big_index(iso: &mut Iso<BufReader<File>>, entry: &Entry) -> Result<big::Index> {
    let first = iso.read_range(entry, 0, 16)?;
    let header = iso.read_range(entry, 0, big::header_len(&first)?)?;
    Ok(big::parse_index(&header)?)
}

fn list(iso_path: &str) -> Result {
    let mut iso = open_iso(iso_path)?;
    for e in iso.walk()? {
        if e.is_dir {
            println!("{}/", e.path);
        } else {
            println!("{}\t{}\t{}", e.path, e.lba, e.size);
        }
    }
    Ok(())
}
