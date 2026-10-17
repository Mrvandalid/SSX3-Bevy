//! A rider's model posed as the game poses it, op by op in the console's
//! arithmetic (`docs/code/anim.md`, `docs/code/rider.md`): the blender
//! (`anim_blend`, `0x30EFD8`: the clips sampled by `0x311040`/`0x312948`,
//! the rotations decoded in VU0 code, the layers' weights in the EE's), the
//! forward kinematics (`model_fk`, `0x30FF28`) from the two roots, and
//! `rider_pose`'s board alignment and leg IK (`0x11EB98`, `0x11F3D8`). The
//! riding reads its bones: the hips, the board root, the sphere tree's
//! centres (the bones' places, `0x3295A8`), so they are the game's to the
//! bit once their inputs are.

use glam::{Vec3, Vec4};
use ssx3_formats::rider::{afl, mpf};

use crate::fpu::{add, asin, cross3, fadd, fdiv, fsqrt, fsub, mul, quat_mul, quat_rotate, sincos, sub, vrecip, vrsqrt, vsqrt};

/// The EE's `mul.s`, `add.s` and `sub.s`, for the sampler.
pub struct Ee;

impl afl::Arith for Ee {
    fn mul(&self, a: f32, b: f32) -> f32 {
        mul(a, b)
    }
    fn add(&self, a: f32, b: f32) -> f32 {
        fadd(a, b)
    }
    fn sub(&self, a: f32, b: f32) -> f32 {
        fsub(a, b)
    }
}

/// The skeleton's bones (part 0, file 0's 22) and the board's two
/// (`board_rootg`, `board_childg`: part 1), in the model's order.
pub const BODY: usize = 22;
pub const BONES: usize = BODY + 2;
/// `board_rootg`, `board_childg` (`Rider+0x8A0`, `+0x8A4`).
pub const BOARD_ROOT: usize = BODY;
pub const BOARD_CHILD: usize = BODY + 1;

/// π/2 as the game holds it (gp−0x7980, gp−0x797C, gp−0x7978).
const HALF_PI: f32 = 1.570_796_4;

/// A bone record (`Model+0x0C` part's `+0x38`, 0x50 bytes).
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub struct Bone {
    pub parent: Option<usize>,
    /// The clip part whose channel drives it (0 the body, 1 the board).
    pub part: u8,
    /// `+0x14`: bit 0 a translation, bit 1 a rotation.
    pub flags: u16,
    /// Its first curve in its part's channel (`Model+0x20`, less the
    /// part's first bone's).
    pub curve: usize,
    /// `+0x16`: the bone it takes its channels from mirrored (in the model).
    pub partner: usize,
    /// `+0x18`: the mirrored rotation's components.
    pub table: [u8; 4],
    /// `+0x40`: the mirrored translation's scale.
    pub scale: Vec4,
    /// `+0x20`, `+0x30`: the rest translation and rotation.
    pub rest_t: Vec4,
    pub rest_r: Vec4,
}

/// The rider's model: its bones and where the feet sit on the board
/// (`Rider+0x8F0`–`+0x930`, from setup).
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
pub struct Model {
    pub bones: [Bone; BONES],
    /// thigh, shin, foot: right (`+0x8E0`), left (`+0x910`).
    pub legs: Option<[[usize; 3]; 2]>,
}

/// One instance as the blender takes it (80 bytes: `anim_track_instances`).
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Inst {
    pub clip: usize,
    pub time: f32,
    /// The blender's layer (`0x48D178`): higher first.
    pub layer: u8,
    pub weight: f32,
    /// The bones it may write (`+0x10`), by model index.
    pub mask: u64,
    /// The root transform (`+0x20`, `+0x30`).
    pub offset: Vec4,
    pub rot: Vec4,
    pub mirror: bool,
}

/// Every bone's local transform as the blender leaves it (`Model+0x24`,
/// `+0x28`).
#[derive(Clone, Copy, Debug, PartialEq, serde::Serialize, serde::Deserialize)]
pub struct Locals {
    pub t: [Vec4; BONES],
    pub r: [Vec4; BONES],
}

/// A transform in the world (`Model+0x2C`: the place, its w the root's,
/// and the rotation).
pub type World = (Vec4, Vec4);

/// The VU0's four-lane dot product as the game sums it ((x + y) + z) + w.
pub fn dot4(a: Vec4, b: Vec4) -> f32 {
    add(add(add(mul(a.x, b.x), mul(a.y, b.y)), mul(a.z, b.z)), mul(a.w, b.w))
}

fn add4(a: Vec4, b: Vec4) -> Vec4 {
    Vec4::new(add(a.x, b.x), add(a.y, b.y), add(a.z, b.z), add(a.w, b.w))
}

fn sub4(a: Vec4, b: Vec4) -> Vec4 {
    Vec4::new(sub(a.x, b.x), sub(a.y, b.y), sub(a.z, b.z), sub(a.w, b.w))
}

fn scale4(a: Vec4, s: f32) -> Vec4 {
    Vec4::new(mul(a.x, s), mul(a.y, s), mul(a.z, s), mul(a.w, s))
}

/// `v` turned by q, its w 0 (the VU0's `quat_rotate` with `vsub.w`).
fn turn(q: Vec4, v: Vec4) -> Vec4 {
    quat_rotate(q, v.truncate()).extend(0.0)
}

/// A place as `model_fk` and its kin move it: `v` turned by q, then `p`
/// added in all four lanes.
fn place(q: Vec4, v: Vec4, p: Vec4) -> Vec4 {
    add4(turn(q, v), p)
}

/// A bone's three rotation values as `anim_blend`'s VU0 code makes a
/// quaternion of them (`0x30F9A4`–`0x30FAC4`): per value v, m = ⌊v⌋ as the
/// hardware takes it (cut toward zero, one less when v + |v| is 0), k =
/// m >> 1, u = (v − k) − k, s = −((u − 1) − 1)·u (negated when m & 2), c =
/// √(1 − s²) by the EE's `sqrt.s` (negated when (m + 1) & 2); then (c₀,
/// (s₀s₁)c₂, s₀c₁, (s₀s₁)s₂) by `mul.s`.
pub fn decode(v: [f32; 3]) -> Vec4 {
    let (mut s, mut c) = ([0f32; 3], [0f32; 3]);
    for k in 0..3 {
        let x = v[k];
        let m = (x as i32) - i32::from(add(x, x.abs()) == 0.0);
        let half = (m >> 1) as f32;
        let u = sub(sub(x, half), half);
        let p = mul(sub(sub(u, 1.0), 1.0), u);
        let pos = sub(0.0, p);
        s[k] = if m & 2 == 0 { pos } else { p };
        let r = fsqrt(add(mul(pos, p), 1.0));
        c[k] = if (m + 1) & 2 == 0 { r } else { sub(0.0, r) };
    }
    let ss = mul(s[0], s[1]);
    Vec4::new(c[0], mul(ss, c[2]), mul(s[0], c[1]), mul(ss, s[2]))
}

/// The blender's weight snap: below 0.03 nothing, from 0.97 all.
fn snap(f: f32) -> f32 {
    if f < 0.03 {
        0.0
    } else if 0.97 <= f {
        1.0
    } else {
        f
    }
}

impl Model {
    /// From the skeleton's bones (the top part, file 0) and the board's
    /// (`board_BindingsA`, its first two), and the feet's places on the
    /// board as setup records them ([`Model::feet`]).
    pub fn new(body: &[mpf::Bone], board: &[mpf::Bone]) -> Option<Self> {
        if body.len() < BODY || board.len() < 2 {
            return None;
        }
        let rec = |b: &mpf::Bone, part: u8, first: usize, curve: usize| {
            let parent = b.parent.and_then(|(_, i)| usize::try_from(i).ok()).map(|i| i + first);
            let partner = usize::try_from(b.mirror_partner).map_or(0, |p| p + first);
            let [x, y, z] = b.position;
            let [rx, ry, rz, rw] = b.rotation;
            Bone { parent, part, flags: b.flags, curve, partner, table: b.mirror_table, scale: Vec4::from(b.scale), rest_t: Vec4::new(x, y, z, 1.0), rest_r: Vec4::new(rx, ry, rz, rw) }
        };
        let mut bones = [rec(&body[0], 0, 0, 0); BONES];
        let mut curve = 0;
        for (i, b) in body.iter().take(BODY).enumerate() {
            bones[i] = rec(b, 0, 0, curve);
            curve += 3 * (usize::from(b.flags & 1) + usize::from(b.flags >> 1 & 1));
        }
        let mut curve = 0;
        for (i, b) in board.iter().take(2).enumerate() {
            bones[BODY + i] = rec(b, 1, BODY, curve);
            curve += 3 * (usize::from(b.flags & 1) + usize::from(b.flags >> 1 & 1));
        }
        let named = |name: &str| body.iter().take(BODY).position(|b| b.name.eq_ignore_ascii_case(name));
        let leg = |side: &str| Some([named(&format!("thigh{side}"))?, named(&format!("shin{side}"))?, named(&format!("foot{side}"))?]);
        Some(Model { bones, legs: leg("right").zip(leg("left")).map(|(r, l)| [r, l]) })
    }

    /// The bones a clip's parts cover (the part's bone mask, `+0x10`).
    pub fn clip_mask(&self, bank: &afl::Bank, clip: usize) -> u64 {
        let mut mask = 0;
        for part in [0u8, 1] {
            if bank.part_channel(clip, part).is_some() {
                for (i, b) in self.bones.iter().enumerate() {
                    if b.part == part {
                        mask |= 1 << i;
                    }
                }
            }
        }
        mask
    }

    /// The rest pose.
    pub fn rest(&self) -> Locals {
        Locals { t: self.bones.map(|b| b.rest_t), r: self.bones.map(|b| b.rest_r) }
    }

    /// `anim_blend` (`0x30EFD8`) over `insts`, highest layer first. Per
    /// bone: an instance under 0.03 counts for nothing; a lower layer first
    /// takes the coverage c += (1 − c) × s (at most 1) and s 0; each
    /// covering instance adds its weight to s and sets the bone toward its
    /// own by ((1 − c) × w) ÷ s, snapped; at 1 outright, else
    /// (old − old·f) + new·f lane by lane, a rotation turned to the old
    /// one's side first (by the dot's sign bit) and normalised (`vrsqrt`).
    /// A bone none writes is at rest. Each instance's values: its clip's
    /// part sampled at its time ([`afl::Bank::sample_at`]), mirrored by
    /// the partner's channels (the translation × the bone's `+0x40`, the
    /// rotation's components by its table), a root bone through the
    /// instance's root transform (t′ = q·t + offset, r′ = q ⊗ r).
    pub fn blend(&self, bank: &afl::Bank, insts: &[Inst]) -> Locals {
        let mut out = self.rest();
        let (mut cover, mut sum) = ([0f32; BONES], [0f32; BONES]);
        let mut layer = insts.first().map_or(0, |x| x.layer);
        let mut values: [Vec<f32>; 2] = [Vec::new(), Vec::new()];
        for x in insts {
            if x.weight < 0.03 {
                continue;
            }
            if x.layer < layer {
                for (c, s) in cover.iter_mut().zip(sum.iter_mut()) {
                    *c = fadd(*c, mul(fsub(1.0, *c), *s));
                    if 1.0 < *c {
                        *c = 1.0;
                    }
                    *s = 0.0;
                }
                layer = x.layer;
            }
            let mask = self.clip_mask(bank, x.clip) & x.mask;
            let mut sampled = [false; 2];
            for b in 0..BONES {
                if mask >> b & 1 == 0 {
                    continue;
                }
                sum[b] = fadd(sum[b], x.weight);
                let f = snap(fdiv(mul(fsub(1.0, cover[b]), x.weight), sum[b]));
                if f == 0.0 {
                    continue;
                }
                let bone = &self.bones[b];
                let part = usize::from(bone.part);
                if !sampled[part] {
                    values[part].clear();
                    if let Some(ch) = bank.part_channel(x.clip, bone.part) {
                        let _ = bank.sample_at(&Ee, x.clip, ch, x.time, 0, 0x80, &mut values[part]);
                    }
                    sampled[part] = true;
                }
                let v = &values[part];
                let mut at = if x.mirror { self.bones[bone.partner].curve } else { bone.curve };
                let get = |i: usize| v.get(i).copied().unwrap_or(0.0);
                if bone.flags & 1 != 0 {
                    let mut t = Vec4::new(get(at), get(at + 1), get(at + 2), 1.0);
                    at += 3;
                    if x.mirror {
                        t = Vec4::new(mul(t.x, bone.scale.x), mul(t.y, bone.scale.y), mul(t.z, bone.scale.z), mul(t.w, bone.scale.w));
                    }
                    if bone.parent.is_none() {
                        t = if t.w == 0.0 { turn(x.rot, t) } else { place(x.rot, t, x.offset) };
                    }
                    out.t[b] = if f == 1.0 { t } else { add4(sub4(out.t[b], scale4(out.t[b], f)), scale4(t, f)) };
                }
                if bone.flags & 2 != 0 {
                    let mut q = decode([get(at), get(at + 1), get(at + 2)]);
                    if x.mirror {
                        let pick = |k: u8| if k < 4 { q[usize::from(k)] } else { -q[usize::from(k & 3)] };
                        q = Vec4::new(pick(bone.table[0]), pick(bone.table[1]), pick(bone.table[2]), pick(bone.table[3]));
                    }
                    if bone.parent.is_none() {
                        q = quat_mul(x.rot, q);
                    }
                    out.r[b] = if f == 1.0 {
                        q
                    } else {
                        let old = out.r[b];
                        if dot4(old, q).is_sign_negative() {
                            q = -q;
                        }
                        let r = add4(sub4(old, scale4(old, f)), scale4(q, f));
                        scale4(r, vrsqrt(dot4(r, r)))
                    };
                }
            }
        }
        out
    }

    /// `model_fk` (`0x30FF28`): bone by bone, the parent's world transform
    /// (a root bone the next of `roots`: the hips the body's, `board_rootg`
    /// the board's), the rotation parent ⊗ local, the place the local
    /// translation × the scale's lanes turned by the parent's rotation plus
    /// the parent's place.
    pub fn fk(&self, l: &Locals, scale: Vec4, roots: [World; 2]) -> [World; BONES] {
        let mut out = [(Vec4::ZERO, Vec4::W); BONES];
        let mut next = roots.into_iter();
        for (i, b) in self.bones.iter().enumerate() {
            let (pp, pq) = match b.parent {
                Some(p) => out[p],
                None => next.next().unwrap_or((Vec4::W, Vec4::W)),
            };
            let t = Vec4::new(mul(l.t[i].x, scale.x), mul(l.t[i].y, scale.y), mul(l.t[i].z, scale.z), mul(l.t[i].w, scale.w));
            out[i] = (place(pq, t, pp), quat_mul(pq, l.r[i]));
        }
        out
    }

    /// The feet's places on the board as setup records them (`rider_setup`
    /// state 6, `0x11CA04`–`0x11CCD8`): `pose` (anim 5's first frame) put
    /// through `model_fk` at the identity roots and the rider's scale; each
    /// foot's transform in `board_childg`'s frame: c̄ ⊗ q, and c̄·p −
    /// c̄·c_p (c̄ the child's rotation conjugated). Right, then left.
    pub fn feet(&self, pose: &Locals, scale: Vec4) -> Option<[World; 2]> {
        let [right, left] = self.legs?;
        let id = (Vec4::new(0.0, 0.0, 0.0, 1.0), Vec4::W);
        let w = self.fk(pose, scale, [id, id]);
        let (cp, cq) = w[BOARD_CHILD];
        let inv = Vec4::new(-cq.x, -cq.y, -cq.z, cq.w);
        let back = scale4(turn(inv, cp), -1.0);
        let foot = |f: usize| (place(inv, w[f].0, back), quat_mul(inv, w[f].1));
        Some([foot(right[2]), foot(left[2])])
    }

    /// `rider_pose` (`0x11EB98`) from the blender's locals: `root` the
    /// leaned root (`rider_lean` after the air's drawn rotation); the body's
    /// root lowered by the absorption along its own Z (`+0x2C8`, not in
    /// state 0xD), the board's not; `model_fk`; then the board's ground
    /// alignment and leg IK ([`Model::align_board`], [`Model::leg_ik`]).
    pub fn pose(&self, l: &Locals, a: &Posing) -> [World; BONES] {
        let (p, q) = a.root;
        let body = if a.absorb != 0.0 { add4(p, turn(q, Vec4::new(mul(0.0, a.absorb), mul(0.0, a.absorb), a.absorb, 0.0))) } else { p };
        let board = a.lost_board.unwrap_or(a.root);
        let mut l = *l;
        if a.lost_board.is_some() {
            for b in [BOARD_ROOT, BOARD_CHILD] {
                (l.t[b], l.r[b]) = (Vec4::new(0.0, 0.0, 0.0, 1.0), Vec4::W);
            }
        }
        let mut w = self.fk(&l, a.scale, [(body, q), board]);
        if a.align != 0.0 {
            self.align_board(&mut w, &l, a);
        }
        if a.ik != 0.0
            && let (Some(legs), Some(feet)) = (self.legs, a.feet)
        {
            let (cp, cq) = w[BOARD_CHILD];
            for (leg, (fp, fq)) in legs.into_iter().zip(feet) {
                let target = (place(cq, fp, cp), quat_mul(cq, fq));
                self.leg_ik(&mut w, &l, a.scale, a.ik, leg, target);
            }
        }
        w
    }

    /// `rider_pose` step 5 (`0x11ED94`–`0x11F148`): `board_rootg`'s X axis
    /// from its rotation in the EE's arithmetic; the axis n × X (n the
    /// board's normal, `+0x390`) over its length (`vsqrt`, `vdiv`), skipped
    /// at 1e−8 or under; the turn (π/2 − asin(min(len, 1))) × the weight,
    /// or (asin − π/2) × it when n · X < 0, about it on the left; then the
    /// chatter's raise along `+0x370` × it; and `board_childg` again from
    /// its local.
    fn align_board(&self, w: &mut [World; BONES], l: &Locals, a: &Posing) {
        let (bp, q) = w[BOARD_ROOT];
        let (x, y, z, qw) = (q.x, q.y, q.z, q.w);
        let sq = fadd(mul(y, y), mul(z, z));
        let xz = fsub(mul(x, z), mul(qw, y));
        let xy = fadd(mul(x, y), mul(qw, z));
        let axis_x = Vec4::new(fsub(1.0, fadd(sq, sq)), fadd(xy, xy), fadd(xz, xz), 0.0);
        let n = a.normal.extend(0.0);
        let axis = cross3(n.truncate(), axis_x.truncate()).extend(0.0);
        let exp = std::env::var("EXP").unwrap_or_default();
        let len = if exp.contains('a') { dot4(axis, axis).sqrt() } else { vsqrt(dot4(axis, axis)) };
        let mut q = q;
        if exp.contains('n') {
            q = Vec4::W;
        }
        if 1e-8 < len {
            let axis = scale4(axis, vrecip(len));
            let s = asin(len.min(1.0));
            let angle = if dot4(n, axis_x) < 0.0 { mul(fsub(s, HALF_PI), a.align) } else { mul(fsub(HALF_PI, s), a.align) };
            let (sn, cs) = sincos(mul(angle, 0.5));
            q = quat_mul(Vec4::new(mul(sn, axis.x), mul(sn, axis.y), mul(sn, axis.z), cs), q);
        }
        let mut bp = bp;
        if 0.0 < a.raise {
            bp = add4(bp, scale4(scale4(a.raise_dir.extend(0.0), a.raise), a.align));
        }
        w[BOARD_ROOT] = (bp, q);
        let c = BOARD_CHILD;
        let t = Vec4::new(mul(l.t[c].x, a.scale.x), mul(l.t[c].y, a.scale.y), mul(l.t[c].z, a.scale.z), mul(l.t[c].w, a.scale.w));
        w[c] = (place(q, t, bp), quat_mul(q, l.r[c]));
    }

    /// `rider_leg_ik` (`0x11F3D8`) op by op: the foot to the target (at a
    /// weight under 1, part way: the place lerped, the rotation by the
    /// game's slerp); the knee's bend from the law of cosines by `asin`,
    /// (0, 0, sin, cos)(½(asin c − π/2)); the thigh swung by the turn
    /// taking the reached foot's direction onto the target's (both
    /// normalised by `vrsqrt`), skipped at 1e−5 or under; the shin anew.
    fn leg_ik(&self, w: &mut [World; BONES], l: &Locals, scale: Vec4, weight: f32, [thigh, shin, foot]: [usize; 3], (tp, tq): World) {
        w[foot] = if weight == 1.0 {
            (tp, tq)
        } else {
            let (fp, fq) = w[foot];
            let q = crate::pose::slerp(weight, glam::Quat::from_vec4(fq), glam::Quat::from_vec4(tq));
            (add4(fp, scale4(sub4(tp, fp), weight)), Vec4::from(q))
        };
        let l1 = mul(l.t[shin].x, scale.x);
        let l2 = mul(l.t[foot].x, scale.x);
        let (l1s, l2s, l12) = (mul(l1, l1), mul(l2, l2), mul(l1, l2));
        let (hp, hq) = w[thigh];
        let d = sub4(w[foot].0, hp);
        let c = fdiv(mul(fsub(fsub(dot4(d, d), l1s), l2s), 0.5), l12);
        let c = if -1.0 <= c { c.min(1.0) } else { -1.0 };
        let (s, k) = sincos(mul(fsub(asin(c), HALF_PI), 0.5));
        let knee = Vec4::new(mul(s, 0.0), mul(s, 0.0), mul(s, 1.0), k);
        let shin_q = quat_mul(hq, knee);
        let bone1 = Vec4::new(l1, 0.0, 0.0, 1.0);
        let knee_p = place(hq, bone1, hp);
        let reached = place(shin_q, Vec4::new(l2, 0.0, 0.0, 1.0), knee_p);
        let unit = |v: Vec4| scale4(v, vrsqrt(dot4(v, v)));
        let a = unit(sub4(reached, hp));
        let b = unit(d);
        let axis = cross3(a.truncate(), b.truncate()).extend(0.0);
        let len = vsqrt(dot4(axis, axis));
        let mut hq = hq;
        if 0.000_01 < len {
            let axis = scale4(axis, vrecip(len));
            let (sn, cs) = sincos(mul(asin(len), 0.5));
            hq = quat_mul(Vec4::new(mul(sn, axis.x), mul(sn, axis.y), mul(sn, axis.z), cs), hq);
            w[thigh].1 = hq;
        }
        w[shin] = (place(hq, bone1, hp), quat_mul(hq, knee));
    }
}

/// What `rider_pose` reads besides the locals.
#[derive(Clone, Copy, Debug, serde::Serialize, serde::Deserialize)]
pub struct Posing {
    /// The leaned root (place, rotation).
    pub root: World,
    /// `+0x2C8` (0 in state 0xD).
    pub absorb: f32,
    /// The lost board's root (`+0x130`, `+0x140`) while it flies alone.
    pub lost_board: Option<World>,
    /// The model's scale lanes (`+0x140`).
    pub scale: Vec4,
    /// The board's alignment weight (`+0x2BC`) and the normal it aligns to
    /// (`+0x390`).
    pub align: f32,
    pub normal: Vec3,
    /// The chatter's raise (`+0x31C`) and its direction (`+0x370`).
    pub raise: f32,
    pub raise_dir: Vec3,
    /// The leg IK's weight (`+0x318`; 0 in state 0xD) and the feet's places
    /// on the board ([`Model::feet`]).
    pub ik: f32,
    pub feet: Option<[World; 2]>,
}
