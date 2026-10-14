//! SSX 3's sound logic, no Bevy: the categories and the mix (`mix`), EA's
//! PATH interactive music engine (`path`), and the game's music in a race
//! (`music`), EA's speech library (`sed`) and the game's speech around it
//! (`speech`), EA's sound library's voices (`snd`) and its MIDI sequencer
//! (`seq`), and the world's sound triggers and the crowd they play through,
//! with its cheers (`wtrig`), the audio frame's pacing (`frame`) and the
//! voice manager's shared timers (`timer`), and the streams' way out
//! through the EE's mixer and the IOP driver (`eemix`).
//! `docs/code/sound.md`,
//! `docs/code/speech.md` and `docs/code/worldpainter.md` are the reading;
//! `ssx3-game` plays it.

pub mod crowd;
pub mod eemix;
pub mod frame;
pub mod mix;
pub mod music;
pub mod path;
pub mod queue;
pub mod sed;
pub mod seq;
pub mod snd;
pub mod speech;
pub mod timer;
pub mod wtrig;
