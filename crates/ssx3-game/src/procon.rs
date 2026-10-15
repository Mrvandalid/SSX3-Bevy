//! The Nintendo Switch Pro Controller over USB, read through HID and fed to
//! Bevy as an ordinary gamepad.
//!
//! Bevy's gamepad backend (gilrs) sees the controller on Windows with a zero
//! UUID, finds no mapping and takes its full reports (0x30) for a generic
//! gamepad's: random buttons. So this module opens the controller itself,
//! decodes its reports (with the sticks' calibration) and announces it to
//! Bevy's gamepad system as a gamepad entity of its own ([`ProPad`]): a
//! `GamepadConnectionEvent` with its name and ids, then a
//! `RawGamepadButtonChangedEvent` / `RawGamepadAxisChangedEvent` for each
//! button or axis that changed, and a disconnection when it's unplugged.
//! Everything else (the race, the front end, the settings overlay) reads it
//! as it reads any `Gamepad`. gilrs's garbled copy of the same device (same
//! vendor and product ids) loses its `Gamepad` while ours is open
//! ([`HiddenPad`]), so nothing reads it; its connection, after an unplug,
//! is what tries the HID device again.
//!
//! The buttons by position, Bevy's standard layout (SSX's Cross is the
//! bottom face button):
//!
//! | Pro Controller | Bevy            | PS2      |
//! |----------------|-----------------|----------|
//! | B (bottom)     | `South`         | Cross    |
//! | A (right)      | `East`          | Circle   |
//! | Y (left)       | `West`          | Square   |
//! | X (top)        | `North`         | Triangle |
//! | L / ZL         | `LeftTrigger` / `LeftTrigger2`   | L1 / L2 |
//! | R / ZR         | `RightTrigger` / `RightTrigger2` | R1 / R2 |
//! | −  / +         | `Select` / `Start` | Select / Start |
//! | L3 / R3 (sticks in) | `LeftThumb` / `RightThumb` | L3 / R3 |
//! | Home           | `Mode`          | —        |
//! | the D-pad      | `DPadUp`…       | the D-pad |
//!
//! Capture isn't passed on. The sticks are −1 to 1, up positive, from the
//! calibration; the gamepad's [`GamepadSettings`] pass them through unfiltered
//! (no deadzone, no change threshold), so the riding code's own deadzone sees
//! the values this reader computed. Being decoded here, the pad is trusted
//! from the start (`crate::ride`'s wait for a pad to come to rest is for
//! backends that may report phantom presses).
//!
//! Protocol from the community's reverse engineering of the Switch controllers
//! (dekuNukem, `Nintendo_Switch_Reverse_Engineering`): the USB handshake
//! (output report 0x80: 0x02 handshake, 0x03 high speed, 0x04 no timeout),
//! subcommands in output report 0x01 (0x03 0x30: full input reports; 0x30:
//! player lights; 0x10: SPI flash read, for the stick calibration), and the
//! layout of input report 0x30: buttons in bytes 3–5, the left stick as two
//! 12-bit values in bytes 6–8, the right in bytes 9–11.

use std::sync::Mutex;
use std::time::{Duration, Instant};

use bevy::input::InputSystems;
use bevy::input::gamepad::{AxisSettings, GamepadConnection, GamepadConnectionEvent, RawGamepadAxisChangedEvent, RawGamepadButtonChangedEvent, RawGamepadEvent};
use bevy::prelude::*;

pub const VENDOR: u16 = 0x057E;
pub const PRODUCT: u16 = 0x2009;

/// Report 0x30's buttons as `(byte, bit)`, and the standard button each is.
const BUTTONS: [((usize, u8), GamepadButton); 17] = [
    ((3, 0x01), GamepadButton::West),
    ((3, 0x02), GamepadButton::North),
    ((3, 0x04), GamepadButton::South),
    ((3, 0x08), GamepadButton::East),
    ((3, 0x40), GamepadButton::RightTrigger),
    ((3, 0x80), GamepadButton::RightTrigger2),
    ((4, 0x01), GamepadButton::Select),
    ((4, 0x02), GamepadButton::Start),
    ((4, 0x04), GamepadButton::RightThumb),
    ((4, 0x08), GamepadButton::LeftThumb),
    ((4, 0x10), GamepadButton::Mode),
    ((5, 0x01), GamepadButton::DPadDown),
    ((5, 0x02), GamepadButton::DPadUp),
    ((5, 0x04), GamepadButton::DPadRight),
    ((5, 0x08), GamepadButton::DPadLeft),
    ((5, 0x40), GamepadButton::LeftTrigger),
    ((5, 0x80), GamepadButton::LeftTrigger2),
];

/// The bridge's gamepad entity.
#[derive(Component)]
pub struct ProPad;

/// gilrs's garbled copy of the Pro Controller, its `Gamepad` taken away.
#[derive(Component)]
pub struct HiddenPad;

/// A stick's calibration: centre and reach either side, raw units.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Calibration {
    centre: [f32; 2],
    above: [f32; 2],
    below: [f32; 2],
}

impl Default for Calibration {
    fn default() -> Self {
        Calibration { centre: [2048.0; 2], above: [1600.0; 2], below: [1600.0; 2] }
    }
}

/// What a report gives: the button bytes (3–5) and both sticks (−1 to 1,
/// up positive).
#[derive(Clone, Copy, Debug, Default, PartialEq)]
pub struct Report {
    buttons: [u8; 3],
    left: Vec2,
    right: Vec2,
}

impl Report {
    fn held(&self, (byte, bit): (usize, u8)) -> bool {
        self.buttons[byte - 3] & bit != 0
    }
}

/// Report 0x30 (at least 12 bytes) decoded with the sticks' calibrations.
pub fn decode(b: &[u8], [left, right]: &[Calibration; 2]) -> Report {
    let stick = |i: usize, c: &Calibration| {
        let raw = [f32::from(b[i]) + f32::from(b[i + 1] & 0x0F) * 256.0, f32::from(b[i + 1] >> 4) + f32::from(b[i + 2]) * 16.0];
        let axis = |k: usize| {
            let d = raw[k] - c.centre[k];
            (if d >= 0.0 { d / c.above[k] } else { d / c.below[k] }).clamp(-1.0, 1.0)
        };
        Vec2::new(axis(0), axis(1))
    };
    Report { buttons: [b[3], b[4], b[5]], left: stick(6, left), right: stick(9, right) }
}

/// The open controller.
struct Device {
    hid: Mutex<hidapi::HidDevice>,
    calibration: [Calibration; 2],
}

#[derive(Resource, Default)]
pub struct ProCon {
    device: Option<Device>,
    /// The state last sent to Bevy (`None`: send everything).
    last: Option<Report>,
    /// Tries at opening the HID device since gilrs saw a Pro Controller, and
    /// the time of the last.
    tries: u8,
    tried_at: f32,
}

pub struct ProConPlugin;

impl Plugin for ProConPlugin {
    fn build(&self, app: &mut App) {
        app.init_resource::<ProCon>()
            .add_systems(Startup, connect)
            .add_systems(PreUpdate, poll.before(InputSystems))
            .add_systems(PreUpdate, hide_copy.after(InputSystems).before(crate::ui::overlay::InputGate));
    }
}

/// The settings that pass the sticks on as decoded: no deadzone, every change.
fn settings() -> GamepadSettings {
    GamepadSettings { default_axis_settings: AxisSettings::new(-1.0, 0.0, 0.0, 1.0, 0.0).expect("valid axis settings"), ..default() }
}

/// Opens the first Pro Controller, if any, and announces it.
fn connect(mut commands: Commands, args: Res<crate::Args>, mut procon: ResMut<ProCon>, pads: Query<Entity, With<ProPad>>, mut raw: MessageWriter<RawGamepadEvent>, mut connections: MessageWriter<GamepadConnectionEvent>) {
    if !args.no_pad {
        announce(&mut commands, &mut procon, &pads, &mut raw, &mut connections);
    }
}

/// Opens the HID device and announces the gamepad, on the entity it had
/// before if it's still there.
fn announce(commands: &mut Commands, procon: &mut ProCon, pads: &Query<Entity, With<ProPad>>, raw: &mut MessageWriter<RawGamepadEvent>, connections: &mut MessageWriter<GamepadConnectionEvent>) {
    let Some(device) = open() else { return };
    procon.device = Some(device);
    procon.last = None;
    let entity = pads.iter().next().unwrap_or_else(|| commands.spawn((ProPad, settings())).id());
    let event = GamepadConnectionEvent::new(entity, GamepadConnection::Connected { name: "Nintendo Switch Pro Controller (USB HID)".into(), vendor_id: Some(VENDOR), product_id: Some(PRODUCT) });
    raw.write(event.clone().into());
    connections.write(event);
}

fn open() -> Option<Device> {
    let device = hidapi::HidApi::new().ok()?.open(VENDOR, PRODUCT).ok()?;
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
    Some(Device { hid: Mutex::new(device), calibration: [calibration, right_calibration] })
}

/// The changes from `last` to `now` as Bevy's raw gamepad events.
fn changes(entity: Entity, last: Option<&Report>, now: &Report) -> (Vec<RawGamepadButtonChangedEvent>, Vec<RawGamepadAxisChangedEvent>) {
    let buttons = BUTTONS
        .iter()
        .filter(|((_, bit), _)| *bit != 0)
        .filter(|(b, _)| last.is_none_or(|l| l.held(*b) != now.held(*b)))
        .map(|&(b, button)| RawGamepadButtonChangedEvent::new(entity, button, f32::from(u8::from(now.held(b)))))
        .collect();
    let axes = [
        (GamepadAxis::LeftStickX, now.left.x, last.map(|l| l.left.x)),
        (GamepadAxis::LeftStickY, now.left.y, last.map(|l| l.left.y)),
        (GamepadAxis::RightStickX, now.right.x, last.map(|l| l.right.x)),
        (GamepadAxis::RightStickY, now.right.y, last.map(|l| l.right.y)),
    ]
    .into_iter()
    .filter(|(_, v, l)| *l != Some(*v))
    .map(|(axis, v, _)| RawGamepadAxisChangedEvent::new(entity, axis, v))
    .collect();
    (buttons, axes)
}

/// Reads every report waiting and sends Bevy what changed; announces the
/// controller gone if it is, and tries it again when gilrs sees one plugged
/// in.
#[allow(clippy::too_many_arguments)]
fn poll(
    mut commands: Commands,
    mut procon: ResMut<ProCon>,
    args: Res<crate::Args>,
    time: Res<Time<Real>>,
    ours: Query<Entity, With<ProPad>>,
    others: Query<&Gamepad, Without<ProPad>>,
    mut raw: MessageWriter<RawGamepadEvent>,
    mut connections: MessageWriter<GamepadConnectionEvent>,
    mut button_events: MessageWriter<RawGamepadButtonChangedEvent>,
    mut axis_events: MessageWriter<RawGamepadAxisChangedEvent>,
) {
    let Some(device) = &procon.device else {
        // gilrs shows a Pro Controller: try its HID device, every 2 s, 5 times.
        let seen = others.iter().any(|p| p.vendor_id() == Some(VENDOR) && p.product_id() == Some(PRODUCT));
        if !seen {
            procon.tries = 0;
        } else if !args.no_pad && procon.tries < 5 && time.elapsed_secs() - procon.tried_at >= 2.0 {
            procon.tries += 1;
            procon.tried_at = time.elapsed_secs();
            announce(&mut commands, &mut procon, &ours, &mut raw, &mut connections);
        }
        return;
    };
    let mut buf = [0u8; 64];
    let mut latest = None;
    let mut gone = false;
    if let Ok(hid) = device.hid.lock() {
        loop {
            match hid.read_timeout(&mut buf, 0) {
                Ok(n) if n >= 12 && buf[0] == 0x30 => latest = Some(buf),
                Ok(0) => break,
                Ok(_) => {}
                Err(e) => {
                    warn!("Switch Pro Controller: {e}; disconnected");
                    gone = true;
                    break;
                }
            }
        }
    }
    let Some(entity) = ours.iter().next() else { return };
    if gone {
        procon.device = None;
        procon.last = None;
        procon.tries = 0;
        let event = GamepadConnectionEvent::new(entity, GamepadConnection::Disconnected);
        raw.write(event.clone().into());
        connections.write(event);
        return;
    }
    let Some(b) = latest else { return };
    let now = decode(&b, &device.calibration);
    let (buttons, axes) = changes(entity, procon.last.as_ref(), &now);
    procon.last = Some(now);
    for e in buttons {
        raw.write(e.into());
        button_events.write(e);
    }
    for e in axes {
        raw.write(e.into());
        axis_events.write(e);
    }
}

/// gilrs's copy of the controller, while ours is open: its `Gamepad` taken
/// away, so nothing reads it.
fn hide_copy(mut commands: Commands, procon: Res<ProCon>, pads: Query<(Entity, &Gamepad), Without<ProPad>>) {
    if procon.device.is_none() {
        return;
    }
    for (e, pad) in &pads {
        if pad.vendor_id() == Some(VENDOR) && pad.product_id() == Some(PRODUCT) {
            info!("gamepad {e}: the Switch Pro Controller as gilrs sees it, hidden (read through HID)");
            commands.entity(e).remove::<Gamepad>().insert(HiddenPad);
        }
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

/// The factory calibration of the left stick (SPI 0x603D, 9 bytes: reach
/// above centre, centre, reach below, each two 12-bit values), or the user's
/// (0x8010: magic 0xB2 0xA1, then the same 9 bytes) if one was saved.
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

#[cfg(test)]
mod tests {
    use super::*;
    use bevy::input::InputPlugin;

    /// The direct reader's decoding before the bridge: a stick's value.
    fn old_stick(b: &[u8], i: usize, c: &Calibration) -> Vec2 {
        let raw = [f32::from(b[i]) + f32::from(b[i + 1] & 0x0F) * 256.0, f32::from(b[i + 1] >> 4) + f32::from(b[i + 2]) * 16.0];
        let axis = |k: usize| {
            let d = raw[k] - c.centre[k];
            (if d >= 0.0 { d / c.above[k] } else { d / c.below[k] }).clamp(-1.0, 1.0)
        };
        Vec2::new(axis(0), axis(1))
    }

    /// The buttons the riding code, the front end and the overlay read of
    /// the direct reader, as `(byte, bit)`, and the standard button each
    /// now reads in its place.
    const OLD: [((usize, u8), GamepadButton); 16] = [
        ((3, 0x04), GamepadButton::South),         // jump, Cross
        ((3, 0x01), GamepadButton::West),          // boost, Square
        ((3, 0x08), GamepadButton::East),          // plant, Circle
        ((3, 0x02), GamepadButton::North),         // Triangle
        ((3, 0x40), GamepadButton::RightTrigger),  // R1
        ((3, 0x80), GamepadButton::RightTrigger2), // R2
        ((5, 0x40), GamepadButton::LeftTrigger),   // L1
        ((5, 0x80), GamepadButton::LeftTrigger2),  // L2
        ((5, 0x01), GamepadButton::DPadDown),
        ((5, 0x02), GamepadButton::DPadUp),
        ((5, 0x04), GamepadButton::DPadRight),
        ((5, 0x08), GamepadButton::DPadLeft),
        ((4, 0x04), GamepadButton::RightThumb), // R3, the ollie
        ((4, 0x08), GamepadButton::LeftThumb),  // L3, the overlay's combo
        ((4, 0x01), GamepadButton::Select),     // Minus, the overlay's combo
        ((4, 0x02), GamepadButton::Start),      // Plus
    ];

    fn report(buttons: [u8; 3], left: [u16; 2], right: [u16; 2]) -> [u8; 12] {
        let pack = |[x, y]: [u16; 2]| [(x & 0xFF) as u8, ((x >> 8) & 0x0F) as u8 | ((y & 0x0F) << 4) as u8, (y >> 4) as u8];
        let (l, r) = (pack(left), pack(right));
        [0x30, 0, 0x91, buttons[0], buttons[1], buttons[2], l[0], l[1], l[2], r[0], r[1], r[2]]
    }

    /// Reports decoded and passed through Bevy's gamepad system give the
    /// buttons and stick values the direct reader gave the game.
    #[test]
    fn reports_reach_bevy_as_the_direct_reader_read_them() {
        let cal = [Calibration { centre: [2010.0, 2095.0], above: [1480.0, 1530.0], below: [1390.0, 1600.0] }, Calibration::default()];
        let buttons = [0x01 | 0x02 | 0x08 | 0x80, 0x04 | 0x02, 0x01 | 0x04 | 0x08 | 0x40];
        let reports = [
            report([0, 0, 0], [2010, 2095], [2048, 2048]),
            report([0x04 | 0x40, 0x08 | 0x01, 0x02 | 0x80], [3400, 700], [100, 4000]),
            report(buttons, [2100, 2050], [2049, 2047]),
            // A change far below Bevy's default threshold still arrives.
            report(buttons, [2101, 2050], [2049, 2047]),
            report([0, 0, 0], [2010, 2095], [2048, 2048]),
        ];
        let mut app = App::new();
        app.add_plugins(InputPlugin);
        let pad = app.world_mut().spawn((ProPad, settings())).id();
        let event = GamepadConnectionEvent::new(pad, GamepadConnection::Connected { name: "test".into(), vendor_id: Some(VENDOR), product_id: Some(PRODUCT) });
        app.world_mut().write_message(RawGamepadEvent::from(event.clone()));
        app.world_mut().write_message(event);
        app.update();
        let mut last = None;
        for b in reports {
            let now = decode(&b, &cal);
            let (buttons, axes) = changes(pad, last.as_ref(), &now);
            last = Some(now);
            for e in buttons {
                app.world_mut().write_message(RawGamepadEvent::from(e));
            }
            for e in axes {
                app.world_mut().write_message(RawGamepadEvent::from(e));
            }
            app.update();
            let g = app.world().get::<Gamepad>(pad).expect("connected");
            for ((byte, bit), button) in OLD {
                assert_eq!(g.pressed(button), b[byte] & bit != 0, "{button:?} in {b:02X?}");
                assert_eq!(g.get(button), Some(f32::from(u8::from(b[byte] & bit != 0))), "{button:?}'s value");
            }
            assert_eq!(g.left_stick(), old_stick(&b, 6, &cal[0]));
            assert_eq!(g.right_stick(), old_stick(&b, 9, &cal[1]));
        }
    }
}
