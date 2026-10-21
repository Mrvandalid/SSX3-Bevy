//! The `map-edit` mod's seam (`ssx3_mods::map_edit`): its file found and
//! read for the race's load, whose parse applies it to the world before
//! anything is built from it (`crate::world`'s `parse`).

use std::path::{Path, PathBuf};

use bevy::prelude::*;
use ssx3_mods::Mod;
use ssx3_mods::map_edit::Edits;

use crate::Args;

/// The run's edits: `None` with the mod off, or its file missing or wrong
/// (said in the log, the world left as the game's).
pub fn edits(args: &Args) -> Option<Edits> {
    if !crate::mods::on(args, Mod::MapEdit) {
        return None;
    }
    let file = find(args.mod_options.text(Mod::MapEdit, "file"), crate::audio::extracted(args));
    let text = match std::fs::read_to_string(&file) {
        Ok(t) => t,
        Err(e) => {
            warn!("map-edit: {}: {e}", file.display());
            return None;
        }
    };
    match Edits::parse(&text) {
        Ok(e) => Some(e),
        Err(e) => {
            warn!("map-edit: {}: {e}", file.display());
            None
        }
    }
}

/// The option's path: as given when absolute or found from the working
/// directory, else beside the extracted dump.
fn find(option: &str, extracted: &Path) -> PathBuf {
    let p = PathBuf::from(option);
    if p.is_absolute() || p.exists() {
        return p;
    }
    std::path::absolute(extracted).ok().and_then(|r| r.parent().map(|d| d.join(&p))).filter(|d| d.exists()).unwrap_or(p)
}
