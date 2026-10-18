//! The little SVG the port's button glyphs are drawn in
//! (`assets/crisp-ui/*.svg`): an `<svg>` with a `viewBox`, then `<rect>`
//! (`rx` too), `<circle>`, `<ellipse>`, `<polygon>`, `<polyline>`,
//! `<line>` and `<path>` (`M L H V C Q Z`, absolute or relative) with
//! `fill` (`#rgb`, `#rrggbb`, `none`), `fill-opacity`, `stroke`,
//! `stroke-width`, `stroke-linecap`, `stroke-linejoin` and `opacity`, in
//! order, later over earlier. Anything else is an error: the files are ours.

use lyon_tessellation::math::{Box2D, point, vector};
use lyon_tessellation::path::builder::BorderRadii;
use lyon_tessellation::path::{Path, Winding};
use lyon_tessellation::{BuffersBuilder, FillOptions, FillRule, FillTessellator, FillVertex, LineCap, LineJoin, StrokeOptions, StrokeTessellator, StrokeVertex, VertexBuffers};

use super::trace::{Shape, Vert};

/// An SVG of ours tessellated: its shape over 0..1 of its view box, and
/// the box's width over its height.
pub fn parse(text: &str) -> Result<(Shape, f32), String> {
    let mut view: Option<[f32; 4]> = None;
    let mut shape = Shape::default();
    let mut rest = text;
    while let Some(open) = rest.find('<') {
        rest = &rest[open + 1..];
        let close = rest.find('>').ok_or("an unclosed tag")?;
        let tag = rest[..close].trim_end_matches('/').trim();
        rest = &rest[close + 1..];
        if tag.starts_with('?') || tag.starts_with('!') || tag.starts_with('/') {
            continue;
        }
        let (name, attrs) = tag.split_once(char::is_whitespace).unwrap_or((tag, ""));
        let attrs = attributes(attrs)?;
        let get = |k: &str| attrs.iter().find(|(a, _)| a == k).map(|(_, v)| v.as_str());
        let num = |k: &str| -> Result<f32, String> { get(k).unwrap_or("0").trim_end_matches("px").parse::<f32>().map_err(|e| format!("{k}: {e}")) };
        if name == "svg" {
            let v = numbers(get("viewBox").ok_or("no viewBox")?)?;
            if v.len() != 4 || v[2] <= 0.0 || v[3] <= 0.0 {
                return Err("a bad viewBox".into());
            }
            view = Some([v[0], v[1], v[2], v[3]]);
            continue;
        }
        if name == "g" || name == "title" || name == "desc" {
            continue;
        }
        let mut b = Path::builder();
        match name {
            "rect" => {
                let (x, y, w, h, rx) = (num("x")?, num("y")?, num("width")?, num("height")?, num("rx")?);
                let r = Box2D::new(point(x, y), point(x + w, y + h));
                if rx > 0.0 { b.add_rounded_rectangle(&r, &BorderRadii::new(rx), Winding::Positive) } else { b.add_rectangle(&r, Winding::Positive) }
            }
            "circle" => b.add_circle(point(num("cx")?, num("cy")?), num("r")?, Winding::Positive),
            "ellipse" => b.add_ellipse(point(num("cx")?, num("cy")?), vector(num("rx")?, num("ry")?), lyon_tessellation::math::Angle::zero(), Winding::Positive),
            "line" => {
                b.begin(point(num("x1")?, num("y1")?));
                b.line_to(point(num("x2")?, num("y2")?));
                b.end(false);
            }
            "polygon" | "polyline" => {
                let v = numbers(get("points").ok_or("no points")?)?;
                let mut pts = v.chunks_exact(2).map(|p| point(p[0], p[1]));
                let first = pts.next().ok_or("no points")?;
                b.begin(first);
                pts.for_each(|p| {
                    b.line_to(p);
                });
                b.end(name == "polygon");
            }
            "path" => path_data(get("d").ok_or("no d")?, &mut b)?,
            other => return Err(format!("<{other}> isn't drawn")),
        }
        let path = b.build();
        let opacity = get("opacity").map_or(Ok(1.0), |v| v.parse::<f32>().map_err(|e| e.to_string()))?;
        let fill = match get("fill") {
            None => Some([0, 0, 0, 255]),
            Some(c) => colour(c)?,
        };
        if let Some(mut c) = fill {
            let a = get("fill-opacity").map_or(Ok(1.0), |v| v.parse::<f32>().map_err(|e| e.to_string()))? * opacity;
            c[3] = (f32::from(c[3]) * a).round() as u8;
            let mut geom: VertexBuffers<[f32; 2], u32> = VertexBuffers::new();
            let options = FillOptions::tolerance(0.01).with_fill_rule(if get("fill-rule") == Some("evenodd") { FillRule::EvenOdd } else { FillRule::NonZero });
            FillTessellator::new().tessellate_path(&path, &options, &mut BuffersBuilder::new(&mut geom, |v: FillVertex| v.position().to_array())).map_err(|e| format!("{e:?}"))?;
            shape.verts.extend(geom.indices.iter().map(|&i| Vert { pos: geom.vertices[i as usize], rgba: c }));
        }
        if let Some(c) = get("stroke").map(colour).transpose()?.flatten() {
            let mut c = c;
            c[3] = (f32::from(c[3]) * opacity).round() as u8;
            let cap = match get("stroke-linecap") {
                Some("round") => LineCap::Round,
                Some("square") => LineCap::Square,
                _ => LineCap::Butt,
            };
            let join = match get("stroke-linejoin") {
                Some("round") => LineJoin::Round,
                Some("bevel") => LineJoin::Bevel,
                _ => LineJoin::Miter,
            };
            let width = if get("stroke-width").is_some() { num("stroke-width")? } else { 1.0 };
            let options = StrokeOptions::tolerance(0.01).with_line_width(width).with_line_cap(cap).with_line_join(join);
            let mut geom: VertexBuffers<[f32; 2], u32> = VertexBuffers::new();
            StrokeTessellator::new().tessellate_path(&path, &options, &mut BuffersBuilder::new(&mut geom, |v: StrokeVertex| v.position().to_array())).map_err(|e| format!("{e:?}"))?;
            shape.verts.extend(geom.indices.iter().map(|&i| Vert { pos: geom.vertices[i as usize], rgba: c }));
        }
    }
    let [x, y, w, h] = view.ok_or("no <svg>")?;
    for v in &mut shape.verts {
        v.pos = [(v.pos[0] - x) / w, (v.pos[1] - y) / h];
    }
    Ok((shape, w / h))
}

fn attributes(s: &str) -> Result<Vec<(String, String)>, String> {
    let mut out = Vec::new();
    let mut rest = s.trim();
    while !rest.is_empty() {
        let eq = rest.find('=').ok_or_else(|| format!("an attribute without a value: {rest}"))?;
        let name = rest[..eq].trim().to_string();
        let after = rest[eq + 1..].trim_start();
        let q = after.chars().next().ok_or("no value")?;
        if q != '"' && q != '\'' {
            return Err(format!("{name}: an unquoted value"));
        }
        let end = after[1..].find(q).ok_or("an unclosed value")?;
        out.push((name, after[1..1 + end].to_string()));
        rest = after[end + 2..].trim_start();
    }
    Ok(out)
}

fn numbers(s: &str) -> Result<Vec<f32>, String> {
    s.split(|c: char| c == ',' || c.is_whitespace()).filter(|t| !t.is_empty()).map(|t| t.parse::<f32>().map_err(|e| format!("{t}: {e}"))).collect()
}

/// `#rgb`, `#rrggbb`, `white`, `black` or `none`.
fn colour(s: &str) -> Result<Option<[u8; 4]>, String> {
    let s = s.trim();
    let hex = |t: &str| u8::from_str_radix(t, 16).map_err(|e| format!("{s}: {e}"));
    match s {
        "none" => Ok(None),
        "white" => Ok(Some([255, 255, 255, 255])),
        "black" => Ok(Some([0, 0, 0, 255])),
        _ if s.len() == 7 && s.starts_with('#') => Ok(Some([hex(&s[1..3])?, hex(&s[3..5])?, hex(&s[5..7])?, 255])),
        _ if s.len() == 4 && s.starts_with('#') => {
            let d = |i: usize| hex(&s[i..i + 1]).map(|v| v * 17);
            Ok(Some([d(1)?, d(2)?, d(3)?, 255]))
        }
        _ => Err(format!("{s}: not a colour this reads")),
    }
}

/// A path's `d`: `M L H V C Q Z`, upper case absolute, lower relative.
fn path_data(d: &str, b: &mut lyon_tessellation::path::path::Builder) -> Result<(), String> {
    // Tokens: commands and numbers.
    let mut tokens = Vec::new();
    let mut num = String::new();
    let flush = |num: &mut String, tokens: &mut Vec<Result<f32, char>>| -> Result<(), String> {
        if !num.is_empty() {
            tokens.push(Ok(num.parse::<f32>().map_err(|e| format!("{num}: {e}"))?));
            num.clear();
        }
        Ok(())
    };
    for c in d.chars() {
        if c.is_ascii_alphabetic() && c != 'e' {
            flush(&mut num, &mut tokens)?;
            tokens.push(Err(c));
        } else if c == ',' || c.is_whitespace() {
            flush(&mut num, &mut tokens)?;
        } else if c == '-' && !num.is_empty() && !num.ends_with('e') {
            flush(&mut num, &mut tokens)?;
            num.push(c);
        } else {
            num.push(c);
        }
    }
    flush(&mut num, &mut tokens)?;
    let (mut at, mut start, mut open) = (point(0.0, 0.0), point(0.0, 0.0), false);
    let mut i = 0;
    let mut cmd = ' ';
    while i < tokens.len() {
        if let Err(c) = tokens[i] {
            cmd = c;
            i += 1;
        }
        let mut take = |n: usize| -> Result<Vec<f32>, String> {
            let v: Vec<f32> = tokens.get(i..i + n).ok_or("too few numbers")?.iter().map(|t| t.map_err(|c| format!("{c} where a number goes"))).collect::<Result<_, _>>()?;
            i += n;
            Ok(v)
        };
        let rel = cmd.is_ascii_lowercase();
        let base = if rel { at } else { point(0.0, 0.0) };
        let p = |x: f32, y: f32| point(base.x + x, base.y + y);
        match cmd.to_ascii_uppercase() {
            'M' => {
                let v = take(2)?;
                if open {
                    b.end(false);
                }
                at = p(v[0], v[1]);
                start = at;
                b.begin(at);
                open = true;
                // Further pairs are lines.
                cmd = if rel { 'l' } else { 'L' };
            }
            'L' => {
                let v = take(2)?;
                at = p(v[0], v[1]);
                b.line_to(at);
            }
            'H' => {
                let v = take(1)?;
                at = point(if rel { at.x + v[0] } else { v[0] }, at.y);
                b.line_to(at);
            }
            'V' => {
                let v = take(1)?;
                at = point(at.x, if rel { at.y + v[0] } else { v[0] });
                b.line_to(at);
            }
            'C' => {
                let v = take(6)?;
                let (c1, c2, to) = (p(v[0], v[1]), p(v[2], v[3]), p(v[4], v[5]));
                b.cubic_bezier_to(c1, c2, to);
                at = to;
            }
            'Q' => {
                let v = take(4)?;
                let (c, to) = (p(v[0], v[1]), p(v[2], v[3]));
                b.quadratic_bezier_to(c, to);
                at = to;
            }
            'Z' => {
                if open {
                    b.end(true);
                    open = false;
                }
                at = start;
            }
            other => return Err(format!("path command {other} isn't read")),
        }
    }
    if open {
        b.end(false);
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_square_fills_its_box() {
        let (s, aspect) = parse(r##"<svg viewBox="0 0 10 10"><rect x="0" y="0" width="10" height="10" fill="#f00"/></svg>"##).unwrap();
        assert_eq!(aspect, 1.0);
        assert_eq!(s.verts.len(), 6);
        assert!(s.verts.iter().all(|v| v.rgba == [255, 0, 0, 255]));
    }

    #[test]
    fn paths_relative_and_absolute_agree() {
        let a = parse(r#"<svg viewBox="0 0 10 10"><path d="M1 1 L9 1 L9 9 Z" fill="white"/></svg>"#).unwrap();
        let b = parse(r#"<svg viewBox="0 0 10 10"><path d="m1 1 8 0 0 8z" fill="white"/></svg>"#).unwrap();
        assert_eq!(a, b);
    }

    #[test]
    fn what_isnt_read_is_an_error() {
        assert!(parse(r#"<svg viewBox="0 0 1 1"><text>x</text></svg>"#).is_err());
        assert!(parse(r#"<svg viewBox="0 0 1 1"><path d="M0 0 A1 1 0 0 0 1 1"/></svg>"#).is_err());
    }
}
