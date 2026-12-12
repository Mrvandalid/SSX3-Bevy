//! A release's update files (`docs/updates.md`), as the release job makes
//! them:
//!
//! ```text
//! ssx3-release make-feed --zip <zip> --version <v> --url <zip's url> [--notes <text>]
//!                        [--minimum <v>] [--exe <name>] [--out latest.json]
//! ssx3-release sign <file> [--key <secret key file>] [--out <file>.minisig]
//! ssx3-release verify <file> [--sig <file>.minisig] [--key <public key file>]
//! ssx3-release keygen <dir>
//! ```
//!
//! `sign` reads the minisign secret key from `--key`'s file or else the
//! `UPDATE_SIGNING_KEY` variable (the key file's text), and its password
//! from `UPDATE_SIGNING_PASSWORD` (none: an unencrypted key); it never
//! prompts. `verify` checks with the key built into the game unless `--key`
//! names another. `keygen` makes a throwaway unencrypted pair
//! (`test.pub`, `test.key`) for tests and rehearsals, never for releases.

use std::path::{Path, PathBuf};
use std::process::ExitCode;

use ssx3_update::{Feed, PUBLIC_KEY};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    match run(&args) {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

/// Each `--flag` with its value.
type Flags = Vec<(String, String)>;

/// The value after each `--flag`, and the words without one.
fn options(args: &[String]) -> Result<(Flags, Vec<String>), String> {
    let (mut flags, mut words) = (Vec::new(), Vec::new());
    let mut it = args.iter();
    while let Some(a) = it.next() {
        if let Some(f) = a.strip_prefix("--") {
            let v = it.next().ok_or_else(|| format!("--{f} needs a value"))?;
            flags.push((f.to_string(), v.clone()));
        } else {
            words.push(a.clone());
        }
    }
    Ok((flags, words))
}

fn run(args: &[String]) -> Result<(), String> {
    let Some((cmd, rest)) = args.split_first() else {
        return Err("usage: ssx3-release make-feed | sign | verify | keygen (see docs/updates.md)".into());
    };
    let (flags, words) = options(rest)?;
    let flag = |k: &str| flags.iter().rev().find(|(f, _)| f == k).map(|(_, v)| v.clone());
    let known = |ks: &[&str]| match flags.iter().find(|(f, _)| !ks.contains(&f.as_str())) {
        Some((f, _)) => Err(format!("{cmd}: unknown option --{f}")),
        None => Ok(()),
    };
    match cmd.as_str() {
        "make-feed" => {
            known(&["zip", "version", "url", "notes", "minimum", "exe", "out"])?;
            let zip_path = flag("zip").ok_or("make-feed: --zip is needed")?;
            let zip = std::fs::read(&zip_path).map_err(|e| format!("{zip_path}: {e}"))?;
            let feed = Feed {
                version: flag("version").ok_or("make-feed: --version is needed")?.trim_start_matches('v').to_string(),
                url: flag("url").ok_or("make-feed: --url is needed")?,
                sha256: ssx3_update::sha256(&zip),
                size: zip.len() as u64,
                notes: flag("notes").unwrap_or_default(),
                minimum_version: flag("minimum"),
                exe: flag("exe").unwrap_or_else(|| ssx3_update::EXE_NAME.into()),
            };
            // What the game will do with it: the feed reads, the exe is in the zip.
            let json = feed.to_json();
            Feed::parse(json.as_bytes())?;
            ssx3_update::extract_exe(&zip, &feed.exe)?;
            let out = flag("out").unwrap_or_else(|| "latest.json".into());
            std::fs::write(&out, &json).map_err(|e| format!("{out}: {e}"))?;
            println!("{out}: version {}, {} bytes, sha256 {}", feed.version, feed.size, feed.sha256);
            Ok(())
        }
        "sign" => {
            known(&["key", "out"])?;
            let [file] = &words[..] else { return Err("sign: one file to sign".into()) };
            let key = match flag("key") {
                Some(p) => std::fs::read_to_string(&p).map_err(|e| format!("{p}: {e}"))?,
                None => std::env::var("UPDATE_SIGNING_KEY").map_err(|_| "sign: --key or UPDATE_SIGNING_KEY is needed")?,
            };
            let password = std::env::var("UPDATE_SIGNING_PASSWORD").ok().filter(|p| !p.is_empty());
            let out = flag("out").map_or_else(|| sig_path(file), PathBuf::from);
            sign(Path::new(file), &key, password, &out)?;
            println!("{}", out.display());
            Ok(())
        }
        "verify" => {
            known(&["sig", "key"])?;
            let [file] = &words[..] else { return Err("verify: one file to check".into()) };
            let sig = flag("sig").map_or_else(|| sig_path(file), PathBuf::from);
            let key = match flag("key") {
                Some(p) => std::fs::read_to_string(&p).map_err(|e| format!("{p}: {e}"))?,
                None => PUBLIC_KEY.to_string(),
            };
            let json = std::fs::read(file).map_err(|e| format!("{file}: {e}"))?;
            let sig = std::fs::read_to_string(&sig).map_err(|e| format!("{}: {e}", sig.display()))?;
            let feed = ssx3_update::verify(&json, &sig, &key)?;
            println!("{file}: signed, version {}", feed.version);
            Ok(())
        }
        "keygen" => {
            known(&[])?;
            let [dir] = &words[..] else { return Err("keygen: one folder".into()) };
            let (public, secret) = keygen()?;
            let dir = Path::new(dir);
            std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
            std::fs::write(dir.join("test.pub"), public).map_err(|e| e.to_string())?;
            std::fs::write(dir.join("test.key"), secret).map_err(|e| e.to_string())?;
            println!("{}: test.pub, test.key (unencrypted, for tests only)", dir.display());
            Ok(())
        }
        _ => Err(format!("unknown command {cmd}")),
    }
}

fn sig_path(file: &str) -> PathBuf {
    PathBuf::from(format!("{file}.minisig"))
}

/// `file` signed with the secret key `key` (a minisign key file's text),
/// decrypted with `password` (none: an unencrypted key), into `out`.
fn sign(file: &Path, key: &str, password: Option<String>, out: &Path) -> Result<(), String> {
    let sk_box = minisign::SecretKeyBox::from_string(key).map_err(|e| format!("the secret key can't be read ({e})"))?;
    let sk = match password {
        Some(p) => sk_box.into_secret_key(Some(p)),
        None => sk_box.into_unencrypted_secret_key(),
    }
    .map_err(|e| format!("the secret key can't be opened ({e}); is UPDATE_SIGNING_PASSWORD right?"))?;
    let data = std::fs::read(file).map_err(|e| format!("{}: {e}", file.display()))?;
    let name = file.file_name().map_or_else(String::new, |n| n.to_string_lossy().into_owned());
    let sig = minisign::sign(None, &sk, &data[..], Some(&format!("file:{name}")), Some("signature from the SSX 3 port's update key")).map_err(|e| format!("signing failed ({e})"))?;
    std::fs::write(out, sig.into_string()).map_err(|e| format!("{}: {e}", out.display()))
}

/// A throwaway unencrypted key pair: (public key file, secret key file).
fn keygen() -> Result<(String, String), String> {
    let kp = minisign::KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519).map_err(|e| e.to_string())?;
    let public = kp.pk.to_box().map_err(|e| e.to_string())?.into_string();
    let secret = kp.sk.to_box(Some("throwaway test key")).map_err(|e| e.to_string())?.into_string();
    Ok((public, secret))
}
