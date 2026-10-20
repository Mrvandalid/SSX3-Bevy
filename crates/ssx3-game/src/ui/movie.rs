//! The movie player (`MoviePlayer`, 0x44 bytes, `0x252D90`;
//! `docs/code/loading.md`, *Movies*): a `.MPC` file's MPEG-2 video decoded
//! as it plays (the pure-Rust `na_mpeg2_decoder` in place of EA's RCMP
//! codec) onto a full-screen picture, its audio track decoded from the
//! movie's `SC*` chunks (`ssx3_formats::ea_codec`).
//!
//! The pacing is the game's AV stream's: a 40 ms lead (`av_stream_start`),
//! a frame due when the frames taken + 1 reach (clock + lead) / 1000 × the
//! video's rate (`av_stream_frame_due`, `0x3AE2D0`), one frame shown a tick
//! (`movie_player_tick`, `0x253410`), the next decoded up to the frame due,
//! those passed dropped (`rcmp_decode_to`, `0x3B0BA0`), and the clock (`av_stream_clock_ms`,
//! `0x3AE4F0`) pulled toward the audio's played position. The movie ends
//! when no frame is left. The audio's channels go onto the two speakers as
//! the game's stream player places them ([`stream_gains`]), and the picture
//! fills the frame, the 640 × 480 space (`movie_player_begin`, `0x253090`, and its texture's draw, `0x2543A8`: the screen's width and height over the frame's, whatever the mode), shown as the display shows the frame (`crate::render::screen`). Where it
//! differs (the decoder): `docs/deviations.md`, *Movies*.
//!
//! Who plays which movie: the front end's boot movies and the title's
//! attract loop (`crate::ui::frontend`, [`Boot`]) and the reward galleries'
//! videos (`fe_gallery_view` → `cFEStateVideoPlayer`).

use std::collections::VecDeque;
use std::io::BufReader;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};

use bevy::prelude::*;
use na_mpeg2_decoder::{Decoder, Frame};
use ssx3_formats::movie::{Chunks, Kind, sequence_header};

/// The AV stream's lead (`movie_player_begin`'s `av_stream_start(…, 40)`).
const LEAD_MS: i64 = 40;
/// Past this the smoothed drift (eight times the audio's lead over the
/// clock) moves the clock's start (`av_stream_clock_ms`: 0x108).
const DRIFT_MS: i64 = 0x108;

pub struct MoviePlugin;

impl Plugin for MoviePlugin {
    fn build(&self, app: &mut App) {
        app.add_systems(PostUpdate, crate::nis::movie_drawn);
    }
}

/// Where a `GSTR` stream's channels sit (the sound library's start,
/// `0x3B4CA8`, into `0x50A5C8`; `snd_gstr_header_parse`, `0x3BB8F0`, gives
/// channel i of n the row for n's entry i): azimuths, 0x4000 a quarter turn
/// right, with the library's two speakers (a two-channel stream's pair is
/// 0xC000 and 0x4000; with more speakers 0xE000 and 0x2000).
const STREAM_AZIMUTHS: [&[u16]; 6] = [
    &[0],
    &[0xC000, 0x4000],
    &[0xD555, 0x2AAA, 0x8000],
    &[0xE000, 0x2000, 0xA000, 0x6000],
    &[0xE000, 0, 0x2000, 0xA000, 0x6000],
    &[0xE000, 0, 0x2000, 0xA000, 0x6000, 0],
];

/// The trims for a stream of several channels on two speakers
/// (`snd_channel_trims_init`, `0x3C6FD0`, copies them from `0x44DDC8` to
/// `0x50A520`; `snd_voice_channel_gains`, `0x3C3430`, picks row 3 for five
/// or six channels, row 5 for four, else row 0): each channel's azimuth
/// offset and its level (out of 0x7FFF).
const TRIMS_FLAT: [(u16, i16); 6] = [(0, 0x7FFF); 6];
const TRIMS_SIX: [(u16, i16); 6] = [(0xE000, 0x7FFF), (0, 0x7FFF), (0x2000, 0x7FFF), (0x2000, 0x7FFF), (0xE000, 0x7FFF), (0, 0)];
const TRIMS_FOUR: [(u16, i16); 6] = [(0xE000, 0x7FFF), (0x2000, 0x7FFF), (0x2000, 0x7FFF), (0xE000, 0x7FFF), (0, 0), (0, 0)];

/// Each channel's gain on the left and right speaker for a movie's stream
/// of `n` channels (`snd_voice_channel_gains`, `0x3C3430`, with the
/// library's two speakers and no LFE): one channel takes the voice's
/// azimuth (0); several each their azimuth plus the trim's offset, the
/// speakers' gains there (`Speakers::stereo`, `0x3BC010`) × the trim's
/// level / 32767. Six channels so fold to left = 0 + 3 + 0.71 × 1, right =
/// 2 + 4 + 0.71 × 1, the sixth silent. Then × the stream voice's factor
/// (`0x3BA300`: its volume, level and envelope all 127, × the driver's
/// master / 127; the master is category 0's 10/11 × 127, 115, from the
/// sound object's set-up).
fn stream_gains(n: usize) -> Vec<[f32; 2]> {
    let speakers = ssx3_audio::snd::Speakers::stereo();
    let factor = f32::from(ssx3_audio::mix::Mix::default().master()) / 127.0;
    let Some(azimuths) = STREAM_AZIMUTHS.get(n.wrapping_sub(1)) else { return Vec::new() };
    let trims = match n {
        1 => return vec![[speakers.gain(1, 0) * factor, speakers.gain(0, 0) * factor]],
        5 | 6 => &TRIMS_SIX,
        4 => &TRIMS_FOUR,
        _ => &TRIMS_FLAT,
    };
    azimuths
        .iter()
        .zip(trims)
        .map(|(&az, &(offset, level))| {
            let az = az.wrapping_add(offset);
            let level = f32::from(level) / 32767.0;
            [speakers.gain(1, az) * level * factor, speakers.gain(0, az) * level * factor]
        })
        .collect()
}

/// A movie's audio: its channels folded onto the two speakers (at the
/// 16-bit scale, not yet held to it: the EE mix holds its sum once), its
/// rate, how far the mix has taken it (frames) and a stop.
pub struct MovieAudio {
    samples: Vec<f32>,
    rate: u32,
    taken: AtomicUsize,
    stop: AtomicBool,
}

impl MovieAudio {
    /// A 16-bit PCM WAV, as [`MovieAudio::from_samples`] (the tests' only:
    /// the game decodes the movies' audio itself).
    #[cfg(test)]
    fn from_wav(bytes: &[u8]) -> Option<MovieAudio> {
        if bytes.get(..4)? != b"RIFF" || bytes.get(8..12)? != b"WAVE" {
            return None;
        }
        let (mut channels, mut rate, mut data) = (0usize, 0u32, None);
        let mut pos = 12;
        while pos + 8 <= bytes.len() {
            let len = u32::from_le_bytes(bytes[pos + 4..pos + 8].try_into().ok()?) as usize;
            let body = &bytes[pos + 8..(pos + 8 + len).min(bytes.len())];
            match &bytes[pos..pos + 4] {
                b"fmt " if body.len() >= 16 => {
                    channels = usize::from(u16::from_le_bytes([body[2], body[3]]));
                    rate = u32::from_le_bytes(body[4..8].try_into().ok()?);
                }
                b"data" => data = Some(body),
                _ => {}
            }
            pos += 8 + len + (len & 1);
        }
        let data: Vec<i16> = data?.chunks_exact(2).map(|s| i16::from_le_bytes([s[0], s[1]])).collect();
        MovieAudio::from_samples(channels, rate, &data)
    }

    /// The movie's own audio (its `SC*` chunks, `ssx3_formats::movie`),
    /// decoded (`ssx3_formats::ea_codec`).
    fn decode(path: &Path) -> Option<MovieAudio> {
        let mut file = ssx3_formats::data::open(path).ok()?;
        let stream = ssx3_formats::movie::read_audio_stream(&mut file).ok()?;
        if stream.is_empty() {
            return None;
        }
        match ssx3_formats::ea_codec::decode_schl(&stream) {
            Ok(s) => MovieAudio::from_samples(s.channels, s.rate, &s.samples),
            Err(e) => {
                warn!("movie {}: {e}", path.display());
                None
            }
        }
    }

    /// Interleaved samples, the channels mixed onto the two speakers as the
    /// game's stream player places them ([`stream_gains`]): each channel one
    /// of the EE's software voices, stepped alike, so their sum at the gains
    /// is taken once here.
    fn from_samples(channels: usize, rate: u32, data: &[i16]) -> Option<MovieAudio> {
        let gains = stream_gains(channels);
        if gains.is_empty() || rate == 0 {
            return None;
        }
        let frames = data.len() / channels;
        let at = |f: usize, c: usize| f32::from(data[f * channels + c]);
        let mut samples = Vec::with_capacity(frames * 2);
        for f in 0..frames {
            let (mut l, mut r) = (0.0, 0.0);
            for (c, g) in gains.iter().enumerate() {
                let v = at(f, c);
                l += v * g[0];
                r += v * g[1];
            }
            samples.push(l);
            samples.push(r);
        }
        Some(MovieAudio { samples, rate, taken: AtomicUsize::new(0), stop: AtomicBool::new(false) })
    }

    /// The played position in milliseconds (what the output has taken).
    fn played_ms(&self) -> i64 {
        (self.taken.load(Ordering::Relaxed) as u64 * 1000 / u64::from(self.rate)) as i64
    }
}

/// The movie's audio as the EE mix takes it (`av_audio_create`'s stream
/// voice, `0x3AE890`): its channels' voices stepped through by their
/// resampler at the mix's 36 kHz (`eemix_resample`: the rate × 4096 /
/// 36,000, interpolating), from the pass after its start.
struct MovieStream {
    audio: Arc<MovieAudio>,
    pos: f64,
}

impl crate::audio::library::EeStream for MovieStream {
    fn mix(&mut self, out: &mut [[f32; 2]; crate::audio::library::BLOCK]) {
        let a = &*self.audio;
        if a.stop.load(Ordering::Relaxed) {
            return;
        }
        let frames = a.samples.len() / 2;
        let at = |i: usize, c: usize| if i < frames { a.samples[i * 2 + c] / 32768.0 } else { 0.0 };
        for o in out.iter_mut() {
            let i = self.pos as usize;
            if i >= frames {
                break;
            }
            o[0] += ssx3_audio::eemix::lerp(at(i, 0), at(i + 1, 0), self.pos);
            o[1] += ssx3_audio::eemix::lerp(at(i, 1), at(i + 1, 1), self.pos);
            self.pos += ssx3_audio::eemix::step_frames(a.rate, ssx3_audio::eemix::PITCH);
        }
        a.taken.store((self.pos as usize).min(frames), Ordering::Relaxed);
    }
    /// `hi-fi-audio`: the same voices at the output's rate, through `k`.
    fn mix_fine(&mut self, out: &mut [[f32; 2]; crate::audio::library::PASS], k: &ssx3_mods::hi_fi_audio::Kernel) {
        let a = &*self.audio;
        if a.stop.load(Ordering::Relaxed) {
            return;
        }
        let frames = a.samples.len() / 2;
        let at = |j: isize| usize::try_from(j).ok().filter(|&j| j < frames).map_or([0.0; 2], |j| [a.samples[j * 2] / 32768.0, a.samples[j * 2 + 1] / 32768.0]);
        let step = ssx3_audio::eemix::step_frames(a.rate, ssx3_audio::eemix::PITCH) * crate::audio::library::FINE_STEP;
        for o in out.iter_mut() {
            if self.pos as usize >= frames {
                break;
            }
            let [l, r] = k.sample(self.pos, step, at);
            o[0] += l;
            o[1] += r;
            self.pos += step;
        }
        a.taken.store((self.pos as usize).min(frames), Ordering::Relaxed);
    }
}

/// The render layer the video texture draws at (`movie_params_default`'s
/// 0x1F).
const MOVIE_LAYER: f32 = 31.0;

/// The marker on the movie's picture.
#[derive(Component)]
struct MovieSprite;

/// A movie playing.
pub struct Movie {
    chunks: Chunks<BufReader<ssx3_formats::data::DataReader>>,
    decoder: Decoder,
    /// Frames decoded and not yet shown, in display order.
    ready: VecDeque<Arc<Frame>>,
    eof: bool,
    /// The frame taken and waiting to be shown (`+0x0C`), none at the end.
    next: Option<Arc<Frame>>,
    /// The pictures the codec has decoded (its `+0x24`), the count the due
    /// test reads (the AV stream's `+0x44`: 0 from `av_stream_init`, the
    /// codec's count copied only by `av_stream_next_frame`, so the first
    /// picture, which `av_stream_start` decodes, isn't counted until then)
    /// and the video's rate.
    taken: u32,
    count: u32,
    rate: f32,
    /// A frame uploaded waits for the draw (the player's `+0x40`, cleared
    /// by `movie_player_draw` `0x253368`): no other is taken until then.
    held: bool,
    /// The clock's start (`+0x4C`), the audio's last position (`+0x50`) and
    /// the smoothed drift (`+0x58`), in milliseconds.
    start_ms: i64,
    last_audio: i64,
    drift: i64,
    audio: Option<Arc<MovieAudio>>,
    /// Its stream in the EE mix, and the library that mixes it.
    stream: Option<(crate::audio::library::Stream, crate::audio::library::Library)>,
    image: Handle<Image>,
    rgba: Vec<u8>,
    sprite: Entity,
    /// No frame left: the player's end status (`*player`).
    ended: bool,
}

impl Movie {
    /// `movie_player_open` (`0x252E70`) and `movie_player_begin`
    /// (`0x253090`): the file opened, the first frame taken, the audio
    /// started (`audible`: not for a screenshot), the picture made full
    /// screen (the screen's size over the frame's: the whole of
    /// the 640 × 480 space, `crate::render::screen`). `now_ms` starts the clock.
    pub fn open(path: &Path, now_ms: i64, audible: bool, commands: &mut Commands, images: &mut Assets<Image>, library: &crate::audio::library::Library) -> Option<Movie> {
        let file = match ssx3_formats::data::open(path) {
            Ok(f) => f,
            Err(e) => {
                warn!("movie {}: {e}", path.display());
                return None;
            }
        };
        let mut m = Movie {
            chunks: Chunks::new(BufReader::with_capacity(1 << 19, file)),
            decoder: Decoder::new(),
            ready: VecDeque::new(),
            eof: false,
            next: None,
            taken: 0,
            count: 0,
            rate: 25.0,
            held: false,
            start_ms: now_ms,
            last_audio: 0,
            drift: 0,
            audio: None,
            stream: None,
            image: Handle::default(),
            rgba: Vec::new(),
            sprite: Entity::PLACEHOLDER,
            ended: false,
        };
        m.next = m.take_frame();
        let Some(first) = m.next.clone() else {
            warn!("movie {}: no frame", path.display());
            return None;
        };
        m.rgba = vec![0; first.width * first.height * 4];
        let (image, _) = crate::ui::canvas::image(images, first.width as u32, first.height as u32, m.rgba.clone());
        m.image = image.clone();
        m.sprite = commands.spawn((Sprite { image, custom_size: Some(Vec2::new(640.0, 480.0)), ..default() }, Transform::from_xyz(0.0, 0.0, 50.0), MovieSprite)).id();
        if audible && let Some(audio) = MovieAudio::decode(path) {
            let audio = Arc::new(audio);
            let stream: crate::audio::library::Stream = Arc::new(Mutex::new(MovieStream { audio: audio.clone(), pos: 0.0 }));
            library.set_stream(crate::audio::library::StreamKind::Movie, Some(stream.clone()));
            m.stream = Some((stream, library.clone()));
            m.audio = Some(audio);
        }
        info!("movie {} ({} fps{})", path.display(), m.rate, if m.audio.is_some() { ", with audio" } else { "" });
        Some(m)
    }

    /// The next frame in display order, decoding chunks as needed.
    fn take_frame(&mut self) -> Option<Arc<Frame>> {
        while self.ready.is_empty() && !self.eof {
            match self.chunks.next_chunk() {
                Ok(Some(c)) if c.kind() == Kind::Video => {
                    if let Some((_, _, rate)) = sequence_header(&c.body) {
                        self.rate = rate;
                    }
                    match self.decoder.decode_shared(&c.body, None) {
                        Ok(f) => self.ready.extend(f),
                        Err(e) => warn!("movie: {e:?}"),
                    }
                }
                Ok(Some(_)) => {}
                Ok(None) | Err(_) => {
                    self.eof = true;
                    self.ready.extend(self.decoder.flush_shared().unwrap_or_default());
                }
            }
        }
        let f = self.ready.pop_front();
        if f.is_some() {
            self.taken += 1;
        }
        f
    }

    /// `av_stream_clock_ms`: the milliseconds since the start; with audio,
    /// each time its played position moves on, the drift d = d − d/8 + (the
    /// audio's position − the clock), and past 264 the start moves by d/8
    /// and d starts again from 0 (the driver's latency, `0x3B5AB0`, taken
    /// as none).
    fn clock_ms(&mut self, now_ms: i64) -> i64 {
        let mut clock = now_ms - self.start_ms;
        if let Some(a) = &self.audio {
            let played = a.played_ms();
            if self.last_audio < played {
                self.last_audio = played;
                let d = self.drift - self.drift / 8 + (played - clock);
                self.drift = d;
                if d.abs() > DRIFT_MS {
                    self.drift = 0;
                    self.start_ms -= d / 8;
                    clock = now_ms - self.start_ms;
                }
            }
        }
        clock
    }

    /// `movie_player_tick` (`0x253410`): unless a frame waits for the draw,
    /// when one is due (`av_stream_frame_due` `0x3AE2D0`: the stream's
    /// count + 1 at most the position) the one taken is uploaded, waits for
    /// the draw, and the next is taken; with none left the movie has ended.
    /// False once it has.
    pub fn tick(&mut self, now_ms: i64, images: &mut Assets<Image>) -> bool {
        if self.ended {
            return false;
        }
        if self.held {
            return true;
        }
        let clock = self.clock_ms(now_ms);
        let due = (clock + LEAD_MS) as f32 * 0.001 * self.rate;
        if self.count as f32 + 1.0 <= due {
            self.held = true;
            if let Some(f) = self.next.take() {
                // RGB32 from the IPU's colour conversion (the decoder asks
                // Sony's library for RGB32 pictures, `rcmp_get_picture` →
                // `mpeg_get_picture_rgb32`): BT.601 from limited range, the
                // chroma as it lies over each 2 × 2 (the hardware's integer
                // rounding not checked).
                na_mpeg2_decoder::frame_to_rgba_bt601_limited(&f, &mut self.rgba);
                if let Some(mut img) = images.get_mut(&self.image) {
                    img.data = Some(self.rgba.clone());
                }
            }
            // `av_stream_next_frame` asks the codec for the frame due, as an
            // unsigned number (`rcmp_decode_to`, `0x3B0BA0`): it decodes one
            // picture and, while its count is below that, releases it and
            // decodes the next, so a late movie drops the frames it has
            // passed (`docs/code/media-libs-2.md`, *Movies*).
            let wanted = due as u32;
            self.next = self.take_frame();
            while self.next.is_some() && self.taken < wanted {
                self.next = self.take_frame();
            }
            self.count = self.taken;
        }
        if self.next.is_none() {
            self.ended = true;
        }
        !self.ended
    }

    /// `movie_player_draw` (`0x253368`): the frame uploaded shown, which
    /// lets the tick take the next (`+0x40` cleared). Once a drawn frame.
    pub fn drawn(&mut self) {
        self.held = false;
    }

    /// The picture in the UI's draw order, `before` items drawn under it
    /// (`ui::Output::movie`): the video texture draws at render layer 31
    /// (`vidtex_draw` `0x2543A8` sets the state's layer from the texture's
    /// `+0x3C`, `vidtex_init`'s last argument: the player's parameters'
    /// `+0x1C`, which `movie_params_default` `0x252D58` makes 0x1F and the
    /// front end's player, `fe_movie_new`, keeps), so the canvas's layer-31
    /// items drawn after it (`crate::ui::canvas`: z = layer + order × 1e-5) go
    /// over it and every other under it.
    pub fn order(&self, commands: &mut Commands, before: usize) {
        commands.entity(self.sprite).insert(Transform::from_xyz(0.0, 0.0, MOVIE_LAYER + (before as f32 - 0.5) * 1e-5));
    }

    /// The player stopped and destroyed (`0x252DE0(…, 3)`): the audio cut,
    /// the picture taken down.
    pub fn stop(self, commands: &mut Commands) {
        if let Some(a) = &self.audio {
            a.stop.store(true, Ordering::Relaxed);
        }
        if let Some((stream, library)) = &self.stream
            && library.has_stream(crate::audio::library::StreamKind::Movie, stream)
        {
            library.set_stream(crate::audio::library::StreamKind::Movie, None);
        }
        commands.entity(self.sprite).despawn();
    }
}

/// The front end's movies (`femodule_tick`, `0x1A27D8`): the mask of those
/// pending (gp−0x1724: 7 in the image, so the boot's three once), the
/// one playing and whether it may be skipped (`+0xB5AD4`, `+0xB5AD8`), and
/// the frame skipped after one (`+0xB5ADC`, which the draw clears).
pub struct Boot {
    pub pending: u32,
    pub playing: Option<Movie>,
    pub skippable: bool,
    pub after: bool,
    /// The intro's DJ version is still owed (the sound object's `+0x6C88`,
    /// 1 from its creation, `0x284990`; read and cleared by `0x289B08`).
    dj_owed: bool,
    /// The `skip-movies` mod's seam: every movie may be skipped (false, the
    /// game's, unless the mod is on).
    pub skip_any: bool,
    /// The options word's language is 0 (bits 22–24 of `0x535010`), as the
    /// intro's choice reads it when it starts.
    pub english: bool,
}

impl Default for Boot {
    fn default() -> Self {
        let on = std::env::var("SSX3_MOVIES").ok().is_none_or(|v| v != "0");
        Boot { pending: if on { 7 } else { 0 }, playing: None, skippable: false, after: false, dj_owed: true, skip_any: false, english: true }
    }
}

/// What the front end's tick does this tick about its movies.
#[derive(Debug, PartialEq, Eq)]
pub enum BootTick {
    /// No movie: the front end ticks as usual.
    Run,
    /// A movie plays (or one just ended): the rest of the tick is skipped.
    Hold,
}

impl Boot {
    /// The movie for the lowest pending bit: 1 the EA logo, 2 THX, 4 the
    /// intro, `intro_dj.mpc` when the language is English (bits 22–24 of
    /// `0x535010` 0, [`Boot::english`]) and the DJ's intro is owed (asked
    /// only then, so it stays owed past an intro in another language), else
    /// `intro.mpc`; only the intro may be skipped. The bit is cleared.
    fn choose(&mut self) -> Option<(&'static str, bool)> {
        let bit = self.pending & self.pending.wrapping_neg();
        self.pending &= !bit;
        match bit {
            1 => Some(("eabig.mpc", false)),
            2 => Some(("thx.mpc", false)),
            4 => Some((if self.english && std::mem::take(&mut self.dj_owed) { "intro_dj.mpc" } else { "intro.mpc" }, true)),
            _ => None,
        }
    }

    /// `femodule_tick`'s movie half, after the mode base's tick: with none
    /// playing and one pending, it starts (the music paused,
    /// `race_music::FeMusic`); one playing steps, and is stopped at its end or, when
    /// skippable, by `UIStart` or `UINext` on either pad (`skip`); then the
    /// next tick is skipped (`+0xB5ADC`) and, with none pending, the music
    /// resumes.
    #[allow(clippy::too_many_arguments)]
    pub fn tick(&mut self, movies: &Path, now_ms: i64, audible: bool, skip: bool, commands: &mut Commands, images: &mut Assets<Image>, library: &crate::audio::library::Library) -> BootTick {
        if self.playing.is_none() && self.pending != 0 {
            let Some((file, skippable)) = self.choose() else { return BootTick::Run };
            self.skippable = skippable;
            self.playing = Movie::open(&find(movies, file), now_ms, audible, commands, images, library);
            if self.playing.is_none() {
                return BootTick::Hold;
            }
        }
        let Some(m) = self.playing.as_mut() else { return BootTick::Run };
        if m.tick(now_ms, images) && !((self.skippable || self.skip_any) && skip) {
            return BootTick::Hold;
        }
        if let Some(m) = self.playing.take() {
            m.stop(commands);
        }
        self.after = true;
        self.skippable = false;
        BootTick::Hold
    }

    /// `femodule_may_leave`: any movie stopped, the pending ones cleared.
    pub fn leave(&mut self, commands: &mut Commands) {
        if let Some(m) = self.playing.take() {
            m.stop(commands);
        }
        self.pending = 0;
    }

    /// The front end's draw shows only the movie (or black while one is
    /// pending).
    pub fn covers(&self) -> bool {
        self.playing.is_some() || self.pending != 0
    }
}

/// The disc's file `name` in `dir`, whatever its case (the dump keeps the
/// disc's upper case).
pub fn find(dir: &Path, name: &str) -> PathBuf {
    ssx3_formats::data::read_dir(dir)
        .ok()
        .and_then(|list| list.flatten().map(|e| e.path()).find(|p| p.file_name().is_some_and(|f| f.to_string_lossy().eq_ignore_ascii_case(name))))
        .unwrap_or_else(|| dir.join(name))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn boot_order() {
        let mut b = Boot { pending: 7, ..Boot::default() };
        assert_eq!(b.choose(), Some(("eabig.mpc", false)));
        assert_eq!(b.choose(), Some(("thx.mpc", false)));
        assert_eq!(b.choose(), Some(("intro_dj.mpc", true)));
        assert_eq!(b.pending, 0);
        b.pending |= 4;
        assert_eq!(b.choose(), Some(("intro.mpc", true)));
        // In French the DJ's intro stays owed for an English intro later.
        let mut b = Boot { pending: 4, english: false, ..Boot::default() };
        assert_eq!(b.choose(), Some(("intro.mpc", true)));
        b.english = true;
        b.pending = 4;
        assert_eq!(b.choose(), Some(("intro_dj.mpc", true)));
    }

    #[test]
    fn stream_gains_are_the_libraries() {
        let f = 115.0 / 127.0;
        let front = 181.0 / 255.0 * f;
        let close = |a: f32, b: f32| (a - b).abs() < 1e-6;
        let g = stream_gains(2);
        assert!(close(g[0][0], f) && close(g[0][1], 0.0) && close(g[1][0], 0.0) && close(g[1][1], f));
        let g = stream_gains(6);
        let want = [[f, 0.0], [front, front], [0.0, f], [f, 0.0], [0.0, f], [0.0, 0.0]];
        for (a, b) in g.iter().zip(want) {
            assert!(close(a[0], b[0]) && close(a[1], b[1]), "{a:?} {b:?}");
        }
    }

    #[test]
    fn six_channels_fold_to_two() {
        let mut wav = Vec::new();
        let frame: [i16; 6] = [1000, 2000, -1000, 400, -400, 9999];
        let data: Vec<u8> = frame.iter().flat_map(|s| s.to_le_bytes()).collect();
        wav.extend_from_slice(b"RIFF\0\0\0\0WAVEfmt ");
        wav.extend_from_slice(&16u32.to_le_bytes());
        wav.extend_from_slice(&[1, 0, 6, 0]);
        wav.extend_from_slice(&44000u32.to_le_bytes());
        wav.extend_from_slice(&[0; 8]);
        wav.extend_from_slice(b"data");
        wav.extend_from_slice(&(data.len() as u32).to_le_bytes());
        wav.extend_from_slice(&data);
        let a = MovieAudio::from_wav(&wav).unwrap();
        assert_eq!(a.rate, 44000);
        let (f, front) = (115.0 / 127.0, 181.0 / 255.0 * 115.0 / 127.0);
        let want = [1000.0 * f + 2000.0 * front + 400.0 * f, 2000.0 * front - 1000.0 * f - 400.0 * f];
        assert!(a.samples.iter().zip(want).all(|(a, b)| (a - b).abs() < 1e-3), "{:?} {want:?}", a.samples);
    }
}
