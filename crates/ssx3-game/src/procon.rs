//! The Nintendo Switch Pro Controller over USB, read straight through HID.
//! Bevy's gamepad backend takes its full reports (0x30) for a generic
//! gamepad's and sees random buttons, so the riding controls read it here and
//! skip the Bevy gamepad it also shows up as.
//!
//! Protocol from the community's reverse engineering of the Switch controllers
//! (dekuNukem, `Nintendo_Switch_Reverse_Engineering`): the USB handshake
//! (output report 0x80: 0x02 handshake, 0x03 high speed, 0x04 no timeout),
//! subcommands in output report 0x01 (0x03 0x30: full input reports; 0x30:
//! player lights; 0x10: SPI flash read, for the stick calibration), and the
//! layout of input report 0x30: buttons in bytes 3–5, the left stick as two
//! 12-bit values in bytes 6–8.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use bevy::prelude::*;

pub const VENDOR: u16 = 0x057E;
pub const PRODUCT: u16 = 0x2009;

/// Buttons as `(byte, bit)` in report 0x30; the face buttons by position,
/// like Bevy's (South is B, East is A).
pub mod button {
    pub const SOUTH: (usize, u8) = (3, 0x04);
    pub const WEST: (usize, u8) = (3, 0x01);
    pub const EAST: (usize, u8) = (3, 0x08);
    pub const R: (usize, u8) = (3, 0x40);
    pub const ZR: (usize, u8) = (3, 0x80);
    pub const L: (usize, u8) = (5, 0x40);
    pub const ZL: (usize, u8) = (5, 0x80);
    pub const DOWN: (usize, u8) = (5, 0x01);
    pub const UP: (usize, u8) = (5, 0x02);
    pub const RIGHT: (usize, u8) = (5, 0x04);
    pub const LEFT: (usize, u8) = (5, 0x08);
    /// The right stick pressed in (R3).
    pub const RSTICK: (usize, u8) = (4, 0x04);
    /// The left stick pressed in (L3).
    pub const LSTICK: (usize, u8) = (4, 0x08);
    /// Minus, in Select's place.
    pub const MINUS: (usize, u8) = (4, 0x01);
    /// Plus, in Start's place.
    pub const PLUS: (usize, u8) = (4, 0x02);
}

/// What the game reads of the controller: the buttons and both sticks
/// (`crate::overlay` holds it back while the settings overlay has the pad).
pub type State = ([u8; 3], Vec2, Vec2);

/// The left stick's calibration: centre and reach either side, raw units.
#[derive(Clone, Copy, Debug)]
struct Calibration {
    centre: [f32; 2],
    above: [f32; 2],
    below: [f32; 2],
}

impl Default for Calibration {
    fn default() -> Self {
        Calibration { centre: [2048.0; 2], above: [1600.0; 2], below: [1600.0; 2] }
    }
}

#[derive(Resource)]
pub struct ProCon {
    device: Mutex<hidapi::HidDevice>,
    calibration: Calibration,
    right_calibration: Calibration,
    /// The latest report's button bytes (3–5) and left stick (−1 to 1, up positive).
    buttons: [u8; 3],
    pub left: Vec2,
    /// The right stick, likewise.
    pub right: Vec2,
}

impl ProCon {
    pub fn pressed(&self, (byte, bit): (usize, u8)) -> bool {
        self.buttons[byte - 3] & bit != 0
    }

    pub fn state(&self) -> State {
        (self.buttons, self.left, self.right)
    }

    pub fn set_state(&mut self, (buttons, left, right): State) {
        (self.buttons, self.left, self.right) = (buttons, left, right);
    }

    /// Button `(byte, bit)` shown released.
    pub fn release(&mut self, (byte, bit): (usize, u8)) {
        self.buttons[byte - 3] &= !bit;
    }
}

/// Opens the first Pro Controller, if any, and sets it up.
pub fn connect(mut commands: Commands, args: Res<crate::Args>) {
    if args.no_pad {
        return;
    }
    let device = hidapi::HidApi::new().ok().and_then(|api| api.open(VENDOR, PRODUCT).ok());
    let Some(device) = device else { return };
    // The handshake; harmless if the controller already sends full reports.
    for command in [[0x80, 0x02], [0x80, 0x03], [0x80, 0x02], [0x80, 0x04]] {
        let _ = write(&device, &command);
    }
    let mut counter = 0;
    subcommand(&device, &mut counter, &[0x03, 0x30]);
    subcommand(&device, &mut counter, &[0x30, 0x01]);
    let calibration = read_calibration(&device, &mut counter).unwrap_or_default();
    let right_calibration = read_right_calibration(&device, &mut counter).unwrap_or_default();
    let _ = device.set_blocking_mode(false);
    info!("Switch Pro Controller over USB: left stick calibration {calibration:?}");
    commands.insert_resource(ProCon { device: Mutex::new(device), calibration, right_calibration, buttons: [0; 3], left: Vec2::ZERO, right: Vec2::ZERO });
}

/// Reads every report waiting and keeps the latest; drops the controller if
/// it's gone.
pub fn poll(mut commands: Commands, procon: Option<ResMut<ProCon>>) {
    let Some(mut procon) = procon else { return };
    let mut buf = [0u8; 64];
    let mut latest = None;
    let Ok(device) = procon.device.lock() else { return };
    loop {
        match device.read_timeout(&mut buf, 0) {
            Ok(n) if n >= 12 && buf[0] == 0x30 => latest = Some(buf),
            Ok(0) => break,
            Ok(_) => {}
            Err(e) => {
                warn!("Switch Pro Controller: {e}; disconnected");
                drop(device);
                commands.remove_resource::<ProCon>();
                return;
            }
        }
    }
    drop(device);
    if let Some(b) = latest {
        procon.buttons = [b[3], b[4], b[5]];
        let raw = [f32::from(b[6]) + f32::from(b[7] & 0x0F) * 256.0, f32::from(b[7] >> 4) + f32::from(b[8]) * 16.0];
        let c = procon.calibration;
        let axis = |k: usize| {
            let d = raw[k] - c.centre[k];
            (if d >= 0.0 { d / c.above[k] } else { d / c.below[k] }).clamp(-1.0, 1.0)
        };
        procon.left = Vec2::new(axis(0), axis(1));
        let raw = [f32::from(b[9]) + f32::from(b[10] & 0x0F) * 256.0, f32::from(b[10] >> 4) + f32::from(b[11]) * 16.0];
        let c = procon.right_calibration;
        let axis = |k: usize| {
            let d = raw[k] - c.centre[k];
            (if d >= 0.0 { d / c.above[k] } else { d / c.below[k] }).clamp(-1.0, 1.0)
        };
        procon.right = Vec2::new(axis(0), axis(1));
    }
}

/// Output reports are 64 bytes on USB.
fn write(device: &hidapi::HidDevice, bytes: &[u8]) -> hidapi::HidResult<usize> {
    let mut out = [0u8; 64];
    out[..bytes.len()].copy_from_slice(bytes);
    device.write(&out)
}

/// Sends a subcommand (with neutral rumble) and returns its reply's payload
/// (report 0x21 from byte 14: the subcommand id, then its data).
fn subcommand(device: &hidapi::HidDevice, counter: &mut u8, cmd: &[u8]) -> Option<Vec<u8>> {
    let mut out = vec![0x01, *counter & 0x0F, 0x00, 0x01, 0x40, 0x40, 0x00, 0x01, 0x40, 0x40];
    out.extend_from_slice(cmd);
    *counter = counter.wrapping_add(1);
    write(device, &out).ok()?;
    let end = Instant::now() + Duration::from_millis(300);
    let mut b = [0u8; 64];
    while Instant::now() < end {
        if let Ok(n) = device.read_timeout(&mut b, 10)
            && n > 15
            && b[0] == 0x21
            && b[14] == cmd[0]
        {
            return Some(b[14..n].to_vec());
        }
    }
    None
}

/// The factory calibration of the left stick (SPI 0x603D, 9 bytes: reach
/// above centre, centre, reach below, each two 12-bit values), or the user's
/// (0x8010: magic 0xB2 0xA1, then the same 9 bytes) if one was saved.
/// The right stick's calibration: the user's at 0x801B, else the factory's
/// at 0x6046, ordered centre, below, above (the left's order differs).
fn read_right_calibration(device: &hidapi::HidDevice, counter: &mut u8) -> Option<Calibration> {
    let mut spi = |addr: u32, len: u8| -> Option<Vec<u8>> {
        let a = addr.to_le_bytes();
        let reply = subcommand(device, counter, &[0x10, a[0], a[1], a[2], a[3], len])?;
        (reply.len() >= 6 + len as usize && reply[1..5] == a).then(|| reply[6..6 + len as usize].to_vec())
    };
    let user = spi(0x801B, 11).filter(|d| d[0] == 0xB2 && d[1] == 0xA1).map(|d| d[2..].to_vec());
    let d = user.or_else(|| spi(0x6046, 9))?;
    let pair = |i: usize| [f32::from(d[i]) + f32::from(d[i + 1] & 0x0F) * 256.0, f32::from(d[i + 1] >> 4) + f32::from(d[i + 2]) * 16.0];
    let reach = |i: usize| pair(i).map(|v| v.min(1600.0));
    let c = Calibration { centre: pair(0), below: reach(3), above: reach(6) };
    let ok = c.centre.iter().all(|&v| (1000.0..=3100.0).contains(&v)) && c.above.iter().chain(&c.below).all(|&v| (400.0..=2100.0).contains(&v));
    ok.then_some(c)
}

fn read_calibration(device: &hidapi::HidDevice, counter: &mut u8) -> Option<Calibration> {
    let mut spi = |addr: u32, len: u8| -> Option<Vec<u8>> {
        let a = addr.to_le_bytes();
        let reply = subcommand(device, counter, &[0x10, a[0], a[1], a[2], a[3], len])?;
        // Reply: 0x10, the address (4), the length, then the data.
        (reply.len() >= 6 + len as usize && reply[1..5] == a).then(|| reply[6..6 + len as usize].to_vec())
    };
    let user = spi(0x8010, 11).filter(|d| d[0] == 0xB2 && d[1] == 0xA1).map(|d| d[2..].to_vec());
    let d = user.or_else(|| spi(0x603D, 9))?;
    let pair = |i: usize| [f32::from(d[i]) + f32::from(d[i + 1] & 0x0F) * 256.0, f32::from(d[i + 1] >> 4) + f32::from(d[i + 2]) * 16.0];
    // A reach past 1,600 (a third-party pad stored 2,032, the whole range)
    // would keep the stick from reaching full deflection: saturate early instead.
    let reach = |i: usize| pair(i).map(|v| v.min(1600.0));
    let c = Calibration { above: reach(0), centre: pair(3), below: reach(6) };
    // Third-party pads may store placeholders: keep only plausible values.
    let ok = c.centre.iter().all(|&v| (1000.0..=3100.0).contains(&v)) && c.above.iter().chain(&c.below).all(|&v| (400.0..=2100.0).contains(&v));
    ok.then_some(c)
}
