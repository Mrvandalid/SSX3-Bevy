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
                                    convert extracted speech, sound banks, music and the movies'
                                    audio to .wav (vgmstream), and movies to .mpg (ffmpeg,
                                    optional: the port decodes them itself); tools default to
                                    $VGMSTREAM_CLI / $FFMPEG, then PATH
  ssx3-extract world-stats <bam.ssb>
                                    count the world's blocks by kind
  ssx3-extract world-pages <bam.ssb> [location]
                                    the stream index's pages (bam.sdb beside it): owner, chunks
                                    on disc, sizes by memory class, instances and patches on each
  ssx3-extract world-textures <bam.ssb> <dir>
                                    decode the world's textures and lightmaps to PNG
  ssx3-extract world-dump <bam.ssb> <kind> <count> <dir>
                                    write the first <count> raw blocks of a kind to <dir>
  ssx3-extract vu-programs <SLES_516.97>
                                    list the executable's VU microprogram uploads (VIF MPG)
  ssx3-extract vu-dis <SLES_516.97> <mpg-address>
                                    disassemble the microprogram whose first upload is there
  ssx3-extract code-map <SLES_516.97> <out.csv>
                                    every function found in the code, its callers, callees and
                                    status in docs/code (run from the repository's root); a
                                    summary to stdout and <out>.md
  ssx3-extract code-calls <SLES_516.97> <address>
                                    the function holding an address, its callers and callees
  ssx3-extract code-refs <SLES_516.97> <address>
                                    calls, jumps, data words, lui pairs and gp-relative accesses
                                    that refer to an address
  ssx3-extract code-field <SLES_516.97> <offset> [loads|stores]
                                    the loads and stores at that offset from any register (who
                                    reads or writes a struct field), by function
  ssx3-extract code-strings <SLES_516.97> <from> <to> [per-function]
                                    the strings each function in a range refers to
  ssx3-extract elf-words <SLES_516.97> <address> [count]
                                    words in the executable's image (hex, signed, float)
  ssx3-extract release-files <iso a> <iso b>
                                    two releases' files compared by size and hash, by folder
  ssx3-extract release-map <exe a> <exe b> [<out.rs> <NAME>]
                                    two releases' executables matched (functions, code changes,
                                    data); with <out.rs>, the address map from a to b as a table
                                    (docs/releases.md; run from the repository's root)
  ssx3-extract crisp-ui <extracted> [<preview dir>]
                                    the crisp-ui mod's survey: the UI's pictures flat or not, traced or not
  ssx3-extract vector-font <extracted> <out.png> [<face.ttf>[@weight] ...]
                                    the vector-font mod's faces (else the given ones) beside the game's
                                    fonts: some of its strings in each, at 2x
  ssx3-extract hd-match <pack dir> <extracted> <out.toml> [--pairs <dir>]
                                    match a Dolphin HD texture pack's DDS to the PS2 textures by
                                    content; writes the mapping to <out> (in the pack's folder,
                                    never the repository), <out>.review.txt and <out>.dds.csv;
                                    --pairs writes each DDS beside its best match as PNG for
                                    checking by eye (docs/mods.md)";

mod audio;
mod code;
mod convert;
mod crisp_ui;
mod extract;
mod release;
mod hd_match;
mod rider_survey;
mod vector_font;
mod vu;
mod world;
mod world_models;

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let result = match args.iter().map(String::as_str).collect::<Vec<_>>().as_slice() {
        ["list", iso] => list(iso),
        ["peek", iso, path, rest @ ..] => peek(iso, path, rest),
        ["big", iso, path] => big_list(iso, path),
        ["extract", iso, out] => extract::run(iso, Path::new(out), None),
        ["extract", iso, out, filter] => extract::run(iso, Path::new(out), Some(filter)),
        ["audio", out, opts @ ..] => audio_cmd(out, opts),
        ["world-stats", ssb] => world::stats(Path::new(ssb)),
        ["world-patches", ssb] => world::patches(Path::new(ssb)),
        ["world-pages", ssb] => world::pages(Path::new(ssb), None),
        ["world-pages", ssb, location] => (|| world::pages(Path::new(ssb), Some(location.parse()?)))(),
        ["world-paths", ssb] => world::paths(Path::new(ssb), None),
        ["world-paths", ssb, location] => (|| world::paths(Path::new(ssb), Some(location.parse()?)))(),
        ["world-models", ssb] => world_models::run(Path::new(ssb)),
        ["world-alpha", ssb] => world_models::alpha(Path::new(ssb)),
        ["world-collision", ssb] => world_models::collision(Path::new(ssb)),
        ["world-near", ssb, loc, at, radius] => (|| {
            let v: Vec<f32> = at.split(',').map(|x| x.trim().parse()).collect::<std::result::Result<_, _>>()?;
            world_models::near(Path::new(ssb), loc.parse()?, [v[0], v[1], v[2]], radius.parse()?)
        })(),
        ["world-materials", ssb, tex] => (|| {
            let t: Vec<i16> = tex.split(',').map(|x| x.trim().parse()).collect::<std::result::Result<_, _>>()?;
            world_models::materials(Path::new(ssb), &t)
        })(),
        ["world-material-flags", ssb] => world_models::material_flags(Path::new(ssb)),
        ["world-model", ssb, name] => world_models::model(Path::new(ssb), name),
        ["world-env", ssb] => world_models::env_maps(Path::new(ssb)),
        ["world-helpers", ssb, tex] => (|| world_models::helpers(Path::new(ssb), tex.parse()?))(),
        ["world-splines", ssb, loc] => (|| world_models::splines(Path::new(ssb), loc.parse()?))(),
        ["rider-stances", out, rider] => rider_survey::stances(Path::new(out), rider),
        ["rider-parts", out, rider] => rider_survey::parts(Path::new(out), rider),
        ["world-near-race", ssb, loc] => (|| world_models::near_race(Path::new(ssb), loc.parse()?))(),
        ["world-seams", ssb] => world::seams(Path::new(ssb), None),
        ["world-seams", ssb, location] => (|| world::seams(Path::new(ssb), Some(location.parse()?)))(),
        ["world-lightmap-fit", ssb, track] => (|| world::lightmap_fit(Path::new(ssb), track.parse()?))(),
        ["world-blocks", ssb, kind] => (|| world::blocks(Path::new(ssb), kind.parse()?))(),
        ["world-textures", ssb, dir] => world::textures(Path::new(ssb), Path::new(dir), usize::MAX),
        ["vu-programs", exe] => vu::programs(Path::new(exe)),
        ["vu-dis", exe, at] => vu::disassemble(Path::new(exe), at),
        ["code-map", exe, out] => code::map(Path::new(exe), Path::new(out)),
        ["code-calls", exe, at] => code::calls(Path::new(exe), at),
        ["code-refs", exe, at] => code::refs(Path::new(exe), at),
        ["code-field", exe, off] => code::field(Path::new(exe), off, None),
        ["code-field", exe, off, kind] => code::field(Path::new(exe), off, Some(kind)),
        ["code-strings", exe, from, to] => code::strings(Path::new(exe), from, to, None),
        ["code-strings", exe, from, to, n] => code::strings(Path::new(exe), from, to, Some(n)),
        ["release-files", a, b] => release::files(Path::new(a), Path::new(b)),
        ["release-map", a, b] => release::exes(Path::new(a), Path::new(b), None),
        ["release-map", a, b, out, name] => release::exes(Path::new(a), Path::new(b), Some((Path::new(out), name))),
        ["elf-words", exe, at] => code::words(Path::new(exe), at, None),
        ["elf-words", exe, at, n] => code::words(Path::new(exe), at, Some(n)),
        ["world-dump", ssb, kind, count, dir] => (|| world::dump(Path::new(ssb), kind.parse()?, count.parse()?, Path::new(dir)))(),
        ["crisp-ui", extracted] => crisp_ui::run(Path::new(extracted), None),
        ["crisp-ui", extracted, previews] => crisp_ui::run(Path::new(extracted), Some(Path::new(previews))),
        ["vector-font", extracted, out, faces @ ..] => vector_font::run(Path::new(extracted), Path::new(out), faces),
        ["hd-match", pack, extracted, out] => hd_match::run(Path::new(pack), Path::new(extracted), Path::new(out), None),
        ["hd-match", pack, extracted, out, "--pairs", dir] => hd_match::run(Path::new(pack), Path::new(extracted), Path::new(out), Some(Path::new(dir))),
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
