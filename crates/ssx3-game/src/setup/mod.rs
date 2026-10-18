//! Where the game's data comes from (`docs/install-plan.md`, step 3), and
//! the first-run screen ([`screen`]) when there is none yet.
//!
//! At start-up, in order: the command line's (`--iso`, `--data`, `--world`
//! in a dump); `SSX3_ISO`, unless a dev's `extracted/` is here (the dump
//! holds the converted audio, so it comes first); the settings file's
//! `[game]` (`data`, an install's folder, or `iso`, the image played from);
//! a dev's `extracted/` in the working directory; else the first-run
//! screen, which checks the image the player gives it, installs it (or
//! plays from it), writes `[game]` and starts the game in the same app.

pub mod screen;

use std::path::{Path, PathBuf};

use bevy::prelude::*;
use ssx3_formats::data::{self, GameData};
use ssx3_formats::installer::{self, FolderState};

use crate::settings::GameSettings;

/// What the start-up's choice reads.
#[derive(Clone, Debug, Default)]
pub struct Wanted {
    /// `--iso`.
    pub iso: Option<PathBuf>,
    /// `--data`: an install's folder (or a dump).
    pub data: Option<PathBuf>,
    /// `--world` given in a dump (`…/extracted/DATA/WORLDS/…`): the dump's folder.
    pub dump: Option<PathBuf>,
    /// `SSX3_ISO`.
    pub env_iso: Option<PathBuf>,
    /// The settings file's `[game]`.
    pub game: GameSettings,
    /// The dev's dump beside the working directory (`extracted`).
    pub dev: PathBuf,
}

/// The data chosen.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Pick {
    Iso(PathBuf),
    Dir(PathBuf),
    /// None: the first-run screen, with what was wrong with the settings'
    /// choice (an image moved, an install unfinished) and the install
    /// folder to offer (an unfinished install's, to resume it).
    Screen { error: Option<String>, dir: Option<PathBuf> },
}

/// Where the pick came from: a player's (the command line's `--iso` and
/// `--data`, the settings', the first-run screen's) starts at the front
/// end; a dev's (`extracted/`, `SSX3_ISO`, `--world`) at the viewer, as
/// before, unless `--frontend`.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Origin {
    Flag,
    Dev,
    Settings,
    Screen,
}

impl Origin {
    pub fn player(self) -> bool {
        matches!(self, Origin::Flag | Origin::Settings | Origin::Screen)
    }
}

/// The start-up's choice (the module's order).
pub fn choose(w: &Wanted) -> (Pick, Origin) {
    if let Some(iso) = &w.iso {
        return (Pick::Iso(iso.clone()), Origin::Flag);
    }
    if let Some(dir) = &w.data {
        return (Pick::Dir(dir.clone()), Origin::Flag);
    }
    if let Some(dir) = &w.dump {
        return (Pick::Dir(dir.clone()), Origin::Dev);
    }
    if let Some(iso) = w.env_iso.as_ref().filter(|p| p.is_file())
        && !w.dev.is_dir()
    {
        return (Pick::Iso(iso.clone()), Origin::Dev);
    }
    let (mut error, mut dir) = (None, None);
    if let Some(d) = &w.game.data {
        match installer::folder_state(d) {
            s if s.playable() => return (Pick::Dir(d.clone()), Origin::Settings),
            FolderState::Partial => {
                error = Some(format!("The install in {} isn't finished. Choose the disc image again to resume it.", d.display()));
                dir = Some(d.clone());
            }
            _ => error = Some(format!("The game's files aren't in {} any more. Choose the disc image to install them again.", d.display())),
        }
    } else if let Some(iso) = &w.game.iso {
        if iso.is_file() {
            return (Pick::Iso(iso.clone()), Origin::Settings);
        }
        error = Some(format!("The disc image {} isn't there any more. Choose it again (or install the game, so it isn't needed).", iso.display()));
    }
    if w.dev.is_dir() {
        return (Pick::Dir(w.dev.clone()), Origin::Dev);
    }
    (Pick::Screen { error, dir }, Origin::Screen)
}

/// Makes the pick the process's data (`ssx3_formats::data::install`) and
/// returns `world` (a path in the data, `DATA/WORLDS/…`, or in a dump) as
/// a path in it.
pub fn use_data(pick: &Pick, world: &str) -> Result<String, String> {
    let comps: Vec<_> = Path::new(world).components().collect();
    let at = comps.iter().position(|c| c.as_os_str().eq_ignore_ascii_case("DATA"));
    // The world's path within the data: from its `DATA` folder on.
    let rel: PathBuf = comps[at.unwrap_or(0)..].iter().collect();
    match pick {
        Pick::Iso(iso) => {
            let d = data::install(GameData::iso(iso).map_err(|e| format!("{}: {e}", iso.display()))?);
            Ok(d.root().join(&rel).to_string_lossy().into_owned())
        }
        Pick::Dir(dir) => {
            data::install(GameData::dir(dir));
            Ok(dir.join(&rel).to_string_lossy().into_owned())
        }
        Pick::Screen { .. } => Ok(world.to_string()),
    }
}

/// The first-run screen is up (inserted at start-up when the choice found
/// no data): the game's start waits for it (`crate::mode`).
#[derive(Resource, Clone, Debug)]
pub struct Setup {
    /// What was wrong with the settings' choice, shown first.
    pub error: Option<String>,
    /// The install folder offered: an unfinished install's, else
    /// [`installer::default_dir`] (`--data-dir` or `SSX3_DATA_DIR` names another).
    pub dir: PathBuf,
}

/// Bytes free for the user at `dir` (its nearest existing folder).
pub fn free_space(dir: &Path) -> Option<u64> {
    let dir = dir.ancestors().find(|d| d.is_dir())?;
    free_space_at(dir)
}

#[cfg(windows)]
fn free_space_at(dir: &Path) -> Option<u64> {
    use std::os::windows::ffi::OsStrExt;
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GetDiskFreeSpaceExW(dir: *const u16, free_to_caller: *mut u64, total: *mut u64, free: *mut u64) -> i32;
    }
    let wide: Vec<u16> = dir.as_os_str().encode_wide().chain([0]).collect();
    let (mut free, mut total, mut all_free) = (0u64, 0u64, 0u64);
    // SAFETY: a NUL-terminated path and three valid out-pointers.
    let ok = unsafe { GetDiskFreeSpaceExW(wide.as_ptr(), &mut free, &mut total, &mut all_free) };
    (ok != 0).then_some(free)
}

#[cfg(unix)]
fn free_space_at(dir: &Path) -> Option<u64> {
    use std::os::unix::ffi::OsStrExt;
    let c = std::ffi::CString::new(dir.as_os_str().as_bytes()).ok()?;
    // SAFETY: a NUL-terminated path and a zeroed statvfs to fill.
    let mut st: libc::statvfs = unsafe { std::mem::zeroed() };
    let ok = unsafe { libc::statvfs(c.as_ptr(), &mut st) } == 0;
    #[allow(clippy::unnecessary_cast)]
    ok.then(|| st.f_bavail as u64 * st.f_frsize as u64)
}

#[cfg(not(any(windows, unix)))]
fn free_space_at(_: &Path) -> Option<u64> {
    None
}

/// What an install of a release's disc into `dir` still needs on the
/// disk: the whole, less what an earlier, unfinished run there already
/// wrote.
pub fn space_still_needed(dir: &Path, release: installer::Release) -> u64 {
    let done: u64 = installer::Manifest::load(dir).files.values().map(|n| n.size).sum();
    installer::space_needed(release).saturating_sub(done)
}

/// "3.49 GB".
pub fn gb(bytes: u64) -> String {
    format!("{:.2} GB", bytes as f64 / 1e9)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let d = std::env::temp_dir().join(format!("ssx3-setup-{}-{name}", std::process::id()));
        let _ = std::fs::remove_dir_all(&d);
        std::fs::create_dir_all(&d).unwrap();
        d
    }

    /// A folder of the game's files: an install (with a manifest, done or
    /// not) or a dump.
    fn game_folder(dir: &Path, manifest: Option<bool>) {
        std::fs::create_dir_all(dir.join("DATA")).unwrap();
        std::fs::write(dir.join(installer::PAL_EXE), b"elf").unwrap();
        if let Some(done) = manifest {
            std::fs::write(dir.join(installer::MANIFEST), format!("# m\nf 3 0000000000000001 SLES_516.97\n{}", if done { "done\n" } else { "" })).unwrap();
        }
    }

    #[test]
    fn the_source_is_chosen_in_order() {
        let root = scratch("order");
        let (iso, env_iso, installed, partial, dev) = (root.join("a.iso"), root.join("env.iso"), root.join("installed"), root.join("partial"), root.join("extracted"));
        std::fs::write(&iso, b"x").unwrap();
        std::fs::write(&env_iso, b"x").unwrap();
        game_folder(&installed, Some(true));
        game_folder(&partial, Some(false));
        let none = root.join("none");
        let w = |f: &dyn Fn(&mut Wanted)| {
            let mut w = Wanted { dev: none.clone(), ..Wanted::default() };
            f(&mut w);
            choose(&w)
        };
        // Nothing: the screen.
        assert_eq!(w(&|_| {}), (Pick::Screen { error: None, dir: None }, Origin::Screen));
        // The flags first, whatever else.
        let all = |w: &mut Wanted| {
            w.env_iso = Some(env_iso.clone());
            w.game = GameSettings { data: Some(installed.clone()), iso: None };
            w.dev = dev.clone();
        };
        assert_eq!(w(&|w| {
            all(w);
            w.iso = Some(iso.clone());
        }), (Pick::Iso(iso.clone()), Origin::Flag));
        assert_eq!(w(&|w| {
            all(w);
            w.data = Some(root.clone());
        }), (Pick::Dir(root.clone()), Origin::Flag));
        // SSX3_ISO before the settings, without a dev dump here.
        assert_eq!(w(&all), (Pick::Iso(env_iso.clone()), Origin::Dev));
        // With one, the settings', then the dump.
        std::fs::create_dir_all(&dev).unwrap();
        assert_eq!(w(&all), (Pick::Dir(installed.clone()), Origin::Settings));
        assert_eq!(w(&|w| {
            all(w);
            w.game = GameSettings::default();
        }), (Pick::Dir(dev.clone()), Origin::Dev));
        std::fs::remove_dir_all(&dev).unwrap();
        // The settings' image, there or moved.
        assert_eq!(w(&|w| w.game.iso = Some(iso.clone())), (Pick::Iso(iso.clone()), Origin::Settings));
        let (moved, _) = w(&|w| w.game.iso = Some(root.join("moved.iso")));
        assert!(matches!(moved, Pick::Screen { error: Some(e), dir: None } if e.contains("isn't there any more")));
        // A partial install is never played: the screen, offering to resume it.
        let (p, _) = w(&|w| w.game.data = Some(partial.clone()));
        assert!(matches!(&p, Pick::Screen { error: Some(e), dir: Some(d) } if e.contains("isn't finished") && *d == partial), "{p:?}");
        // A dump named as the data is played (a dev's `--data extracted`).
        let dump = root.join("dump");
        game_folder(&dump, None);
        assert_eq!(w(&|w| w.game.data = Some(dump.clone())).0, Pick::Dir(dump.clone()));
        let _ = std::fs::remove_dir_all(&root);
    }

    #[test]
    fn free_space_is_read() {
        let free = free_space(&std::env::temp_dir().join("no/such/folder/yet"));
        assert!(free.is_some_and(|f| f > 0), "{free:?}");
    }
}
