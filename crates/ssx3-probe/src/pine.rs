//! A client for PCSX2's PINE interface: memory reads and emulator status over
//! a local socket (TCP `127.0.0.1:<slot>` on Windows, default slot 28011).
//!
//! A message is a u32 LE total size (header included) followed by commands,
//! each an opcode byte and its arguments; several commands can share one
//! message. The reply is a u32 LE size, a result byte (0 ok, 0xFF failed) and
//! each command's return data in order.

use std::io::{Read, Write};
use std::net::TcpStream;

const READ32: u8 = 2;
const READ64: u8 = 3;
const VERSION: u8 = 8;
const TITLE: u8 = 0x0B;
const ID: u8 = 0x0C;
const GAME_VERSION: u8 = 0x0E;
const STATUS: u8 = 0x0F;

/// Reads per message: replies are capped at 450,000 bytes.
const BATCH: usize = 50_000;

/// The EE's main RAM.
pub const RAM_SIZE: u32 = 32 << 20;

pub struct Pine {
    stream: TcpStream,
}

pub type Result<T> = std::result::Result<T, Box<dyn std::error::Error>>;

impl Pine {
    pub fn connect(slot: u16) -> Result<Self> {
        let stream = TcpStream::connect(("127.0.0.1", slot)).map_err(|e| format!("PINE slot {slot}: {e} (is PCSX2 running with EnablePINE = true?)"))?;
        stream.set_nodelay(true)?;
        Ok(Pine { stream })
    }

    /// Sends one message of commands and returns the reply's data.
    fn call(&mut self, commands: &[u8]) -> Result<Vec<u8>> {
        let mut msg = Vec::with_capacity(commands.len() + 4);
        msg.extend_from_slice(&(commands.len() as u32 + 4).to_le_bytes());
        msg.extend_from_slice(commands);
        self.stream.write_all(&msg)?;
        let mut size = [0u8; 4];
        self.stream.read_exact(&mut size)?;
        let size = u32::from_le_bytes(size) as usize;
        if size < 5 {
            return Err(format!("PINE reply of {size} bytes").into());
        }
        let mut reply = vec![0u8; size - 4];
        self.stream.read_exact(&mut reply)?;
        if reply[0] != 0 {
            return Err("PINE command failed (no game running?)".into());
        }
        reply.remove(0);
        Ok(reply)
    }

    fn string(&mut self, op: u8) -> Result<String> {
        let r = self.call(&[op])?;
        let len = u32::from_le_bytes(r.get(..4).ok_or("short reply")?.try_into()?) as usize;
        let s = r.get(4..4 + len).ok_or("short reply")?;
        Ok(String::from_utf8_lossy(s).trim_end_matches('\0').to_string())
    }

    pub fn version(&mut self) -> Result<String> {
        self.string(VERSION)
    }

    pub fn title(&mut self) -> Result<String> {
        self.string(TITLE)
    }

    pub fn id(&mut self) -> Result<String> {
        self.string(ID)
    }

    pub fn game_version(&mut self) -> Result<String> {
        self.string(GAME_VERSION)
    }

    /// 0 running, 1 paused, 2 shut down.
    pub fn status(&mut self) -> Result<u32> {
        let r = self.call(&[STATUS])?;
        Ok(u32::from_le_bytes(r.get(..4).ok_or("short reply")?.try_into()?))
    }

    /// Reads `len` bytes of EE memory from `addr` (both multiples of 8).
    pub fn read(&mut self, addr: u32, len: usize) -> Result<Vec<u8>> {
        if !addr.is_multiple_of(8) || !len.is_multiple_of(8) {
            return Err("reads must be 8-byte aligned".into());
        }
        let mut out = Vec::with_capacity(len);
        let mut at = addr;
        let end = addr as usize + len;
        while (at as usize) < end {
            let n = ((end - at as usize) / 8).min(BATCH);
            let mut cmds = Vec::with_capacity(n * 5);
            for k in 0..n as u32 {
                cmds.push(READ64);
                cmds.extend_from_slice(&(at + 8 * k).to_le_bytes());
            }
            let r = self.call(&cmds)?;
            if r.len() != n * 8 {
                return Err(format!("expected {} bytes, got {}", n * 8, r.len()).into());
            }
            out.extend_from_slice(&r);
            at += 8 * n as u32;
        }
        Ok(out)
    }

    /// Reads `count` 32-bit words at the given addresses in one message.
    pub fn read_words(&mut self, addrs: &[u32]) -> Result<Vec<u32>> {
        let mut cmds = Vec::with_capacity(addrs.len() * 5);
        for a in addrs {
            cmds.push(READ32);
            cmds.extend_from_slice(&a.to_le_bytes());
        }
        let r = self.call(&cmds)?;
        Ok(r.chunks_exact(4).map(|c| u32::from_le_bytes(c.try_into().unwrap())).collect())
    }
}
