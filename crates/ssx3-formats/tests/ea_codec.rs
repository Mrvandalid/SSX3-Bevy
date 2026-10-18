//! The native decoders against vgmstream's WAVs (`ssx3-extract audio`), sample
//! for sample: every bank sound and region, speech line, music part and
//! movie track under `SSX3_EXTRACTED`. Skipped without it.
//! `EA_CODEC_ONLY=bank|speech|music|movie` checks one kind,
//! `EA_CODEC_LIMIT=n` the first `n` files of each, `EA_CODEC_FILE=s` the banks
//! and maps whose path holds `s`, `EA_CODEC_OUT=dir` writes every mismatch there.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use ssx3_formats::{ea_audio, ea_codec, movie, path_map};

fn wav(path: &Path) -> Option<(usize, u32, Vec<i16>)> {
    let b = std::fs::read(path).ok()?;
    let (mut ch, mut rate, mut data) = (0, 0, None);
    let mut pos = 12;
    while pos + 8 <= b.len() {
        let len = u32::from_le_bytes(b[pos + 4..pos + 8].try_into().unwrap()) as usize;
        let body = &b[pos + 8..(pos + 8 + len).min(b.len())];
        match &b[pos..pos + 4] {
            b"fmt " => {
                ch = usize::from(u16::from_le_bytes([body[2], body[3]]));
                rate = u32::from_le_bytes(body[4..8].try_into().unwrap());
            }
            b"data" => data = Some(body.chunks_exact(2).map(|s| i16::from_le_bytes([s[0], s[1]])).collect()),
            _ => {}
        }
        pos += 8 + len + (len & 1);
    }
    Some((ch, rate, data?))
}

#[derive(Default)]
struct Tally {
    files: usize,
    exact: usize,
    missing_wav: usize,
    /// Time spent decoding, and the audio decoded (seconds).
    decode_secs: f64,
    audio_secs: f64,
    errors: Vec<String>,
    mismatched: Vec<String>,
    diff_samples: usize,
    max_diff: i32,
    stereo_mt: usize,
    tail_only: usize,
    /// Mismatches vgmstream can't be the reference for (listed, not failed):
    /// the intro of a loop in the first MicroTalk frame, stereo MicroTalk.
    known: Vec<String>,
}

impl Tally {
    fn check(&mut self, what: &str, got: ssx3_formats::Result<ea_codec::Sound>, wav_path: &Path) {
        self.check_played(what, got, wav_path, None);
    }

    /// `played`: the samples (interleaved) a looped sound ever sounds, up
    /// to its loop's end; past them the decoders may differ (a tail only).
    fn check_played(&mut self, what: &str, got: ssx3_formats::Result<ea_codec::Sound>, wav_path: &Path, played: Option<usize>) {
        self.check_known(what, got, wav_path, played, |_, _| false);
    }

    /// `known(first, last)`: whether a mismatch from interleaved sample
    /// `first` to `last` is one of the known differences.
    fn check_known(&mut self, what: &str, got: ssx3_formats::Result<ea_codec::Sound>, wav_path: &Path, played: Option<usize>, known: impl Fn(usize, usize) -> bool) {
        let Some((ch, rate, want)) = wav(wav_path) else {
            self.missing_wav += 1;
            return;
        };
        self.files += 1;
        let got = match got {
            Ok(g) => g,
            Err(e) => {
                self.errors.push(format!("{what}: {e}"));
                return;
            }
        };
        let diffs = got.samples.iter().zip(&want).filter(|(a, b)| a != b).count();
        let max = got.samples.iter().zip(&want).map(|(&a, &b)| (i32::from(a) - i32::from(b)).abs()).max().unwrap_or(0);
        let same_until = |n: usize| got.samples[..n.min(got.samples.len())] == want[..n.min(want.len())];
        if got.channels == ch && got.rate == rate && got.samples.len() == want.len() && diffs == 0 {
            self.exact += 1;
        } else if got.channels == ch && got.rate == rate && got.samples.len() == want.len() && played.is_some_and(same_until) {
            self.exact += 1;
            self.tail_only += 1;
        } else {
            let first = got.samples.iter().zip(&want).position(|(a, b)| a != b);
            self.mismatched.push(format!(
                "{what}: ch {}/{ch} rate {}/{rate} len {}/{} diffs {diffs} max {max} first {first:?} last {:?}",
                got.channels,
                got.rate,
                got.samples.len(),
                want.len(),
                got.samples.iter().zip(&want).rposition(|(a, b)| a != b)
            ));
            let last = got.samples.iter().zip(&want).rposition(|(a, b)| a != b);
            if got.samples.len() == want.len() && first.zip(last).is_some_and(|(a, b)| known(a, b)) {
                self.known.push(self.mismatched.pop().unwrap());
                return;
            }
            self.diff_samples += diffs;
            self.max_diff = self.max_diff.max(max);
        }
    }

    /// `decode` run and timed.
    fn time(&mut self, decode: impl FnOnce() -> ssx3_formats::Result<ea_codec::Sound>) -> ssx3_formats::Result<ea_codec::Sound> {
        let t = std::time::Instant::now();
        let got = decode();
        self.decode_secs += t.elapsed().as_secs_f64();
        if let Ok(g) = &got {
            self.audio_secs += g.frames() as f64 / f64::from(g.rate.max(1));
        }
        got
    }

    fn report(&self, kind: &str) -> bool {
        println!("{kind}: {:.0} s of audio decoded in {:.2} s ({:.0}× real time)", self.audio_secs, self.decode_secs, self.audio_secs / self.decode_secs.max(1e-9));
        println!(
            "{kind}: {} files, {} exact, {} mismatched ({} samples differ, max {}), {} errors, {} without a WAV, {} stereo MicroTalk compared by their first channel, {} looped sounds differing only past their loop, {} known differences",
            self.files,
            self.exact,
            self.mismatched.len(),
            self.diff_samples,
            self.max_diff,
            self.errors.len(),
            self.missing_wav,
            self.stereo_mt,
            self.tail_only,
            self.known.len()
        );
        if let Some(out) = std::env::var_os("EA_CODEC_OUT") {
            let all: Vec<&String> = self.errors.iter().chain(&self.mismatched).collect();
            std::fs::write(PathBuf::from(out).join(format!("{kind}.txt")), all.iter().map(|s| format!("{s}\n")).collect::<String>()).unwrap();
        }
        for m in &self.known {
            println!("  known: {m}");
        }
        for m in self.errors.iter().chain(&self.mismatched).take(12) {
            println!("  {m}");
        }
        self.errors.is_empty() && self.mismatched.is_empty()
    }
}

fn collect(dir: &Path, out: &mut Vec<PathBuf>) {
    for e in std::fs::read_dir(dir).into_iter().flatten().flatten() {
        let p = e.path();
        if p.is_dir() {
            collect(&p, out);
        } else {
            out.push(p);
        }
    }
}

fn suffixed(p: &Path, s: &str) -> PathBuf {
    let mut o = p.as_os_str().to_owned();
    o.push(s);
    o.into()
}

fn ext(p: &Path) -> String {
    p.extension().map(|e| e.to_string_lossy().to_ascii_lowercase()).unwrap_or_default()
}

#[test]
fn decoders_match_vgmstream() {
    let Some(root) = std::env::var_os("SSX3_EXTRACTED").map(PathBuf::from) else {
        eprintln!("SSX3_EXTRACTED not set: skipped");
        return;
    };
    let only = std::env::var("EA_CODEC_ONLY").ok();
    let limit = std::env::var("EA_CODEC_LIMIT").ok().and_then(|v| v.parse().ok()).unwrap_or(usize::MAX);
    let on = |k: &str| only.as_deref().is_none_or(|o| o.split(',').any(|x| x == k));
    let mut files = Vec::new();
    collect(&root.join("DATA"), &mut files);
    files.sort();
    let mut ok = true;

    if on("bank") {
        let mut t = Tally::default();
        // Every bank (loop banks under their `.mus.bnk` link, the worlds'
        // location banks as `ssb.l…r….bnk`), not the region cuts' leftovers.
        let pick = std::env::var("EA_CODEC_FILE").unwrap_or_default();
        for f in files.iter().filter(|f| ext(f) == "bnk" && !f.to_string_lossy().ends_with(".tmp.bnk") && f.to_string_lossy().contains(&pick)).take(limit) {
            let data = std::fs::read(f).unwrap();
            let Ok(bank) = ea_audio::Bank::parse(&data) else { continue };
            for (slot, patch) in bank.slots.iter().enumerate() {
                let (Some(patch), Some(n)) = (patch, bank.subsong(slot)) else { continue };
                for (k, r) in patch.regions.iter().enumerate() {
                    let name = if k == 0 {
                        format!(".{n}.wav")
                    } else if patch.own_samples(k) {
                        format!(".{n}.r{k}.wav")
                    } else {
                        continue;
                    };
                    let mut got = t.time(|| ea_codec::decode_bank(&data, &r.stream));
                    let codec = ea_codec::codec(&r.stream.tags, false).ok();
                    let mt = codec == Some(ea_codec::Codec::MicroTalk);
                    let channels = r.stream.channels() as usize;
                    // vgmstream gives a stereo MicroTalk sound's first channel
                    // on both sides (its second channel's data, at 0x89, is
                    // never read); ours decodes both: the first is compared,
                    // laid on both sides as vgmstream has it.
                    if mt
                        && let Ok(g) = &mut got
                        && g.channels == 2
                    {
                        for f in g.samples.chunks_exact_mut(2) {
                            f[1] = f[0];
                        }
                        t.stereo_mt += 1;
                    }
                    let looping = r.stream.looping();
                    let played = looping.map(|(_, end)| end as usize * channels);
                    // Known: a loop starting in the first frame, whose intro
                    // (the samples before the loop) vgmstream decodes
                    // otherwise; and stereo MicroTalk, which vgmstream doesn't
                    // decode as such (above), past its loop's restart.
                    let start = looping.map_or(0, |(s, _)| s as usize);
                    let known = |_first: usize, last: usize| mt && ((start <= 432 && last < start * channels) || channels == 2);
                    t.check_known(&format!("{} slot {slot} region {k} {codec:?} loop {looping:?}", f.display()), got, &suffixed(f, &name), played, known);
                }
            }
        }
        ok &= t.report("banks");
    }

    if on("speech") {
        let mut t = Tally::default();
        for f in files.iter().filter(|f| ext(f) == "dat").take(limit) {
            let data = std::fs::read(f).unwrap();
            if !data.starts_with(b"SCHl") {
                continue;
            }
            for (i, r) in ea_audio::split_streams(&data).unwrap().into_iter().enumerate() {
                let got = t.time(|| ea_codec::decode_schl(&data[r]));
                t.check(&format!("{} line {i}", f.display()), got, &suffixed(f, &format!(".{i:03}.asf.wav")));
            }
        }
        ok &= t.report("speech");
    }

    if on("music") {
        let mut t = Tally::default();
        for f in files.iter().filter(|f| ext(f) == "mpf").take(limit) {
            let data = std::fs::read(f).unwrap();
            let Ok(map) = path_map::parse(&data) else { continue };
            let dir = f.parent().unwrap();
            let stem = f.file_stem().unwrap().to_string_lossy().into_owned();
            let pairs: BTreeMap<String, String> = std::fs::read_to_string(dir.join(".txtm"))
                .unwrap_or_default()
                .lines()
                .filter_map(|l| l.split_once(':').map(|(a, b)| (a.trim().to_ascii_lowercase(), b.trim().to_string())))
                .collect();
            let mus = pairs.get(&f.file_name().unwrap().to_string_lossy().to_ascii_lowercase()).cloned().unwrap_or(format!("{stem}.mus"));
            let Ok(mut file) = std::fs::File::open(dir.join(&mus)) else { continue };
            let Some(track) = map.tracks.first() else { continue };
            if !f.to_string_lossy().contains(&std::env::var("EA_CODEC_FILE").unwrap_or_default()) {
                continue;
            }
            for i in track.clone() {
                let at = u64::from(map.samples[i].offset) * 128;
                let got = ea_audio::read_stream(&mut file, at).and_then(|s| t.time(|| ea_codec::decode_schl(&s)));
                t.check(&format!("{} entry {i}", f.display()), got, &suffixed(f, &format!(".{}.wav", i + 1)));
            }
        }
        ok &= t.report("music");
    }

    if on("movie") {
        let mut t = Tally::default();
        for f in files.iter().filter(|f| ext(f) == "mpc").take(limit) {
            let audio = movie::audio_stream(&std::fs::read(f).unwrap()).unwrap();
            if audio.is_empty() {
                continue;
            }
            let got = t.time(|| ea_codec::decode_schl(&audio));
            t.check(&f.display().to_string(), got, &suffixed(f, ".wav"));
        }
        ok &= t.report("movies");
    }
    assert!(ok, "decoders differ from vgmstream's WAVs");
}

