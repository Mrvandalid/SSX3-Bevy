//! SSX 3's sound logic, no Bevy: the categories and the mix (`mix`), EA's
//! PATH interactive music engine (`path`), and the game's music in a race
//! (`music`), EA's speech library (`sed`) and the game's speech around it
//! (`speech`), and EA's sound library's voices (`snd`). `docs/code/sound.md` and `docs/code/speech.md` are the
//! reading; `ssx3-game` plays it.

pub mod mix;
pub mod music;
pub mod path;
pub mod sed;
pub mod snd;
pub mod speech;
