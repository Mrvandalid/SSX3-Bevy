//! Parsers for the file formats on the SSX 3 (PS2) disc.
//!
//! Every format has a spec in `docs/formats/`; the module docs point to it.
//! Nothing here depends on Bevy, and no game data is embedded in the crate.

pub mod big;
pub mod bytes;
pub mod data;
pub mod ea_audio;
pub mod ea_codec;
pub mod eam;
pub mod elf;
pub mod gs;
pub mod huff;
pub mod hud_layout;
pub mod inf;
pub mod installer;
pub mod irradiance;
pub mod iso;
pub mod loc;
pub mod movie;
pub mod nis;
pub mod lui;
pub mod path_map;
pub mod qsort;
pub mod refpack;
pub mod release;
pub mod rider;
pub mod sfn;
pub mod speech;
pub mod ssh;
pub mod vu;
pub mod watrig;
pub mod wire;
pub mod world;

/// Errors from every parser in this crate.
#[derive(Debug, thiserror::Error)]
pub enum Error {
    #[error(transparent)]
    Io(#[from] std::io::Error),
    /// The data is not the format the parser expects, or is corrupt.
    #[error("{format}: {msg}")]
    Format { format: &'static str, msg: String },
}

pub type Result<T> = std::result::Result<T, Error>;

/// Builds an [`Error::Format`].
pub(crate) fn bad(format: &'static str, msg: impl Into<String>) -> Error {
    Error::Format { format, msg: msg.into() }
}

#[cfg(test)]
pub(crate) mod test_data {
    use std::path::PathBuf;

    /// The retail ISO named by `SSX3_ISO`, or `None` so the test can skip.
    pub fn iso_path() -> Option<PathBuf> {
        iso_path_of("SSX3_ISO")
    }

    /// The image an environment variable names (`SSX3_ISO_PAL_V2`,
    /// `SSX3_ISO_NTSC_U` for the other releases), or `None`.
    pub fn iso_path_of(var: &str) -> Option<PathBuf> {
        let path = PathBuf::from(std::env::var_os(var)?);
        if path.is_file() {
            Some(path)
        } else {
            eprintln!("{var} is set but {} is not a file; skipping", path.display());
            None
        }
    }
}
