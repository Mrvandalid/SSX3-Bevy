//! A font glyph's coverage as smooth outlines, for its distance field
//! (`super::font_sdf`): the 4-bit bitmaps' pixel staircases become the
//! straight lines and curves they stand for, their corners kept sharp.
//!
//! 1. **Contours**: marching squares over the coverage at one half
//!    (between pixel centres, linearly): a hard edge lands on the pixels'
//!    boundary, an antialiased one where its coverage puts it, and a 1:1
//!    staircase is already a straight diagonal.
//! 2. **Polygon**: each closed contour replaced by the fewest straight
//!    segments that stay within [`TOLERANCE`] of its points (the shallower
//!    staircases' zigzags straightened, the glyph's features kept).
//! 3. **Corners**: each segment's line fitted (least squares) to the
//!    contour's points along it, away from its ends, and each vertex moved
//!    to where its two lines meet, so a corner the marching squares cut is
//!    sharp again.
//! 4. **Curves**: a vertex turning less than [`SMOOTH_TURN`] between short
//!    segments is a curve's, not a corner's: a quadratic Bézier from the
//!    middle of one segment to the middle of the next, the vertex its
//!    control point.
//!
//! The outline is checked against the bitmap ([`check`]): drawn back at the
//! glyph's own size, it may differ by at most half a pixel's coverage at a
//! pixel (the staircases' corners, which it smooths) and little on
//! average; a glyph that fails keeps the upsampled bitmap's edge.

/// How far (pixels) a straight segment may pass from the contour's points.
pub const TOLERANCE: f32 = 0.2;
/// A segment shorter than this (pixels) between longer ones is a corner
/// the contour cut, made one vertex where its neighbours' lines meet.
pub const CUT_CORNER: f32 = 0.85;
/// The most a vertex turns (radians, about 110°) for it to move to where
/// its lines meet.
pub const MAX_MEET_TURN: f32 = 1.92;
/// How far (pixels) a staircase's points may lie from its line.
pub const STAIR: f32 = 0.45;
/// The least slope a staircase's line may have (the sine of 15°) from the
/// rows or the columns.
pub const STAIR_SLOPE: f32 = 0.26;
/// The turn (radians) under which a vertex between short segments is a
/// curve's (about 46°): a rounded corner's steps; a corner turns 90°.
pub const SMOOTH_TURN: f32 = 1.05;
/// A vertex is a curve's only beside a segment shorter than this (pixels).
pub const SMOOTH_LENGTH: f32 = 2.5;
/// The check: how much a pixel's coverage may differ (a staircase's
/// corner, which the line cuts, by up to a half), how many pixels may
/// differ by up to [`MAX_WORST`] (where a corner's lines meet), and the
/// mean.
pub const MAX_PIXEL: f32 = 0.6;
pub const MAX_WORST: f32 = 0.85;
pub const MAX_OVER: usize = 2;
pub const MAX_MEAN: f32 = 0.1;
/// A glyph no pixel of which differs by more than this passes whatever its
/// mean (a small one's, all edge).
pub const CLOSE: f32 = 0.35;

type P = [f32; 2];

/// A glyph's outline: closed loops of line segments (curves flattened),
/// in pixels over the glyph's rectangle (y down).
#[derive(Debug, Clone, Default, PartialEq)]
pub struct Outline {
    pub loops: Vec<Vec<P>>,
}

/// The contours of `cov` (`w × h`, 0..1, row by row) at one half, pixel
/// centres at i + 0.5, closed loops; outside the rectangle nothing.
pub fn contours(cov: &[f32], w: usize, h: usize) -> Vec<Vec<P>> {
    // Samples with a ring of empty around.
    let (sw, sh) = (w + 2, h + 2);
    let at = |x: usize, y: usize| -> f32 { if x == 0 || y == 0 || x > w || y > h { 0.0 } else { cov[(y - 1) * w + x - 1] } };
    // An edge between samples: horizontal (x, y)–(x + 1, y) is (x, y, 0),
    // vertical (x, y)–(x, y + 1) is (x, y, 1); a segment links two.
    let key = |x: usize, y: usize, v: usize| (y * sw + x) * 2 + v;
    let point = |x: usize, y: usize, v: usize| -> P {
        let (x1, y1) = if v == 0 { (x + 1, y) } else { (x, y + 1) };
        let (a, b) = (at(x, y), at(x1, y1));
        let t = ((0.5 - a) / (b - a)).clamp(0.0, 1.0);
        // Sample (x, y) is pixel x - 1's centre: x - 0.5.
        [x as f32 - 0.5 + t * (x1 as f32 - x as f32), y as f32 - 0.5 + t * (y1 as f32 - y as f32)]
    };
    let mut next: std::collections::HashMap<usize, usize> = std::collections::HashMap::new();
    for cy in 0..sh - 1 {
        for cx in 0..sw - 1 {
            // Corners clockwise (y down): top left, top right, bottom
            // right, bottom left; edges after each corner.
            let v = [at(cx, cy), at(cx + 1, cy), at(cx + 1, cy + 1), at(cx, cy + 1)];
            let inside = v.map(|c| c >= 0.5);
            if inside.iter().all(|&i| i) || inside.iter().all(|&i| !i) {
                continue;
            }
            let edges = [key(cx, cy, 0), key(cx + 1, cy, 1), key(cx, cy + 1, 0), key(cx, cy, 1)];
            // Edge k joins corner k and corner k + 1: out → in, in → out.
            let into: Vec<usize> = (0..4).filter(|&k| !inside[k] && inside[(k + 1) % 4]).collect();
            let outof: Vec<usize> = (0..4).filter(|&k| inside[k] && !inside[(k + 1) % 4]).collect();
            if into.len() == 1 {
                next.insert(edges[into[0]], edges[outof[0]]);
            } else {
                // A saddle: by the middle.
                let mid = v.iter().sum::<f32>() / 4.0 >= 0.5;
                if !mid {
                    // The inside corners apart: a segment round each.
                    for &i in &into {
                        let o = *outof.iter().find(|&&o| o == (i + 1) % 4).unwrap_or(&outof[0]);
                        next.insert(edges[i], edges[o]);
                    }
                } else {
                    // Joined through the middle: a segment round each
                    // outside corner.
                    for &i in &into {
                        let o = *outof.iter().find(|&&o| (o + 1) % 4 == i).unwrap_or(&outof[0]);
                        next.insert(edges[i], edges[o]);
                    }
                }
            }
        }
    }
    let mut loops = Vec::new();
    let mut keys: Vec<usize> = next.keys().copied().collect();
    keys.sort_unstable();
    let mut seen = std::collections::HashSet::new();
    for start in keys {
        if seen.contains(&start) {
            continue;
        }
        let mut lp = Vec::new();
        let mut e = start;
        loop {
            seen.insert(e);
            let (cell, v) = (e / 2, e % 2);
            lp.push(point(cell % sw, cell / sw, v));
            match next.get(&e) {
                Some(&n) if n != start && !seen.contains(&n) => e = n,
                _ => break,
            }
        }
        if lp.len() >= 3 {
            loops.push(lp);
        }
    }
    loops
}

fn sub(a: P, b: P) -> P {
    [a[0] - b[0], a[1] - b[1]]
}

fn len(a: P) -> f32 {
    a[0].hypot(a[1])
}

/// The distance from `p` to the segment `a`–`b`.
fn seg_dist(p: P, a: P, b: P) -> f32 {
    let (ab, ap) = (sub(b, a), sub(p, a));
    let l2 = ab[0] * ab[0] + ab[1] * ab[1];
    let t = if l2 > 0.0 { ((ap[0] * ab[0] + ap[1] * ab[1]) / l2).clamp(0.0, 1.0) } else { 0.0 };
    len([ap[0] - t * ab[0], ap[1] - t * ab[1]])
}

/// Whether a run of contour points is a staircase about a straight line:
/// within [`STAIR`] of its fitted line on both sides, crossing it again and
/// again (a slope's steps, not a curve's start or a step in an edge, which
/// stay on one side for long). None when too far from any line to become
/// one by going on.
fn staircase(run: &[P]) -> Option<bool> {
    let (c, d) = fit_line(run)?;
    // A slope, not an edge along the pixels' rows or columns with a step
    // in it (which stays as the bitmap has it).
    if d[0].abs().min(d[1].abs()) < STAIR_SLOPE {
        return Some(false);
    }
    let r: Vec<f32> = run.iter().map(|p| (p[0] - c[0]) * d[1] - (p[1] - c[1]) * d[0]).collect();
    if r.iter().any(|v| v.abs() > STAIR) {
        return None;
    }
    // Crossings of the line among the points off it.
    let mut sides = r.iter().filter(|v| v.abs() > 0.1).map(|v| v.signum());
    let Some(mut last) = sides.next() else { return Some(true) };
    let mut crossings = 0;
    for s in sides {
        if s != last {
            crossings += 1;
            last = s;
        }
    }
    Some(crossings >= 4 && crossings * 4 >= run.len())
}

/// The fewest vertices (indices into the closed `pts`) whose segments
/// stay within [`TOLERANCE`] of the points between them.
fn polygon(pts: &[P]) -> Vec<usize> {
    let n = pts.len();
    // reach[i]: how many points on a segment from i may span.
    let reach: Vec<usize> = (0..n)
        .map(|i| {
            let mut best = 1;
            for span in 2..n {
                let (a, b) = (pts[i], pts[(i + span) % n]);
                // Each point between within the tolerance of the chord, or
                // a staircase about its line.
                if (1..span).all(|k| seg_dist(pts[(i + k) % n], a, b) <= TOLERANCE) {
                    best = span;
                    continue;
                }
                let run: Vec<P> = (0..=span).map(|k| pts[(i + k) % n]).collect();
                match staircase(&run) {
                    Some(true) => best = span,
                    Some(false) => {}
                    None => break,
                }
            }
            best
        })
        .collect();
    // The fewest jumps round from each start (as far as it may go each
    // time); the start with the fewest, then the least deviation.
    let mut best: Option<(usize, f32, Vec<usize>)> = None;
    for s in 0..n {
        let mut v = vec![s];
        let mut at = 0usize;
        while at + reach[(s + at) % n] < n {
            at += reach[(s + at) % n];
            v.push((s + at) % n);
            if v.len() > n {
                break;
            }
        }
        let count = v.len();
        if best.as_ref().is_some_and(|b| b.0 < count) {
            continue;
        }
        let dev: f32 = (0..count)
            .map(|k| {
                let (a, b) = (v[k], v[(k + 1) % count]);
                let span = (b + n - a) % n;
                let span = if span == 0 { n } else { span };
                (1..span).map(|j| seg_dist(pts[(a + j) % n], pts[a], pts[b]).powi(2)).sum::<f32>()
            })
            .sum();
        if best.as_ref().is_none_or(|b| count < b.0 || dev < b.1) {
            best = Some((count, dev, v));
        }
    }
    best.map(|b| b.2).unwrap_or_default()
}

/// The line (a point and a unit direction) fitted to `pts` by least
/// squares (their principal axis); none for fewer than two.
fn fit_line(pts: &[P]) -> Option<(P, P)> {
    if pts.len() < 2 {
        return None;
    }
    let n = pts.len() as f32;
    let c = [pts.iter().map(|p| p[0]).sum::<f32>() / n, pts.iter().map(|p| p[1]).sum::<f32>() / n];
    let (mut sxx, mut sxy, mut syy) = (0.0, 0.0, 0.0);
    for p in pts {
        let (dx, dy) = (p[0] - c[0], p[1] - c[1]);
        sxx += dx * dx;
        sxy += dx * dy;
        syy += dy * dy;
    }
    let angle = 0.5 * (2.0 * sxy).atan2(sxx - syy);
    Some((c, [angle.cos(), angle.sin()]))
}

/// Where two lines meet, none when nearly parallel.
fn meet(l1: (P, P), l2: (P, P)) -> Option<P> {
    let ((p, d), (q, e)) = (l1, l2);
    let den = d[0] * e[1] - d[1] * e[0];
    if den.abs() < 0.17 {
        return None;
    }
    let w = sub(q, p);
    let t = (w[0] * e[1] - w[1] * e[0]) / den;
    Some([p[0] + t * d[0], p[1] + t * d[1]])
}

/// One closed contour as a smooth loop (flattened): the polygon, its
/// corners moved to where the lines meet, its curves' vertices rounded.
fn smooth_loop(pts: &[P]) -> Vec<P> {
    let n = pts.len();
    let v = polygon(pts);
    let m = v.len();
    if m < 3 {
        return pts.to_vec();
    }
    // Each segment's points, less those near its ends (a cut corner's).
    let lines: Vec<Option<(P, P)>> = (0..m)
        .map(|k| {
            let (a, b) = (v[k], v[(k + 1) % m]);
            let span = (b + n - a) % n;
            let seg: Vec<P> = (0..=span).map(|j| pts[(a + j) % n]).collect();
            let inner: Vec<P> = seg.iter().copied().filter(|&p| len(sub(p, pts[a])) > 0.75 && len(sub(p, pts[b])) > 0.75).collect();
            fit_line(if inner.len() >= 2 { &inner } else { &seg })
        })
        .collect();
    let mut corners: Vec<P> = (0..m)
        .map(|k| {
            let orig = pts[v[k]];
            // A sharp tip (a V's) stays where the contour has it: its lines
            // meet past what the bitmap covers.
            let (a, b) = (sub(orig, pts[v[(k + m - 1) % m]]), sub(pts[v[(k + 1) % m]], orig));
            if (a[0] * b[1] - a[1] * b[0]).atan2(a[0] * b[0] + a[1] * b[1]).abs() > MAX_MEET_TURN {
                return orig;
            }
            match (lines[(k + m - 1) % m], lines[k]) {
                (Some(l1), Some(l2)) => meet(l1, l2).filter(|p| len(sub(*p, orig)) <= CUT_CORNER).unwrap_or(orig),
                _ => orig,
            }
        })
        .collect();
    let mut lines = lines;
    // A corner the marching squares cut (a segment under a pixel between
    // two longer ones whose lines meet by it): the one vertex where they
    // meet.
    let mut k = 0;
    while k < corners.len() && corners.len() > 3 {
        let m = corners.len();
        let (a, b) = (corners[k], corners[(k + 1) % m]);
        let short = len(sub(b, a));
        let (before, after) = (len(sub(a, corners[(k + m - 1) % m])), len(sub(corners[(k + 2) % m], b)));
        let mid = [(a[0] + b[0]) * 0.5, (a[1] + b[1]) * 0.5];
        let joined = if short < CUT_CORNER && before > short && after > short {
            match (lines[(k + m - 1) % m], lines[(k + 1) % m]) {
                (Some(l1), Some(l2)) => meet(l1, l2).filter(|p| len(sub(*p, mid)) <= CUT_CORNER),
                _ => None,
            }
        } else {
            None
        };
        if let Some(p) = joined {
            // The segment k gone; its two vertices one (the line after it
            // the next segment's).
            lines.remove(k);
            if k + 1 < m {
                corners[k] = p;
                corners.remove(k + 1);
            } else {
                corners[0] = p;
                corners.remove(k);
            }
        } else {
            k += 1;
        }
    }
    let m = corners.len();
    // Curves: a vertex that turns a little, by a short segment.
    let mut out = Vec::new();
    for k in 0..m {
        let (prev, here, next) = (corners[(k + m - 1) % m], corners[k], corners[(k + 1) % m]);
        let (a, b) = (sub(here, prev), sub(next, here));
        let turn = (a[0] * b[1] - a[1] * b[0]).atan2(a[0] * b[0] + a[1] * b[1]).abs();
        let curve = turn < SMOOTH_TURN && len(a).min(len(b)) < SMOOTH_LENGTH;
        if curve {
            // As far either side as half the shorter segment.
            let d = len(a).min(len(b)) * 0.5;
            let (s, e) = ([here[0] - a[0] / len(a) * d, here[1] - a[1] / len(a) * d], [here[0] + b[0] / len(b) * d, here[1] + b[1] / len(b) * d]);
            const STEPS: usize = 6;
            for i in 0..=STEPS {
                let t = i as f32 / STEPS as f32;
                let (u, w) = ((1.0 - t) * (1.0 - t), 2.0 * t * (1.0 - t));
                out.push([u * s[0] + w * here[0] + t * t * e[0], u * s[1] + w * here[1] + t * t * e[1]]);
            }
        } else {
            out.push(here);
        }
    }
    out
}

/// The glyph's outline, made from its coverage.
pub fn outline(cov: &[f32], w: usize, h: usize) -> Outline {
    Outline { loops: contours(cov, w, h).iter().map(|c| smooth_loop(c)).collect() }
}

/// Whether `p` is inside the outline (even-odd).
fn inside(o: &Outline, p: P) -> bool {
    let mut c = false;
    for lp in &o.loops {
        let n = lp.len();
        for i in 0..n {
            let (a, b) = (lp[i], lp[(i + 1) % n]);
            if (a[1] > p[1]) != (b[1] > p[1]) && p[0] < a[0] + (p[1] - a[1]) / (b[1] - a[1]) * (b[0] - a[0]) {
                c = !c;
            }
        }
    }
    c
}

/// The outline drawn at the glyph's size: each pixel's coverage (`ss` × `ss`
/// samples).
pub fn rasterize(o: &Outline, w: usize, h: usize, ss: usize) -> Vec<f32> {
    let mut out = vec![0.0; w * h];
    for y in 0..h {
        for x in 0..w {
            let mut n = 0;
            for j in 0..ss {
                for i in 0..ss {
                    if inside(o, [x as f32 + (i as f32 + 0.5) / ss as f32, y as f32 + (j as f32 + 0.5) / ss as f32]) {
                        n += 1;
                    }
                }
            }
            out[y * w + x] = n as f32 / (ss * ss) as f32;
        }
    }
    out
}

/// How an outline drawn back at the glyph's size differs from its
/// coverage.
#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Fit {
    /// The largest difference at a pixel.
    pub worst: f32,
    /// The mean over the pixels either covers.
    pub mean: f32,
    /// The pixels differing by more than [`MAX_PIXEL`].
    pub over: usize,
}

impl Fit {
    /// Within the budget.
    pub fn passes(&self) -> bool {
        self.worst <= MAX_WORST && self.over <= MAX_OVER && (self.mean <= MAX_MEAN || self.worst <= CLOSE)
    }
}

/// The check: the outline drawn back against the coverage.
pub fn check(o: &Outline, cov: &[f32], w: usize, h: usize) -> Fit {
    let r = rasterize(o, w, h, 8);
    let (mut worst, mut sum, mut n, mut over) = (0.0f32, 0.0f32, 0usize, 0usize);
    for (a, b) in r.iter().zip(cov) {
        if *a > 0.0 || *b > 0.0 {
            let d = (a - b).abs();
            worst = worst.max(d);
            sum += d;
            n += 1;
            over += usize::from(d > MAX_PIXEL);
        }
    }
    Fit { worst, mean: if n > 0 { sum / n as f32 } else { 0.0 }, over }
}

/// The outline's signed distance field over the glyph, `k` texels a pixel:
/// each texel's distance (pixels) to the outline, positive inside, as a
/// byte over ±`spread` (128 on the edge).
pub fn field(o: &Outline, w: usize, h: usize, k: usize, spread: f32) -> Vec<u8> {
    field_with(o, w, h, k, spread, false, 0.0)
}

/// [`field`], inside by the non-zero rule when `nonzero` (a TrueType
/// outline's, whose contours may overlap; else even-odd), the edge moved
/// out by `grow` pixels (in by a negative one).
pub fn field_with(o: &Outline, w: usize, h: usize, k: usize, spread: f32, nonzero: bool, grow: f32) -> Vec<u8> {
    let (fw, fh) = (w * k, h * k);
    let s = 1.0 / k as f32;
    let mut dist = vec![spread; fw * fh];
    // Each segment stamps the texels within the spread of it.
    for lp in &o.loops {
        let n = lp.len();
        for i in 0..n {
            let (a, b) = (lp[i], lp[(i + 1) % n]);
            let x0 = ((a[0].min(b[0]) - spread) * k as f32).floor().max(0.0) as usize;
            let x1 = (((a[0].max(b[0]) + spread) * k as f32).ceil().max(0.0) as usize).min(fw);
            let y0 = ((a[1].min(b[1]) - spread) * k as f32).floor().max(0.0) as usize;
            let y1 = (((a[1].max(b[1]) + spread) * k as f32).ceil().max(0.0) as usize).min(fh);
            for ty in y0..y1 {
                for tx in x0..x1 {
                    let p = [(tx as f32 + 0.5) * s, (ty as f32 + 0.5) * s];
                    let d = seg_dist(p, a, b);
                    let cell = &mut dist[ty * fw + tx];
                    if d < *cell {
                        *cell = d;
                    }
                }
            }
        }
    }
    // The sign, row by row: the crossings (even-odd, or their windings).
    let mut out = vec![0u8; fw * fh];
    let mut xs: Vec<(f32, i32)> = Vec::new();
    for ty in 0..fh {
        let py = (ty as f32 + 0.5) * s;
        xs.clear();
        for lp in &o.loops {
            let n = lp.len();
            for i in 0..n {
                let (a, b) = (lp[i], lp[(i + 1) % n]);
                if (a[1] > py) != (b[1] > py) {
                    xs.push((a[0] + (py - a[1]) / (b[1] - a[1]) * (b[0] - a[0]), if b[1] > a[1] { 1 } else { -1 }));
                }
            }
        }
        xs.sort_by(|a, b| a.0.total_cmp(&b.0));
        let (mut c, mut wind) = (0, 0i32);
        for tx in 0..fw {
            let px = (tx as f32 + 0.5) * s;
            while c < xs.len() && xs[c].0 <= px {
                wind += if nonzero { xs[c].1 } else { 1 };
                c += 1;
            }
            let d = dist[ty * fw + tx];
            let inside = if nonzero { wind != 0 } else { wind % 2 == 1 };
            let signed = if inside { d } else { -d } + grow;
            let v = 0.5 + signed / (2.0 * spread);
            out[ty * fw + tx] = (v.clamp(0.0, 1.0) * 255.0).round() as u8;
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(w: usize, h: usize, f: impl Fn(usize, usize) -> f32) -> Vec<f32> {
        (0..w * h).map(|i| f(i % w, i / w)).collect()
    }

    #[test]
    fn a_square_keeps_its_corners() {
        // Pixels 2..8 square: its outline the square 2..8, corners sharp.
        let cov = grid(10, 10, |x, y| if (2..8).contains(&x) && (2..8).contains(&y) { 1.0 } else { 0.0 });
        let o = outline(&cov, 10, 10);
        assert_eq!(o.loops.len(), 1);
        let lp = &o.loops[0];
        assert_eq!(lp.len(), 4, "{lp:?}");
        for c in [[2.0, 2.0], [8.0, 2.0], [8.0, 8.0], [2.0, 8.0]] {
            assert!(lp.iter().any(|p| len(sub(*p, c)) < 0.05), "{c:?} in {lp:?}");
        }
        let f = check(&o, &cov, 10, 10);
        assert!(f.worst < 0.05 && f.mean < 0.01, "{f:?}");
    }

    #[test]
    fn a_staircase_becomes_a_straight_edge() {
        // A 2:1 staircase (a slope of a half) between a vertical side and a
        // vertical end: its edge one straight line.
        let (w, h) = (24, 14);
        let cov = grid(w, h, |x, y| if (2..12).contains(&y) && x >= 2 && x < (4 + 2 * (y - 2)).min(14) { 1.0 } else { 0.0 });
        let o = outline(&cov, w, h);
        let f = check(&o, &cov, w, h);
        assert!(f.passes(), "{f:?}");
        // The stairs straightened: one segment along the slope, from by
        // its top (x 4) to by its foot (x 14).
        let lp = &o.loops[0];
        let one = (0..lp.len()).any(|i| {
            let (a, b) = (lp[i], lp[(i + 1) % lp.len()]);
            a[0].min(b[0]) < 5.0 && a[0].max(b[0]) > 13.0 && a[1].max(b[1]) < 8.0
        });
        assert!(one, "{lp:?}");
    }

    #[test]
    fn the_field_is_half_on_the_edge() {
        let cov = grid(8, 8, |x, y| if (2..6).contains(&x) && (2..6).contains(&y) { 1.0 } else { 0.0 });
        let o = outline(&cov, 8, 8);
        let k = 8;
        let f = field(&o, 8, 8, k, 2.0);
        let at = |x: f32, y: f32| f[(y * k as f32) as usize * 8 * k + (x * k as f32) as usize];
        assert!(at(4.0, 4.0) > 200);
        assert!(at(0.5, 0.5) < 30);
        let e = at(2.0, 4.0);
        assert!((120..=136).contains(&e), "{e}");
    }
}
