//! The flat pictures: their test ([`classify`]), their tracing
//! ([`vectorize`]), the check against the picture ([`error`]) and the
//! shapes drawn through a textured triangle ([`map_through`]).

use lyon_tessellation::math::point;
use lyon_tessellation::path::Path as LyonPath;
use lyon_tessellation::{BuffersBuilder, FillOptions, FillRule, FillTessellator, FillVertex, VertexBuffers};
use visioncortex::clusters::Cluster;
use visioncortex::{BinaryImage, CompoundPathElement, PathSimplifyMode};

/// A vertex of a [`Shape`]: its place over the picture (0..1 across and
/// down) and its colour (straight sRGB RGBA).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Vert {
    pub pos: [f32; 2],
    pub rgba: [u8; 4],
}

/// Triangles, three vertices each, drawn in order (later over earlier).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Shape {
    pub verts: Vec<Vert>,
}

/// The most flat colours a picture may have.
pub const MAX_COLOURS: usize = 8;
/// A pixel is one of the palette's colours within this (the largest of
/// its straight channels' differences, 0..1).
pub const NEAR: f32 = 0.1;
/// The share of a flat picture's pixels that must be one of its colours
/// (or clear); the rest may only be mixes of two of them (edges).
pub const FLAT_SHARE: f32 = 0.85;
pub const MIX_SHARE: f32 = 0.97;
/// The traced shape drawn back at the picture's size against the picture:
/// the mean of the pixels' errors (the largest premultiplied channel's
/// difference, 0..1) at most this, and at most [`MAX_BAD`] of the pixels
/// off by more than [`BAD`].
pub const MAX_ERROR: f32 = 0.035;
pub const MAX_BAD: f32 = 0.03;
pub const BAD: f32 = 0.25;

/// What [`classify`] found.
#[derive(Debug, Clone, PartialEq)]
pub struct Class {
    /// The palette's colours (not counting clear), straight RGBA 0..1, most
    /// pixels first.
    pub palette: Vec<[f32; 4]>,
    /// The share of the pixels that are one of the palette's colours or clear.
    pub flat: f32,
    /// The share that are that or, beside one of those, a mix of two of
    /// them (a hard edge).
    pub mixed: f32,
}

impl Class {
    /// Few flat colours, hard edges.
    pub fn is_flat(&self) -> bool {
        !self.palette.is_empty() && self.palette.len() <= MAX_COLOURS && self.flat >= FLAT_SHARE && self.mixed >= MIX_SHARE
    }
}

/// What became of a picture.
#[derive(Debug, Clone, PartialEq)]
pub enum Outcome {
    /// Not flat ([`Class::is_flat`]): left alone. The palette's size (up to
    /// one past [`MAX_COLOURS`]) and the flat share.
    Photo { colours: u8, flat: f32 },
    /// Flat, but the tracing failed the check.
    Rejected { error: f32, bad: f32 },
    /// Traced, the shape and its check.
    Vector { shape: Shape, error: f32, bad: f32 },
}

impl Outcome {
    pub fn shape(&self) -> Option<&Shape> {
        if let Outcome::Vector { shape, .. } = self { Some(shape) } else { None }
    }

    pub(crate) fn encode(&self) -> Vec<u8> {
        let mut out = Vec::new();
        match self {
            Outcome::Photo { colours, flat } => {
                out.push(0);
                out.push(*colours);
                out.extend(flat.to_le_bytes());
            }
            Outcome::Rejected { error, bad } => {
                out.push(1);
                out.extend(error.to_le_bytes());
                out.extend(bad.to_le_bytes());
            }
            Outcome::Vector { shape, error, bad } => {
                out.push(2);
                out.extend(error.to_le_bytes());
                out.extend(bad.to_le_bytes());
                out.extend((shape.verts.len() as u32).to_le_bytes());
                for v in &shape.verts {
                    out.extend(v.pos[0].to_le_bytes());
                    out.extend(v.pos[1].to_le_bytes());
                    out.extend(v.rgba);
                }
            }
        }
        out
    }

    pub(crate) fn decode(b: &[u8]) -> Option<Outcome> {
        let f = |o: usize| b.get(o..o + 4).map(|s| f32::from_le_bytes(s.try_into().unwrap()));
        match *b.first()? {
            0 => Some(Outcome::Photo { colours: *b.get(1)?, flat: f(2)? }),
            1 => Some(Outcome::Rejected { error: f(1)?, bad: f(5)? }),
            2 => {
                let n = u32::from_le_bytes(b.get(9..13)?.try_into().ok()?) as usize;
                let body = b.get(13..)?;
                if body.len() != n * 12 {
                    return None;
                }
                let verts = body
                    .chunks_exact(12)
                    .map(|c| Vert { pos: [f32::from_le_bytes(c[0..4].try_into().unwrap()), f32::from_le_bytes(c[4..8].try_into().unwrap())], rgba: [c[8], c[9], c[10], c[11]] })
                    .collect();
                Some(Outcome::Vector { shape: Shape { verts }, error: f(1)?, bad: f(5)? })
            }
            _ => None,
        }
    }
}

fn straight(rgba: &[u8], i: usize) -> [f32; 4] {
    let p = &rgba[i * 4..i * 4 + 4];
    [f32::from(p[0]) / 255.0, f32::from(p[1]) / 255.0, f32::from(p[2]) / 255.0, f32::from(p[3]) / 255.0]
}

fn premul(c: [f32; 4]) -> [f32; 4] {
    [c[0] * c[3], c[1] * c[3], c[2] * c[3], c[3]]
}

fn diff(a: [f32; 4], b: [f32; 4]) -> f32 {
    (0..4).map(|k| (a[k] - b[k]).abs()).fold(0.0, f32::max)
}

/// Clear enough to count as nothing.
const CLEAR: f32 = 8.0 / 255.0;

/// A picture's palette and how much of it the palette explains: its
/// colours binned by the top four bits of each channel, the bins holding at
/// least 1% of the coloured pixels (most first, one past [`MAX_COLOURS`] at
/// most) each its pixels' mean; a pixel is flat within [`NEAR`] of one of
/// them (or clear), mixed within it of a blend of two (premultiplied:
/// a colour's soft edge over clear is a blend of it and clear) with pure
/// pixels of both within two pixels: a hard edge, where a glow's or a
/// gradient's run on.
pub fn classify(rgba: &[u8], w: usize, h: usize) -> Class {
    let n = w * h;
    let mut bins: std::collections::HashMap<u16, ([f32; 4], u32)> = std::collections::HashMap::new();
    let mut coloured = 0u32;
    for i in 0..n {
        let c = straight(rgba, i);
        if c[3] < CLEAR {
            continue;
        }
        coloured += 1;
        let p = &rgba[i * 4..i * 4 + 4];
        let bin = u16::from(p[0] >> 4) << 12 | u16::from(p[1] >> 4) << 8 | u16::from(p[2] >> 4) << 4 | u16::from(p[3] >> 4);
        let e = bins.entry(bin).or_insert(([0.0; 4], 0));
        (0..4).for_each(|k| e.0[k] += c[k]);
        e.1 += 1;
    }
    let mut bins: Vec<_> = bins.into_values().collect();
    bins.sort_by(|a, b| b.1.cmp(&a.1).then(a.0.partial_cmp(&b.0).unwrap_or(std::cmp::Ordering::Equal)));
    // The bins gathered into colours, most pixels first: a bin within
    // [`NEAR`] of a colour already found joins it.
    let mut colours: Vec<([f32; 4], u32)> = Vec::new();
    for (sum, count) in bins {
        let mean = sum.map(|v| v / count as f32);
        match colours.iter_mut().find(|(c, _)| diff(*c, mean) <= NEAR) {
            Some((c, n)) => {
                let t = count as f32 / (*n + count) as f32;
                *c = std::array::from_fn(|k| c[k] + (mean[k] - c[k]) * t);
                *n += count;
            }
            None => colours.push((mean, count)),
        }
    }
    colours.sort_by_key(|c| std::cmp::Reverse(c.1));
    let least = (coloured / 100).max(2);
    let palette: Vec<[f32; 4]> = colours.iter().filter(|c| c.1 >= least).take(MAX_COLOURS + 1).map(|c| c.0).collect();
    // Premultiplied, clear first.
    let entries: Vec<[f32; 4]> = std::iter::once([0.0; 4]).chain(palette.iter().map(|&c| premul(c))).collect();
    // Each pixel's colour when pure (one of the colours, or clear: entry
    // 0), none otherwise.
    let pure: Vec<Option<usize>> = (0..n)
        .map(|i| {
            let c = straight(rgba, i);
            if c[3] < CLEAR { Some(0) } else { palette.iter().position(|&q| diff(c, q) <= NEAR).map(|k| k + 1) }
        })
        .collect();
    // Whether a pure pixel of entry `e` is within two pixels of pixel `i`.
    let near = |i: usize, e: usize| {
        let (x, y) = ((i % w) as i32, (i / w) as i32);
        (-2..=2).any(|dy| (-2..=2).any(|dx| {
            let (nx, ny) = (x + dx, y + dy);
            nx >= 0 && ny >= 0 && (nx as usize) < w && (ny as usize) < h && pure[ny as usize * w + nx as usize] == Some(e)
        }))
    };
    let (mut flat, mut mixed) = (0u32, 0u32);
    for (i, pure_i) in pure.iter().enumerate() {
        if pure_i.is_some() {
            flat += 1;
            mixed += 1;
            continue;
        }
        // A hard edge's pixel: a blend of two colours with both close by
        // (a glow or a gradient runs on, away from one of them).
        let p = premul(straight(rgba, i));
        let edge = (0..entries.len()).any(|a| (a + 1..entries.len()).any(|b| segment_distance(p, entries[a], entries[b]) <= NEAR && near(i, a) && near(i, b)));
        if edge {
            mixed += 1;
        }
    }
    let share = |k: u32| if n == 0 { 0.0 } else { k as f32 / n as f32 };
    Class { palette, flat: share(flat), mixed: share(mixed) }
}

/// The largest channel's distance from `p` to the nearest point of the
/// segment `a`–`b` (premultiplied).
fn segment_distance(p: [f32; 4], a: [f32; 4], b: [f32; 4]) -> f32 {
    let d: [f32; 4] = std::array::from_fn(|k| b[k] - a[k]);
    let len = d.iter().map(|v| v * v).sum::<f32>();
    let t = if len > 0.0 { ((0..4).map(|k| (p[k] - a[k]) * d[k]).sum::<f32>() / len).clamp(0.0, 1.0) } else { 0.0 };
    diff(p, std::array::from_fn(|k| a[k] + d[k] * t))
}

/// A picture traced, if it is flat ([`classify`]): each pixel given the
/// nearest of the palette's colours or clear (premultiplied), the colours
/// in order of their pixels (most first), each traced over its own pixels
/// and the later opaque colours' (so a later colour sits on it, no gap at
/// the seam), as splines (vtracer's defaults), else as polygons when the
/// splines fail the check ([`error`]).
pub fn vectorize(rgba: &[u8], w: usize, h: usize) -> Outcome {
    trace(rgba, w, h, false)
}

/// [`vectorize`], or with `keep_rejected` the best tracing of a flat
/// picture even when it fails the check (`ssx3-extract crisp-ui`'s previews).
pub fn trace(rgba: &[u8], w: usize, h: usize, keep_rejected: bool) -> Outcome {
    let class = classify(rgba, w, h);
    if !class.is_flat() || w < 2 || h < 2 {
        return Outcome::Photo { colours: class.palette.len().min(255) as u8, flat: class.flat };
    }
    let entries: Vec<[f32; 4]> = std::iter::once([0.0; 4]).chain(class.palette.iter().map(|&c| premul(c))).collect();
    // The picture upsampled (bilinear, premultiplied) before each texel
    // takes its nearest colour, so the outlines follow the edges' blends to
    // a fraction of a pixel rather than the pixels' stairs.
    let s = upsampling(w, h);
    let (sw, sh) = (w * s, h * s);
    let px = |x: i32, y: i32| premul(straight(rgba, y.clamp(0, h as i32 - 1) as usize * w + x.clamp(0, w as i32 - 1) as usize));
    let owner: Vec<usize> = (0..sw * sh)
        .map(|i| {
            let fx = ((i % sw) as f32 + 0.5) / s as f32 - 0.5;
            let fy = ((i / sw) as f32 + 0.5) / s as f32 - 0.5;
            let (x0, y0) = (fx.floor() as i32, fy.floor() as i32);
            let (tx, ty) = (fx - fx.floor(), fy - fy.floor());
            let (a, b, c, d) = (px(x0, y0), px(x0 + 1, y0), px(x0, y0 + 1), px(x0 + 1, y0 + 1));
            let p: [f32; 4] = std::array::from_fn(|k| (a[k] * (1.0 - tx) + b[k] * tx) * (1.0 - ty) + (c[k] * (1.0 - tx) + d[k] * tx) * ty);
            let mut best = (f32::MAX, 0);
            for (k, &e) in entries.iter().enumerate() {
                let d = diff(p, e);
                if d < best.0 {
                    best = (d, k);
                }
            }
            best.1
        })
        .collect();
    let mut count = vec![0usize; entries.len()];
    owner.iter().for_each(|&o| count[o] += 1);
    let mut order: Vec<usize> = (1..entries.len()).filter(|&k| count[k] > 0).collect();
    order.sort_by(|&a, &b| count[b].cmp(&count[a]).then(a.cmp(&b)));
    let mut best: Option<(Shape, f32, f32)> = None;
    for mode in [PathSimplifyMode::Spline, PathSimplifyMode::Polygon] {
        let shape = trace_layers(&owner, &order, &class.palette, sw, sh, s, mode);
        let (error, bad) = error(&shape, rgba, w, h);
        if error <= MAX_ERROR && bad <= MAX_BAD {
            return Outcome::Vector { shape, error, bad };
        }
        if best.as_ref().is_none_or(|b| error < b.1) {
            best = Some((shape, error, bad));
        }
    }
    match best {
        Some((shape, error, bad)) if keep_rejected => Outcome::Vector { shape, error, bad },
        Some((_, error, bad)) => Outcome::Rejected { error, bad },
        None => Outcome::Rejected { error: 1.0, bad: 1.0 },
    }
}

/// How many times a picture is upsampled before it is traced: 4 for the
/// small ones, fewer as they grow (the tracing's time goes with the texels).
fn upsampling(w: usize, h: usize) -> usize {
    match w.max(h) {
        0..=96 => 4,
        97..=256 => 2,
        _ => 1,
    }
}

/// The layers traced in `order` (palette indices + 1, `owner`'s values).
fn trace_layers(owner: &[usize], order: &[usize], palette: &[[f32; 4]], w: usize, h: usize, s: usize, mode: PathSimplifyMode) -> Shape {
    let mut shape = Shape::default();
    for (rank, &k) in order.iter().enumerate() {
        let colour = palette[k - 1];
        let later_opaque: Vec<usize> = order[rank + 1..].iter().copied().filter(|&j| palette[j - 1][3] >= 0.95).collect();
        let mut mask = BinaryImage::new_w_h(w, h);
        for (i, &o) in owner.iter().enumerate() {
            if o == k || later_opaque.contains(&o) {
                mask.set_pixel(i % w, i / w, true);
            }
        }
        let rgba = colour.map(|v| (v * 255.0).round().clamp(0.0, 255.0) as u8);
        for cluster in mask.to_clusters(false).iter() {
            fill_cluster(cluster, mode, w, h, s, rgba, &mut shape);
        }
    }
    shape
}

/// A cluster's outline (and holes) filled into `shape`.
fn fill_cluster(cluster: &Cluster, mode: PathSimplifyMode, w: usize, h: usize, s: usize, rgba: [u8; 4], shape: &mut Shape) {
    // vtracer's defaults: corners at 60°, segments of 4, 10 passes, splice at 45°.
    let paths = cluster.to_compound_path(mode, 60f64.to_radians(), 4.0, 10, 45f64.to_radians());
    let mut b = LyonPath::builder();
    let mut any = false;
    for p in &paths.paths {
        match p {
            CompoundPathElement::Spline(s) => {
                let Some(first) = s.points.first() else { continue };
                b.begin(point(first.x as f32, first.y as f32));
                for c in s.points[1..].chunks_exact(3) {
                    b.cubic_bezier_to(point(c[0].x as f32, c[0].y as f32), point(c[1].x as f32, c[1].y as f32), point(c[2].x as f32, c[2].y as f32));
                }
                b.end(true);
                any = true;
            }
            CompoundPathElement::PathI32(p) => {
                let Some(first) = p.path.first() else { continue };
                b.begin(point(first.x as f32, first.y as f32));
                p.path[1..].iter().for_each(|q| {
                    b.line_to(point(q.x as f32, q.y as f32));
                });
                b.end(true);
                any = true;
            }
            CompoundPathElement::PathF64(p) => {
                let Some(first) = p.path.first() else { continue };
                b.begin(point(first.x as f32, first.y as f32));
                p.path[1..].iter().for_each(|q| {
                    b.line_to(point(q.x as f32, q.y as f32));
                });
                b.end(true);
                any = true;
            }
        }
    }
    if !any {
        return;
    }
    let path = b.build();
    let mut geom: VertexBuffers<[f32; 2], u32> = VertexBuffers::new();
    // A twentieth of a picture's pixel (`s` texels a pixel here).
    let options = FillOptions::tolerance(0.05 * s as f32).with_fill_rule(FillRule::EvenOdd);
    if FillTessellator::new().tessellate_path(&path, &options, &mut BuffersBuilder::new(&mut geom, |v: FillVertex| v.position().to_array())).is_err() {
        return;
    }
    let (fw, fh) = (w as f32, h as f32);
    shape.verts.extend(geom.indices.iter().map(|&i| {
        let p = geom.vertices[i as usize];
        Vert { pos: [p[0] / fw, p[1] / fh], rgba }
    }));
}

/// The shape drawn at `w × h` pixels, `ss × ss` samples a pixel, each
/// triangle over what is under it: premultiplied RGBA 0..1 a pixel.
pub fn rasterize(shape: &Shape, w: usize, h: usize, ss: usize) -> Vec<[f32; 4]> {
    let (sw, sh) = (w * ss, h * ss);
    let mut samples = vec![[0.0f32; 4]; sw * sh];
    for t in shape.verts.chunks_exact(3) {
        let p: [[f32; 2]; 3] = std::array::from_fn(|k| [t[k].pos[0] * sw as f32, t[k].pos[1] * sh as f32]);
        let area = (p[1][0] - p[0][0]) * (p[2][1] - p[0][1]) - (p[1][1] - p[0][1]) * (p[2][0] - p[0][0]);
        if area.abs() < 1e-9 {
            continue;
        }
        let c = premul(t[0].rgba.map(|v| f32::from(v) / 255.0));
        let x0 = p.iter().map(|q| q[0]).fold(f32::MAX, f32::min).floor().max(0.0) as usize;
        let x1 = (p.iter().map(|q| q[0]).fold(f32::MIN, f32::max).ceil().max(0.0) as usize).min(sw);
        let y0 = p.iter().map(|q| q[1]).fold(f32::MAX, f32::min).floor().max(0.0) as usize;
        let y1 = (p.iter().map(|q| q[1]).fold(f32::MIN, f32::max).ceil().max(0.0) as usize).min(sh);
        let edge = |a: [f32; 2], b: [f32; 2], x: f32, y: f32| ((b[0] - a[0]) * (y - a[1]) - (b[1] - a[1]) * (x - a[0])) * area.signum();
        for y in y0..y1 {
            for x in x0..x1 {
                let (fx, fy) = (x as f32 + 0.5, y as f32 + 0.5);
                if edge(p[0], p[1], fx, fy) >= 0.0 && edge(p[1], p[2], fx, fy) >= 0.0 && edge(p[2], p[0], fx, fy) >= 0.0 {
                    let d = &mut samples[y * sw + x];
                    *d = std::array::from_fn(|k| c[k] + d[k] * (1.0 - c[3]));
                }
            }
        }
    }
    let mut out = vec![[0.0f32; 4]; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut acc = [0.0f32; 4];
            for sy in 0..ss {
                for sx in 0..ss {
                    let s = samples[(y * ss + sy) * sw + x * ss + sx];
                    (0..4).for_each(|k| acc[k] += s[k]);
                }
            }
            out[y * w + x] = acc.map(|v| v / (ss * ss) as f32);
        }
    }
    out
}

/// The shape drawn at the picture's size (16 samples a pixel) against it:
/// the mean of the pixels' errors (the largest premultiplied channel's
/// difference) and the share off by more than [`BAD`].
pub fn error(shape: &Shape, rgba: &[u8], w: usize, h: usize) -> (f32, f32) {
    let got = rasterize(shape, w, h, 4);
    let (mut sum, mut bad) = (0.0f32, 0usize);
    for (i, g) in got.iter().enumerate() {
        let e = diff(*g, premul(straight(rgba, i)));
        sum += e;
        if e > BAD {
            bad += 1;
        }
    }
    let n = (w * h).max(1) as f32;
    (sum / n, bad as f32 / n)
}

/// A vertex drawn: its place (in the space of the triangle it went
/// through) and colour (straight, sRGB, × the triangle's).
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Out {
    pub pos: [f32; 2],
    pub rgba: [f32; 4],
}

/// `shape`, a picture over `rect` (left, top, right, bottom, fractions of
/// its image), drawn through a textured triangle (its vertices' texture
/// coordinates, places and colours): each of the shape's triangles cut to
/// the textured one in texture space and carried to its places, its colour
/// × the textured one's there.
pub fn map_through(shape: &Shape, rect: [f32; 4], uv: [[f32; 2]; 3], pos: [[f32; 2]; 3], rgba: [[f32; 4]; 3], out: &mut Vec<Out>) {
    // Barycentric coordinates of a texture coordinate.
    let det = (uv[1][0] - uv[0][0]) * (uv[2][1] - uv[0][1]) - (uv[2][0] - uv[0][0]) * (uv[1][1] - uv[0][1]);
    if det.abs() < 1e-12 {
        return;
    }
    let bary = |p: [f32; 2]| -> [f32; 3] {
        let (dx, dy) = (p[0] - uv[0][0], p[1] - uv[0][1]);
        let l1 = (dx * (uv[2][1] - uv[0][1]) - dy * (uv[2][0] - uv[0][0])) / det;
        let l2 = ((uv[1][0] - uv[0][0]) * dy - (uv[1][1] - uv[0][1]) * dx) / det;
        [1.0 - l1 - l2, l1, l2]
    };
    let mut poly: Vec<[f32; 3]> = Vec::with_capacity(9);
    let mut next: Vec<[f32; 3]> = Vec::with_capacity(9);
    for t in shape.verts.chunks_exact(3) {
        poly.clear();
        poly.extend(t.iter().map(|v| bary([rect[0] + v.pos[0] * (rect[2] - rect[0]), rect[1] + v.pos[1] * (rect[3] - rect[1])])));
        // Inside already (the common case: the quad shows the whole picture).
        if !poly.iter().all(|l| l.iter().all(|&c| c >= -1e-6)) {
            for k in 0..3 {
                next.clear();
                for i in 0..poly.len() {
                    let (a, b) = (poly[i], poly[(i + 1) % poly.len()]);
                    let (ina, inb) = (a[k] >= 0.0, b[k] >= 0.0);
                    if ina {
                        next.push(a);
                    }
                    if ina != inb {
                        let s = a[k] / (a[k] - b[k]);
                        next.push(std::array::from_fn(|c| a[c] + (b[c] - a[c]) * s));
                    }
                }
                std::mem::swap(&mut poly, &mut next);
                if poly.len() < 3 {
                    break;
                }
            }
            if poly.len() < 3 {
                continue;
            }
        }
        let c = t[0].rgba.map(|v| f32::from(v) / 255.0);
        let vert = |l: [f32; 3]| Out {
            pos: [l[0] * pos[0][0] + l[1] * pos[1][0] + l[2] * pos[2][0], l[0] * pos[0][1] + l[1] * pos[1][1] + l[2] * pos[2][1]],
            rgba: std::array::from_fn(|k| c[k] * (l[0] * rgba[0][k] + l[1] * rgba[1][k] + l[2] * rgba[2][k])),
        };
        for i in 1..poly.len() - 1 {
            out.extend([vert(poly[0]), vert(poly[i]), vert(poly[i + 1])]);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn picture(w: usize, h: usize, f: impl Fn(usize, usize) -> [u8; 4]) -> Vec<u8> {
        (0..w * h).flat_map(|i| f(i % w, i / w)).collect()
    }

    #[test]
    fn a_disc_traces_within_the_check() {
        let (w, h) = (24, 24);
        let rgba = picture(w, h, |x, y| {
            let (dx, dy) = (x as f32 + 0.5 - 12.0, y as f32 + 0.5 - 12.0);
            if dx * dx + dy * dy < 81.0 { [40, 200, 90, 255] } else { [0, 0, 0, 0] }
        });
        let o = vectorize(&rgba, w, h);
        let Outcome::Vector { error, .. } = o else { panic!("{o:?}") };
        assert!(error <= MAX_ERROR);
        // The cache's form goes both ways.
        assert_eq!(Outcome::decode(&o.encode()), Some(o));
    }

    #[test]
    fn a_gradient_is_a_photo() {
        let (w, h) = (32, 32);
        let rgba = picture(w, h, |x, y| [(x * 8) as u8, (y * 8) as u8, 128, 255]);
        assert!(matches!(vectorize(&rgba, w, h), Outcome::Photo { .. }));
    }

    #[test]
    fn two_colours_stack_without_a_gap() {
        // A white square with a red one in it.
        let (w, h) = (20, 20);
        let rgba = picture(w, h, |x, y| match (x, y) {
            (6..14, 6..14) => [255, 0, 0, 255],
            (2..18, 2..18) => [255, 255, 255, 255],
            _ => [0, 0, 0, 0],
        });
        let o = vectorize(&rgba, w, h);
        let Outcome::Vector { shape, error, bad } = &o else { panic!("{o:?}") };
        assert!(*error < 0.02 && *bad < 0.01, "{error} {bad}");
        // White first (more pixels), red over it.
        assert_eq!(shape.verts.first().unwrap().rgba, [255, 255, 255, 255]);
        assert_eq!(shape.verts.last().unwrap().rgba, [255, 0, 0, 255]);
    }

    #[test]
    fn mapping_cuts_to_the_triangle() {
        // A unit square of one colour over the whole image, through the
        // triangle over its lower-left half, placed at 10× its size.
        let v = |x, y| Vert { pos: [x, y], rgba: [255, 255, 255, 255] };
        let shape = Shape { verts: vec![v(0.0, 0.0), v(1.0, 0.0), v(1.0, 1.0), v(0.0, 0.0), v(1.0, 1.0), v(0.0, 1.0)] };
        let mut out = Vec::new();
        let uv = [[0.0, 0.0], [0.0, 1.0], [1.0, 1.0]];
        let pos = [[0.0, 0.0], [0.0, 10.0], [10.0, 10.0]];
        map_through(&shape, [0.0, 0.0, 1.0, 1.0], uv, pos, [[1.0, 0.5, 1.0, 1.0]; 3], &mut out);
        let area: f32 = out.chunks_exact(3).map(|t| ((t[1].pos[0] - t[0].pos[0]) * (t[2].pos[1] - t[0].pos[1]) - (t[2].pos[0] - t[0].pos[0]) * (t[1].pos[1] - t[0].pos[1])).abs() * 0.5).sum();
        assert!((area - 50.0).abs() < 1e-3, "{area}");
        assert!(out.iter().all(|o| o.rgba == [1.0, 0.5, 1.0, 1.0]));
    }
}
