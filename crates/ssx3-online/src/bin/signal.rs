//! `ssx3-signal [address]`: a Matchbox signalling server for the online
//! mod's lobbies (`docs/online.md`), the same protocol as Matchbox's own
//! `matchbox_server`: the players' sockets meet through it by the room in
//! the URL (`ws://<address>/<room>`), then talk to each other directly. It
//! hears only who is in which room and the connections' offers, never the
//! game. The address defaults to 127.0.0.1:3536 (this machine only); give
//! 0.0.0.0:3536 for players on other machines.

use std::net::SocketAddr;

use matchbox_signaling::SignalingServer;

#[tokio::main]
async fn main() {
    let addr: SocketAddr = match std::env::args().nth(1).as_deref().unwrap_or("127.0.0.1:3536").parse() {
        Ok(a) => a,
        Err(e) => {
            eprintln!("ssx3-signal: the address: {e} (e.g. 127.0.0.1:3536)");
            std::process::exit(2);
        }
    };
    let server = SignalingServer::full_mesh_builder(addr)
        .on_peer_connected(|id| println!("peer joined: {id}"))
        .on_peer_disconnected(|id| println!("peer left: {id}"))
        .cors()
        .build();
    println!("ssx3-signal: listening on ws://{addr}/<room>");
    if let Err(e) = server.serve().await {
        eprintln!("ssx3-signal: {e}");
        std::process::exit(1);
    }
}
