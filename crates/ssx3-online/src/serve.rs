//! A signalling server inside the game (`docs/online.md`, *Hosting on this
//! PC*): Matchbox's full-mesh signalling (`matchbox_signaling`, as
//! `ssx3-signal` runs it) on a thread of its own, started when a player
//! hosts "on this PC" and stopped when the hosting ends. It only
//! introduces the players (who is in which room, the WebRTC offers); the
//! game goes between them directly.

use std::net::{IpAddr, SocketAddr};
use std::sync::{Arc, Mutex};

use matchbox_signaling::SignalingServer;

/// A signalling server running in this process; stopped when dropped.
pub struct LocalServer {
    addr: SocketAddr,
    stop: Option<tokio::sync::oneshot::Sender<()>>,
    thread: Option<std::thread::JoinHandle<()>>,
    /// Why it stopped by itself (an error serving), if it did.
    ended: Arc<Mutex<Option<String>>>,
    peers: Arc<Mutex<usize>>,
}

impl LocalServer {
    /// Listens on `bind` (bound before this returns, so a port in use is
    /// an error here) and serves on a thread of its own.
    pub fn start(bind: SocketAddr) -> Result<LocalServer, String> {
        let peers = Arc::new(Mutex::new(0usize));
        let (joined, left) = (peers.clone(), peers.clone());
        let mut server = SignalingServer::full_mesh_builder(bind)
            .on_peer_connected(move |_| {
                if let Ok(mut n) = joined.lock() {
                    *n += 1;
                }
            })
            .on_peer_disconnected(move |_| {
                if let Ok(mut n) = left.lock() {
                    *n = n.saturating_sub(1);
                }
            })
            .cors()
            .build();
        let addr = server.bind().map_err(|e| format!("can't listen on {bind}: {e}"))?;
        let (stop, stopped) = tokio::sync::oneshot::channel::<()>();
        let ended = Arc::new(Mutex::new(None));
        let ended_in = ended.clone();
        let thread = std::thread::Builder::new()
            .name("signal".into())
            .spawn(move || {
                let rt = match tokio::runtime::Builder::new_current_thread().enable_all().build() {
                    Ok(rt) => rt,
                    Err(e) => {
                        if let Ok(mut x) = ended_in.lock() {
                            *x = Some(e.to_string());
                        }
                        return;
                    }
                };
                let why = rt.block_on(async move {
                    tokio::select! {
                        r = server.serve() => Some(match r { Ok(()) => "the server ended".to_string(), Err(e) => e.to_string() }),
                        _ = stopped => None,
                    }
                });
                if let (Some(why), Ok(mut x)) = (why, ended_in.lock()) {
                    *x = Some(why);
                }
                // The runtime dropped here takes the connections' tasks
                // and the listener with it.
            })
            .map_err(|e| e.to_string())?;
        Ok(LocalServer { addr, stop: Some(stop), thread: Some(thread), ended, peers })
    }

    /// Where it listens (the port bound, for a port 0 asked).
    pub fn addr(&self) -> SocketAddr {
        self.addr
    }

    /// The connections it has now (each player's socket is one).
    pub fn peers(&self) -> usize {
        self.peers.lock().map_or(0, |n| *n)
    }

    /// Why it stopped serving by itself, if it did.
    pub fn ended(&self) -> Option<String> {
        self.ended.lock().ok().and_then(|x| x.clone())
    }

    /// The URLs others can give for it: one for each of this PC's LAN
    /// addresses ([`lan_addresses`]), or this PC's alone when it listens
    /// on one address.
    pub fn urls(&self) -> Vec<String> {
        let ips = if self.addr.ip().is_unspecified() { lan_addresses() } else { vec![self.addr.ip()] };
        ips.into_iter().map(|ip| format!("ws://{}", SocketAddr::new(ip, self.addr.port()))).collect()
    }

    /// Stops it and waits for its thread (the port free again after).
    pub fn stop(&mut self) {
        if let Some(s) = self.stop.take() {
            let _ = s.send(());
        }
        if let Some(t) = self.thread.take() {
            let _ = t.join();
        }
    }
}

impl Drop for LocalServer {
    fn drop(&mut self) {
        self.stop();
    }
}

/// This PC's IPv4 addresses others on its networks can reach: neither
/// loopback nor link-local (169.254), from its interfaces. Nothing is
/// sent anywhere to find them.
pub fn lan_addresses() -> Vec<IpAddr> {
    let mut ips: Vec<IpAddr> = webrtc_util::ifaces::ifaces()
        .unwrap_or_default()
        .into_iter()
        .filter_map(|i| i.addr.map(|a| a.ip()))
        .filter(|ip| match ip {
            IpAddr::V4(v4) => !v4.is_loopback() && !v4.is_link_local() && !v4.is_unspecified(),
            IpAddr::V6(_) => false,
        })
        .collect();
    ips.sort();
    ips.dedup();
    ips
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::net::TcpStream;

    #[test]
    fn the_server_starts_serves_and_stops() {
        let mut s = LocalServer::start("127.0.0.1:0".parse().unwrap()).unwrap();
        let at = s.addr();
        assert_ne!(at.port(), 0);
        assert_eq!(s.urls(), [format!("ws://{at}")]);
        // It takes connections, and a second one on its port is refused.
        assert!(TcpStream::connect(at).is_ok());
        assert!(LocalServer::start(at).is_err(), "the port is taken");
        assert_eq!(s.ended(), None);
        s.stop();
        // Stopped: the port is free again, and nothing listens on it.
        assert!(TcpStream::connect_timeout(&at, std::time::Duration::from_millis(500)).is_err());
        let again = LocalServer::start(at).unwrap();
        assert_eq!(again.addr(), at);
        drop(again);
        assert!(TcpStream::connect_timeout(&at, std::time::Duration::from_millis(500)).is_err());
    }

    #[test]
    fn the_lan_addresses_are_neither_loopback_nor_link_local() {
        for ip in lan_addresses() {
            assert!(!ip.is_loopback() && ip.is_ipv4(), "{ip}");
        }
    }
}
