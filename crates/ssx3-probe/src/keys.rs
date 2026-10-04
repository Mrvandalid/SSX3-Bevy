//! Simulated key presses for PCSX2 (Windows only), for scripted experiments
//! with the `SSX3-Keyboard` input profile. Every event first checks that the
//! foreground window is PCSX2 running SSX 3, so no keystroke lands elsewhere.

#[cfg(windows)]
mod win {
    use std::ffi::c_void;

    #[repr(C)]
    #[derive(Clone, Copy)]
    struct KeybdInput {
        vk: u16,
        scan: u16,
        flags: u32,
        time: u32,
        extra: usize,
    }

    /// `INPUT` with the keyboard member of its union; padded to the union's
    /// size (the mouse member, 32 bytes on 64-bit).
    #[repr(C)]
    struct Input {
        kind: u32,
        ki: KeybdInput,
        _pad: [u8; 8],
    }

    const INPUT_KEYBOARD: u32 = 1;
    const KEYEVENTF_KEYUP: u32 = 2;
    const KEYEVENTF_SCANCODE: u32 = 8;
    const KEYEVENTF_EXTENDEDKEY: u32 = 1;
    const MAPVK_VK_TO_VSC: u32 = 0;

    #[link(name = "user32")]
    unsafe extern "system" {
        fn SendInput(count: u32, inputs: *const Input, size: i32) -> u32;
        fn MapVirtualKeyW(code: u32, map: u32) -> u32;
        fn GetForegroundWindow() -> *mut c_void;
        fn GetWindowTextW(hwnd: *mut c_void, text: *mut u16, max: i32) -> i32;
        fn FindWindowW(class: *const u16, title: *const u16) -> *mut c_void;
        fn SetForegroundWindow(hwnd: *mut c_void) -> i32;
    }

    pub fn foreground_title() -> String {
        let mut buf = [0u16; 256];
        // SAFETY: plain Win32 calls with a valid buffer.
        let n = unsafe { GetWindowTextW(GetForegroundWindow(), buf.as_mut_ptr(), buf.len() as i32) };
        String::from_utf16_lossy(&buf[..n.max(0) as usize])
    }

    pub fn focus(title: &str) -> bool {
        let wide: Vec<u16> = title.encode_utf16().chain(Some(0)).collect();
        // SAFETY: a NUL-terminated title; a null class matches any.
        unsafe {
            let h = FindWindowW(std::ptr::null(), wide.as_ptr());
            !h.is_null() && SetForegroundWindow(h) != 0
        }
    }

    pub fn send(vk: u16, down: bool) {
        // SAFETY: SendInput reads one fully initialised INPUT.
        unsafe {
            let scan = MapVirtualKeyW(u32::from(vk), MAPVK_VK_TO_VSC) as u16;
            let extended = matches!(vk, 0x25..=0x28) as u32 * KEYEVENTF_EXTENDEDKEY;
            let flags = KEYEVENTF_SCANCODE | extended | if down { 0 } else { KEYEVENTF_KEYUP };
            let input = Input { kind: INPUT_KEYBOARD, ki: KeybdInput { vk, scan, flags, time: 0, extra: 0 }, _pad: [0; 8] };
            SendInput(1, &input, std::mem::size_of::<Input>() as i32);
        }
    }
}

/// The window title PCSX2 shows while SSX 3 runs.
pub const WINDOW: &str = "SSX 3";

/// Virtual-key codes for the keys the profile binds, by the name the scripts use.
pub fn vk(name: &str) -> Option<u16> {
    let n = name.to_ascii_uppercase();
    Some(match n.as_str() {
        "UP" => 0x26,
        "DOWN" => 0x28,
        "LEFT" => 0x25,
        "RIGHT" => 0x27,
        "RETURN" | "ENTER" | "START" => 0x0D,
        "BACKSPACE" | "SELECT" => 0x08,
        s if s.len() == 1 && s.as_bytes()[0].is_ascii_alphanumeric() => u16::from(s.as_bytes()[0]),
        _ => return None,
    })
}

/// Pad buttons by their PS2 names, as bound in `SSX3-Keyboard.ini`.
pub fn button(name: &str) -> Option<&'static str> {
    Some(match name.to_ascii_lowercase().as_str() {
        "cross" | "x" => "K",
        "square" => "J",
        "circle" => "L",
        "triangle" => "I",
        "start" => "RETURN",
        "select" => "BACKSPACE",
        "l1" => "Q",
        "r1" => "E",
        "l2" => "1",
        "r2" => "3",
        "stick_up" => "W",
        "stick_down" => "S",
        "stick_left" => "A",
        "stick_right" => "D",
        "dpad_up" => "UP",
        "dpad_down" => "DOWN",
        "dpad_left" => "LEFT",
        "dpad_right" => "RIGHT",
        _ => return None,
    })
}

/// Presses or releases a key if PCSX2 has focus; an error otherwise.
pub fn key(name: &str, down: bool) -> Result<(), String> {
    #[cfg(windows)]
    {
        let code = vk(name).ok_or(format!("unknown key {name}"))?;
        let title = win::foreground_title();
        if title != WINDOW {
            return Err(format!("the foreground window is {title:?}, not PCSX2 running SSX 3"));
        }
        win::send(code, down);
        Ok(())
    }
    #[cfg(not(windows))]
    {
        let _ = (name, down);
        Err("simulated keys need Windows".into())
    }
}

/// Brings PCSX2 to the front. False if it isn't running or Windows refused.
pub fn focus() -> bool {
    #[cfg(windows)]
    {
        win::focus(WINDOW)
    }
    #[cfg(not(windows))]
    {
        false
    }
}
