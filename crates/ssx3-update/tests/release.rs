//! A release end to end against a fake release server on 127.0.0.1: the
//! feed made and signed by `ssx3-release` with a throwaway key, checked,
//! the zip downloaded through a redirect (as GitHub's), verified, and its
//! exe swapped in for a dummy exe in a temporary folder.

use std::collections::HashMap;
use std::io::{Read, Write};
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::Command;
use std::sync::{Arc, Mutex};
use std::time::Duration;

use ssx3_update::{EXE_NAME, Feed, Verdict};

type Routes = Arc<Mutex<HashMap<String, (u16, Vec<u8>)>>>;

/// A tiny HTTP/1.1 server: each path's status and body (a 302's body is
/// its Location).
fn serve() -> (String, Routes) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", listener.local_addr().unwrap());
    let routes: Routes = Arc::default();
    let r = routes.clone();
    std::thread::spawn(move || {
        for conn in listener.incoming() {
            let Ok(mut c) = conn else { continue };
            let r = r.clone();
            std::thread::spawn(move || {
                let mut req = Vec::new();
                let mut buf = [0u8; 1024];
                while !req.windows(4).any(|w| w == b"\r\n\r\n") {
                    match c.read(&mut buf) {
                        Ok(0) | Err(_) => return,
                        Ok(n) => req.extend_from_slice(&buf[..n]),
                    }
                }
                let line = String::from_utf8_lossy(&req).lines().next().unwrap_or_default().to_string();
                let path = line.split(' ').nth(1).unwrap_or("/").to_string();
                let (status, body) = r.lock().unwrap().get(&path).cloned().unwrap_or((404, b"not found".to_vec()));
                let head = match status {
                    302 => format!("HTTP/1.1 302 Found\r\nLocation: {}\r\nContent-Length: 0\r\nConnection: close\r\n\r\n", String::from_utf8_lossy(&body)),
                    s => format!("HTTP/1.1 {s} X\r\nContent-Length: {}\r\nContent-Type: application/octet-stream\r\nConnection: close\r\n\r\n", body.len()),
                };
                let _ = c.write_all(head.as_bytes());
                if status != 302 {
                    let _ = c.write_all(&body);
                }
            });
        }
    });
    (base, routes)
}

fn scratch(name: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("ssx3-update-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

/// A release's zip as `tools/package.py` lays it out: one folder, the exe
/// and the player's docs.
fn release_zip(exe: &[u8]) -> Vec<u8> {
    let mut out = std::io::Cursor::new(Vec::new());
    let mut z = zip::ZipWriter::new(&mut out);
    let opts = zip::write::SimpleFileOptions::default().compression_method(zip::CompressionMethod::Deflated);
    z.start_file(format!("ssx3-port-0.2.0-abc1234/{EXE_NAME}"), opts).unwrap();
    z.write_all(exe).unwrap();
    z.start_file("ssx3-port-0.2.0-abc1234/README-player.txt", opts).unwrap();
    z.write_all(b"read me").unwrap();
    z.finish().unwrap();
    out.into_inner()
}

fn tool(args: &[&str], env: &[(&str, &str)]) -> Result<String, String> {
    let mut c = Command::new(env!("CARGO_BIN_EXE_ssx3-release"));
    c.args(args).env_remove("UPDATE_SIGNING_KEY").env_remove("UPDATE_SIGNING_PASSWORD");
    for (k, v) in env {
        c.env(k, v);
    }
    let o = c.output().unwrap();
    if o.status.success() { Ok(String::from_utf8_lossy(&o.stdout).into_owned()) } else { Err(String::from_utf8_lossy(&o.stderr).into_owned()) }
}

fn s(p: &Path) -> &str {
    p.to_str().unwrap()
}

/// A throwaway key pair from `ssx3-release keygen`: (public, secret) text.
fn keys(dir: &Path) -> (String, String) {
    tool(&["keygen", s(dir)], &[]).unwrap();
    (std::fs::read_to_string(dir.join("test.pub")).unwrap(), std::fs::read_to_string(dir.join("test.key")).unwrap())
}

#[test]
fn signatures() {
    let dir = scratch("sigs");
    let (public, secret) = keys(&dir.join("a"));
    let (other, _) = keys(&dir.join("b"));
    let zip = dir.join("r.zip");
    std::fs::write(&zip, release_zip(b"MZ new exe")).unwrap();
    let feed = dir.join("latest.json");
    tool(&["make-feed", "--zip", s(&zip), "--version", "v0.2.0", "--url", "https://example.org/r.zip", "--notes", "Faster loads.", "--out", s(&feed)], &[]).unwrap();
    // Signed from the variables, as the release job does.
    tool(&["sign", s(&feed)], &[("UPDATE_SIGNING_KEY", &secret)]).unwrap();
    let json = std::fs::read(&feed).unwrap();
    let sig = std::fs::read_to_string(dir.join("latest.json.minisig")).unwrap();
    let f = ssx3_update::verify(&json, &sig, &public).unwrap();
    assert_eq!((f.version.as_str(), f.notes.as_str(), f.size), ("0.2.0", "Faster loads.", std::fs::metadata(&zip).unwrap().len()));
    tool(&["verify", s(&feed), "--key", s(&dir.join("a/test.pub"))], &[]).unwrap();
    // Not by our key: refused, by the tool's default (the built-in key) too.
    assert!(ssx3_update::verify(&json, &sig, &other).is_err());
    assert!(ssx3_update::verify(&json, &sig, ssx3_update::PUBLIC_KEY).is_err());
    assert!(tool(&["verify", s(&feed)], &[]).is_err());
    // A feed changed after signing: another version, or another zip's hash.
    let text = String::from_utf8(json.clone()).unwrap();
    let newer = text.replace("0.2.0", "9.9.9");
    assert!(ssx3_update::verify(newer.as_bytes(), &sig, &public).is_err());
    let hash = &f.sha256;
    let swapped = text.replace(hash.as_str(), &"0".repeat(64));
    assert!(ssx3_update::verify(swapped.as_bytes(), &sig, &public).unwrap_err().contains("doesn't verify"));
    // A zip without the exe makes no feed.
    let empty = dir.join("e.zip");
    std::fs::write(&empty, release_zip(b"MZ")).unwrap();
    assert!(tool(&["make-feed", "--zip", s(&empty), "--version", "0.2.0", "--url", "https://e/x.zip", "--exe", "other.exe", "--out", s(&dir.join("x.json"))], &[]).is_err());
    // A password-protected key, as the maintainer's: opened by the variable.
    let kp = minisign::KeyPair::generate_encrypted_keypair(minisign::KeyAlgorithm::Ed25519, Some("pw".into())).unwrap();
    let enc = kp.sk.to_box(None).unwrap().into_string();
    let enc_pub = kp.pk.to_box().unwrap().into_string();
    assert!(tool(&["sign", s(&feed)], &[("UPDATE_SIGNING_KEY", &enc), ("UPDATE_SIGNING_PASSWORD", "wrong")]).is_err());
    tool(&["sign", s(&feed)], &[("UPDATE_SIGNING_KEY", &enc), ("UPDATE_SIGNING_PASSWORD", "pw")]).unwrap();
    let sig = std::fs::read_to_string(dir.join("latest.json.minisig")).unwrap();
    assert!(ssx3_update::verify(&json, &sig, &enc_pub).is_ok());
    let _ = std::fs::remove_dir_all(&dir);
}

#[test]
fn update_end_to_end() {
    let dir = scratch("e2e");
    let (public, _) = keys(&dir.join("keys"));
    let (base, routes) = serve();
    let new_exe = b"MZ\x90\0 the new exe, version 0.2.0".to_vec();
    let zip = release_zip(&new_exe);
    let zip_path = dir.join("r.zip");
    std::fs::write(&zip_path, &zip).unwrap();
    let feed_path = dir.join("latest.json");
    // The feed points at a download that redirects, as GitHub's does.
    tool(&["make-feed", "--zip", s(&zip_path), "--version", "0.2.0", "--url", &format!("{base}/download/r.zip"), "--out", s(&feed_path)], &[]).unwrap();
    tool(&["sign", s(&feed_path), "--key", s(&dir.join("keys/test.key"))], &[]).unwrap();
    {
        let mut r = routes.lock().unwrap();
        r.insert("/latest.json".into(), (200, std::fs::read(&feed_path).unwrap()));
        r.insert("/latest.json.minisig".into(), (200, std::fs::read(dir.join("latest.json.minisig")).unwrap()));
        r.insert("/download/r.zip".into(), (302, format!("{base}/objects/r.zip").into_bytes()));
        r.insert("/objects/r.zip".into(), (200, zip.clone()));
    }
    let url = format!("{base}/latest.json");
    let t = Duration::from_secs(10);
    // Up to date, newer, and by a stranger's key.
    assert_eq!(ssx3_update::check(&url, "0.2.0", &public, t), Ok(Verdict::UpToDate));
    let Ok(Verdict::Update(feed)) = ssx3_update::check(&url, "0.1.0", &public, t) else { panic!("no update offered") };
    assert!(ssx3_update::check(&url, "0.1.0", ssx3_update::PUBLIC_KEY, t).is_err());
    // Nothing there, and nothing listening: errors, quickly.
    assert!(ssx3_update::check(&format!("{base}/none.json"), "0.1.0", &public, t).is_err());
    assert!(ssx3_update::check("http://127.0.0.1:9/latest.json", "0.1.0", &public, Duration::from_secs(3)).is_err());

    // The swap, on a copy of a dummy exe.
    let game = dir.join("game");
    std::fs::create_dir_all(&game).unwrap();
    let exe = game.join(EXE_NAME);
    std::fs::write(&exe, b"MZ the old exe").unwrap();
    let mut seen = 0;
    ssx3_update::install(&feed, &exe, |n, of| {
        assert!(n <= of);
        seen = n;
    })
    .unwrap();
    assert_eq!(seen, zip.len() as u64);
    assert_eq!(std::fs::read(&exe).unwrap(), new_exe);
    assert_eq!(std::fs::read(ssx3_update::old_path(&exe)).unwrap(), b"MZ the old exe");
    assert!(ssx3_update::clean_up(&exe));

    // A download that isn't the signed one: the old exe untouched.
    std::fs::write(&exe, b"MZ the old exe").unwrap();
    let mut bad = zip.clone();
    let last = bad.len() - 30;
    bad[last] ^= 0xFF;
    routes.lock().unwrap().insert("/objects/r.zip".into(), (200, bad));
    let e = ssx3_update::install(&feed, &exe, |_, _| {}).unwrap_err();
    assert!(e.contains("SHA-256"), "{e}");
    routes.lock().unwrap().insert("/objects/r.zip".into(), (200, zip[..zip.len() - 1].to_vec()));
    assert!(ssx3_update::install(&feed, &exe, |_, _| {}).unwrap_err().contains("bytes"));
    let lie = Feed { size: zip.len() as u64 - 1, ..feed.clone() };
    routes.lock().unwrap().insert("/objects/r.zip".into(), (200, zip.clone()));
    assert!(ssx3_update::install(&lie, &exe, |_, _| {}).unwrap_err().contains("bigger"));
    assert_eq!(std::fs::read(&exe).unwrap(), b"MZ the old exe");
    assert!(!ssx3_update::old_path(&exe).exists());
    let _ = std::fs::remove_dir_all(&dir);
}
