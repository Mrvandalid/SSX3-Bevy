//! The bytes on the wire: little-endian numbers, short strings, and
//! rotations packed as their three smallest components.

use glam::{Quat, Vec3};

/// Why a packet couldn't be read.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum WireError {
    /// It ended before what it says it holds.
    Short,
    /// A value out of its range (a kind, a string's bytes).
    Bad(&'static str),
}

impl std::fmt::Display for WireError {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            WireError::Short => f.write_str("the packet ends early"),
            WireError::Bad(what) => write!(f, "a bad {what}"),
        }
    }
}

impl std::error::Error for WireError {}

/// Appends values to a packet.
#[derive(Default)]
pub struct Writer(pub Vec<u8>);

impl Writer {
    pub fn u8(&mut self, v: u8) {
        self.0.push(v);
    }
    pub fn bool(&mut self, v: bool) {
        self.0.push(u8::from(v));
    }
    pub fn u16(&mut self, v: u16) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    pub fn i16(&mut self, v: i16) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    pub fn u32(&mut self, v: u32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    pub fn i32(&mut self, v: i32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    pub fn u64(&mut self, v: u64) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    pub fn f32(&mut self, v: f32) {
        self.0.extend_from_slice(&v.to_le_bytes());
    }
    pub fn vec3(&mut self, v: Vec3) {
        self.f32(v.x);
        self.f32(v.y);
        self.f32(v.z);
    }
    /// Bytes, their count first (a `u32`).
    pub fn bytes(&mut self, b: &[u8]) {
        self.u32(b.len() as u32);
        self.0.extend_from_slice(b);
    }
    /// A string of at most 255 bytes (longer ones cut at a character).
    pub fn str(&mut self, s: &str) {
        let mut end = s.len().min(255);
        while !s.is_char_boundary(end) {
            end -= 1;
        }
        self.u8(end as u8);
        self.0.extend_from_slice(&s.as_bytes()[..end]);
    }
    /// A unit rotation in 7 bytes: which component is largest, then the
    /// other three in 1/32767ths of 1/√2 (the most they can be), the largest
    /// made positive (`q` and `−q` are the same rotation).
    pub fn quat(&mut self, q: Quat) {
        let q = q.normalize();
        let a = q.to_array();
        let big = (0..4).max_by(|&i, &j| a[i].abs().total_cmp(&a[j].abs())).unwrap_or(3);
        let sign = if a[big] < 0.0 { -1.0 } else { 1.0 };
        self.u8(big as u8);
        for (i, &c) in a.iter().enumerate() {
            if i != big {
                self.i16((c * sign * std::f32::consts::SQRT_2 * 32767.0).round().clamp(-32767.0, 32767.0) as i16);
            }
        }
    }
}

/// Reads values from a packet, in the order a [`Writer`] wrote them.
pub struct Reader<'a> {
    bytes: &'a [u8],
    at: usize,
}

impl<'a> Reader<'a> {
    pub fn new(bytes: &'a [u8]) -> Self {
        Reader { bytes, at: 0 }
    }
    fn take(&mut self, n: usize) -> Result<&'a [u8], WireError> {
        let s = self.bytes.get(self.at..self.at + n).ok_or(WireError::Short)?;
        self.at += n;
        Ok(s)
    }
    /// What is left unread.
    pub fn rest(&self) -> usize {
        self.bytes.len() - self.at
    }
    pub fn u8(&mut self) -> Result<u8, WireError> {
        Ok(self.take(1)?[0])
    }
    pub fn bool(&mut self) -> Result<bool, WireError> {
        Ok(self.u8()? != 0)
    }
    pub fn u16(&mut self) -> Result<u16, WireError> {
        Ok(u16::from_le_bytes(self.take(2)?.try_into().map_err(|_| WireError::Short)?))
    }
    pub fn i16(&mut self) -> Result<i16, WireError> {
        Ok(i16::from_le_bytes(self.take(2)?.try_into().map_err(|_| WireError::Short)?))
    }
    pub fn u32(&mut self) -> Result<u32, WireError> {
        Ok(u32::from_le_bytes(self.take(4)?.try_into().map_err(|_| WireError::Short)?))
    }
    pub fn i32(&mut self) -> Result<i32, WireError> {
        Ok(i32::from_le_bytes(self.take(4)?.try_into().map_err(|_| WireError::Short)?))
    }
    pub fn u64(&mut self) -> Result<u64, WireError> {
        Ok(u64::from_le_bytes(self.take(8)?.try_into().map_err(|_| WireError::Short)?))
    }
    pub fn f32(&mut self) -> Result<f32, WireError> {
        let v = f32::from_le_bytes(self.take(4)?.try_into().map_err(|_| WireError::Short)?);
        if v.is_finite() { Ok(v) } else { Err(WireError::Bad("number")) }
    }
    pub fn vec3(&mut self) -> Result<Vec3, WireError> {
        Ok(Vec3::new(self.f32()?, self.f32()?, self.f32()?))
    }
    pub fn bytes(&mut self) -> Result<Vec<u8>, WireError> {
        let n = self.u32()? as usize;
        Ok(self.take(n)?.to_vec())
    }
    pub fn str(&mut self) -> Result<String, WireError> {
        let n = usize::from(self.u8()?);
        String::from_utf8(self.take(n)?.to_vec()).map_err(|_| WireError::Bad("string"))
    }
    pub fn quat(&mut self) -> Result<Quat, WireError> {
        let big = usize::from(self.u8()?);
        if big > 3 {
            return Err(WireError::Bad("rotation"));
        }
        let mut a = [0.0f32; 4];
        let mut sum = 0.0;
        for (i, c) in a.iter_mut().enumerate() {
            if i != big {
                *c = f32::from(self.i16()?) / (32767.0 * std::f32::consts::SQRT_2);
                sum += *c * *c;
            }
        }
        a[big] = (1.0 - sum).max(0.0).sqrt();
        Ok(Quat::from_array(a).normalize())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rotations_come_back_within_a_thousandth() {
        let qs = [Quat::IDENTITY, Quat::from_rotation_y(2.5), Quat::from_euler(glam::EulerRot::XYZ, 0.3, -1.2, 2.9), -Quat::from_rotation_x(0.7), Quat::from_xyzw(0.5, 0.5, 0.5, 0.5)];
        for q in qs {
            let mut w = Writer::default();
            w.quat(q);
            assert_eq!(w.0.len(), 7);
            let back = Reader::new(&w.0).quat().unwrap();
            // The same rotation, either sign.
            assert!(back.dot(q).abs() > 0.999_999, "{q:?} came back as {back:?}");
        }
    }

    #[test]
    fn numbers_and_strings_round_trip_and_short_packets_fail() {
        let mut w = Writer::default();
        w.u8(7);
        w.u16(0xBEEF);
        w.i32(-5);
        w.u64(1 << 40);
        w.f32(1.5);
        w.str("Zoë");
        w.vec3(Vec3::new(1.0, -2.0, 3.0));
        let mut r = Reader::new(&w.0);
        assert_eq!((r.u8(), r.u16(), r.i32(), r.u64(), r.f32()), (Ok(7), Ok(0xBEEF), Ok(-5), Ok(1 << 40), Ok(1.5)));
        assert_eq!(r.str().unwrap(), "Zoë");
        assert_eq!(r.vec3().unwrap(), Vec3::new(1.0, -2.0, 3.0));
        assert_eq!(r.rest(), 0);
        assert_eq!(r.u8(), Err(WireError::Short));
        // A string cut short of its length.
        assert_eq!(Reader::new(&[5, b'a']).str(), Err(WireError::Short));
    }

    #[test]
    fn a_long_name_is_cut_at_a_character() {
        let mut w = Writer::default();
        w.str(&"é".repeat(200));
        let s = Reader::new(&w.0).str().unwrap();
        assert_eq!(s.chars().count(), 127);
    }
}
