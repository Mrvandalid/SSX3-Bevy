//! The disc's cinematics' actor clip keys (`SSX3_EXTRACTED`, the dump;
//! skipped without it): `rider_actor_step` (`0x124788`) reads a clip key's
//! own bytes `+0x00` (the roots turned by π, or back), `+0x01` (the rider
//! moved to follow the clip's posed root) and `+0x02` (moved on by
//! `rider_start_shift`) on the actor's first clip track (track 0), and
//! every key there has all three 0: only the turn back runs, as
//! `anim_turn_roots(0)`, which turns nothing (`docs/code/nis.md`).

use std::path::Path;

use ssx3_formats::data;
use ssx3_formats::nis::{Track, parse_script};

fn walk(dir: &Path, out: &mut Vec<std::path::PathBuf>) {
    for e in data::read_dir(dir).unwrap().flatten() {
        let p = e.path();
        if data::is_dir(&p) {
            walk(&p, out);
        } else if p.extension().is_some_and(|x| x.eq_ignore_ascii_case("isb")) {
            out.push(p);
        }
    }
}

#[test]
fn actor_clip_keys_have_no_root_bytes() {
    let Ok(dump) = std::env::var("SSX3_EXTRACTED") else { return };
    let mut files = Vec::new();
    walk(&Path::new(&dump).join("DATA"), &mut files);
    assert!(files.len() > 200, "{} scripts", files.len());
    let (mut keys, mut set) = (0, 0);
    for p in &files {
        let s = parse_script(&data::read(p).unwrap()).unwrap();
        for o in s.objects.iter().filter(|o| o.kind == 5) {
            if let Some(Track::Clips(clips)) = o.tracks.first() {
                for k in clips {
                    keys += 1;
                    if k.extra.iter().take(3).any(|&b| b != 0) {
                        set += 1;
                    }
                }
            }
        }
    }
    assert_eq!((keys, set), (567, 0));
}
