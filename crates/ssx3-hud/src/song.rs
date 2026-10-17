//! The HUD's song box (`hud+0x190`–`+0x3B4`, `docs/code/ui.md`, *The song
//! box*): "EA RADIO BIG", the song's title, artist and album on the radio's
//! box, lower left, for 8 s after a song starts. Its message (5, from
//! `music_play_named`), its update (in `hud_update`, `0x1EABD8`–`0x1EB1A8`)
//! and its lines; the draw is `hud_draw_song_box` (`0x2204E8`, in
//! [`crate::draw`]).

use crate::font::Metrics;

/// The box's first line (`gp−0xE74`, `0x46E728`).
pub const RADIO: &[u8] = b"EA RADIO BIG";
/// Its layout record (`0x476D60`, layout + 0x870): (20, 460), scale 0.8,
/// left and bottom, layer 19.
pub const RECORD: usize = 60;
/// `fefont`'s scale is the record's × this (`0x49D308`, and in the draw
/// `0x49D764`, the same value).
pub const FE_SCALE: f32 = 0.75001717;
/// The first line's height (`0x49D30C`), what the title's last line adds
/// (`0x49D310`), and what the box adds to the lines' heights (`0x49D314`)
/// and to the widest (40).
const RADIO_HEIGHT: f32 = 20.99884;
const TITLE_GAP: f32 = 2.999871;
const BOX_MARGIN: [f32; 2] = [40.0, 28.004713];
/// The title wraps to this width (px) in lines of up to 0x60 bytes.
const WRAP: f32 = 300.0;
const LINE_MAX: usize = 0x60;
/// The clock (`0x49D318`, a tick) and its marks (`0x49D31C`…): the box
/// eases in to 0.4 s, the text fades in to 0.8 s, both hold to 7.2 s, the
/// text fades out to 7.6 s, the box eases out to 8 s.
const STEP: f32 = 0.016666668;
const MARKS: [f32; 5] = [0.4, 0.8, 7.2, 7.6, 8.0];
const RATE: f32 = 2.5;
/// The hash kept when no song shows.
const NO_SONG: u32 = 0xF000_0000;

/// A song's strings (`music_song_title`, `_artist`, `_album`, `0x2B3E18`…:
/// `MUSIC.INF`'s TITLE, ARTIST and ALBUM).
#[derive(Debug, Clone, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Song {
    pub title: String,
    pub artist: String,
    pub album: String,
}

/// A line of the box (0x68 bytes at `+0x19C`): its text, width, height.
#[derive(Debug, Clone, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Line {
    pub text: Vec<u8>,
    pub width: f32,
    pub height: f32,
}

/// The song box's state.
#[derive(Debug, Clone, serde::Serialize, serde::Deserialize)]
pub struct SongBox {
    /// `+0x190`: its clock (−1 when a song has just started: the next
    /// update lays it out).
    pub time: f32,
    /// `+0x194`, `+0x198`: how far the box is in (it slides) and the text's
    /// alpha.
    pub box_in: f32,
    pub text_alpha: f32,
    /// `+0x19C`, count `+0x3A4`: the lines; `+0x3A8` the title's last.
    pub lines: Vec<Line>,
    pub title_last: usize,
    /// `+0x3AC`, `+0x3B0`: the box's width and height.
    pub size: [f32; 2],
    /// `+0x3B4`: the title's hash.
    pub hash: u32,
    /// The song the message named, which the layout reads (the game reads
    /// the current song's strings there; the port keeps them from the
    /// message, the same song unless another starts within the tick).
    pub song: Song,
}

impl Default for SongBox {
    fn default() -> Self {
        // `hud_setup` (`0x1E9C60`…): the clock −1, the rest 0.
        SongBox { time: -1.0, box_in: 0.0, text_alpha: 0.0, lines: Vec::new(), title_last: 0, size: [0.0, 0.0], hash: 0, song: Song::default() }
    }
}

impl SongBox {
    /// Message 5 (`hud_message`, `0x1EC328`): the flag cleared, then set
    /// again when the current song has a title; a title already showing
    /// (the flag and its hash) goes on, any other starts the box anew.
    /// Returns the flag.
    pub fn started(&mut self, song: Song) -> bool {
        let (flag, hash) = if song.title.is_empty() { (false, NO_SONG) } else { (true, ssx3_formats::lui::name_hash(&song.title)) };
        if flag && hash == self.hash {
            return true;
        }
        self.hash = hash;
        self.time = -1.0;
        self.box_in = 0.0;
        self.text_alpha = 0.0;
        self.lines.clear();
        self.title_last = 0;
        self.song = song;
        flag
    }

    /// `hud_update`'s part, with the flag set and the game not paused:
    /// laid out at once after the message, then 8 s of easing. Returns
    /// false when the box is done (the flag then cleared).
    pub fn update(&mut self, scale: [f32; 2], fefont: &Metrics, hudfont: &Metrics) -> bool {
        if self.time < 0.0 {
            self.lay_out(scale, fefont, hudfont);
            return true;
        }
        self.ease()
    }

    /// The easing, a tick of the clock.
    fn ease(&mut self) -> bool {
        let t = self.time + STEP;
        self.time = t;
        if t < MARKS[0] {
            self.text_alpha = 0.0;
            self.box_in = t * RATE;
        } else if t < MARKS[1] {
            self.box_in = 1.0;
            self.text_alpha = (t - MARKS[0]) * RATE;
        } else if t < MARKS[2] {
            self.text_alpha = 1.0;
            self.box_in = 1.0;
        } else if t < MARKS[3] {
            self.box_in = 1.0;
            self.text_alpha = 1.0 - (t - MARKS[2]) * RATE;
        } else if t < MARKS[4] {
            self.text_alpha = 0.0;
            self.box_in = 1.0 - (t - MARKS[3]) * RATE;
        } else {
            self.hash = NO_SONG;
            self.time = -1.0;
            self.text_alpha = 0.0;
            self.box_in = 0.0;
            self.lines.clear();
            self.title_last = 0;
            return false;
        }
        true
    }

    /// The layout (`0x1EAC10`–`0x1EB06C`), the record's scale given: the
    /// clock 0; `hudfont` at the record's scale and `fefont` at it ×
    /// [`FE_SCALE`], no shadow; "EA RADIO BIG" in `hudfont`, 20.99884 high;
    /// the title in `fefont` wrapped to 300 px (`0x391F80`), a line each at
    /// `fefont`'s line height, the last 2.999871 taller; the artist and the
    /// album a line each. The box: the widest line + 40 by the heights +
    /// 28.004713.
    fn lay_out(&mut self, scale: [f32; 2], fefont: &Metrics, hudfont: &Metrics) {
        self.time = 0.0;
        self.box_in = 0.0;
        self.text_alpha = 0.0;
        self.lines.clear();
        let hud_scale = scale;
        let fe_scale = [scale[0] * FE_SCALE, scale[1] * FE_SCALE];
        // The fonts' base scale (`+0x30`, `+0x34`) is 1.
        let fe_line = fefont.line as f32 * scale[1] * FE_SCALE;
        let none = [0.0, 0.0];
        let mut widest = 0.0f32;
        let mut push = |lines: &mut Vec<Line>, text: Vec<u8>, width: f32, height: f32| {
            widest = widest.max(width);
            lines.push(Line { text, width, height });
        };
        let w = hudfont.measure(RADIO, hud_scale, none, false)[2];
        push(&mut self.lines, RADIO.to_vec(), w, RADIO_HEIGHT);
        let title = self.song.title.as_bytes();
        let mut rest = Some(title);
        while let Some(t) = rest {
            let (line, next) = fefont.wrap(t, fe_scale[0], WRAP, 0.0, LINE_MAX);
            let w = fefont.measure(&line, fe_scale, none, false)[2];
            push(&mut self.lines, line, w, fe_line);
            rest = next;
        }
        self.title_last = self.lines.len() - 1;
        self.lines[self.title_last].height += TITLE_GAP;
        for s in [&self.song.artist, &self.song.album] {
            let text = s.as_bytes().to_vec();
            let w = fefont.measure(&text, fe_scale, none, false)[2];
            push(&mut self.lines, text, w, fe_line);
        }
        let height = self.lines.iter().fold(0.0f32, |h, l| h + l.height);
        self.size = [widest + BOX_MARGIN[0], height + BOX_MARGIN[1]];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn eases_in_holds_and_eases_out_over_eight_seconds() {
        let mut b = SongBox { time: 0.0, lines: vec![Line { text: Vec::new(), width: 0.0, height: 0.0 }], ..Default::default() };
        let mut seen = Vec::new();
        let mut ticks = 0;
        while b.ease() {
            ticks += 1;
            seen.push((b.box_in, b.text_alpha));
        }
        // 8 s at a sixtieth each, and the box gone with its hash.
        assert!((479..=481).contains(&ticks), "{ticks}");
        assert_eq!((b.time, b.hash), (-1.0, NO_SONG));
        assert!(seen[11].0 > 0.45 && seen[11].0 < 0.55 && seen[11].1 == 0.0);
        assert_eq!(seen[100], (1.0, 1.0));
    }

    #[test]
    fn a_title_already_showing_goes_on() {
        let song = Song { title: "Go".into(), artist: "Andy Hunter".into(), album: "Exodus".into() };
        let mut b = SongBox::default();
        assert!(b.started(song.clone()));
        b.time = 3.0;
        assert!(b.started(song.clone()));
        assert_eq!(b.time, 3.0);
        // No title: the flag goes, the box is reset.
        assert!(!b.started(Song::default()));
        assert_eq!(b.time, -1.0);
    }
}
