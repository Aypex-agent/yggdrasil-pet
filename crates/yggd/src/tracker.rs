//! Hyprland tracking: socket2 events plus `.socket.sock` queries, on threads.
//! Everything the main loop needs arrives as a `TrackerUpdate`.

use std::io::{Read, Write};
use std::os::unix::net::UnixStream;
use std::path::PathBuf;
use std::sync::mpsc;
use std::time::{Duration, Instant};

use ygg_core::hypr::{
    Client, HyprEvent, LineBuffer, Monitor, is_target, parse_active_window, parse_clients,
    parse_event_line, parse_monitors,
};

#[derive(Debug, Clone, PartialEq)]
pub enum TrackerUpdate {
    Active(Option<Client>),
    Clients(Vec<Client>),
    Monitors(Vec<Monitor>),
    Event(HyprEvent),
}

#[derive(Debug, Default)]
pub struct TrackerState {
    pub clients: Vec<Client>,
    pub active: Option<Client>,
    pub monitors: Vec<Monitor>,
}

const RECONNECT: Duration = Duration::from_secs(1);
const BURST: Duration = Duration::from_millis(400);
const FRAME: Duration = Duration::from_millis(16);
const SLOW: Duration = Duration::from_millis(250);

fn hypr_socket(name: &str) -> Option<PathBuf> {
    let rt = std::env::var_os("XDG_RUNTIME_DIR")?;
    let sig = std::env::var_os("HYPRLAND_INSTANCE_SIGNATURE")?;
    Some(PathBuf::from(rt).join("hypr").join(sig).join(name))
}

/// One request on `.socket.sock`: write the command, read to EOF.
fn request(cmd: &str) -> std::io::Result<String> {
    let path = hypr_socket(".socket.sock").ok_or(std::io::ErrorKind::NotFound)?;
    let mut s = UnixStream::connect(path)?;
    s.set_read_timeout(Some(Duration::from_secs(1)))?;
    s.set_write_timeout(Some(Duration::from_secs(1)))?;
    s.write_all(cmd.as_bytes())?;
    let mut out = String::new();
    s.read_to_string(&mut out)?;
    Ok(out)
}

/// Start the reader and poller threads. Updates go to `tx`; the threads end
/// when the receiver is dropped.
pub fn spawn(tx: async_channel::Sender<TrackerUpdate>) {
    let (poke_tx, poke_rx) = mpsc::channel::<()>();
    let rtx = tx.clone();
    std::thread::spawn(move || reader(rtx, poke_tx));
    std::thread::spawn(move || poller(tx, poke_rx));
}

fn reader(tx: async_channel::Sender<TrackerUpdate>, poke: mpsc::Sender<()>) {
    loop {
        match hypr_socket(".socket2.sock").ok_or(std::io::ErrorKind::NotFound.into()).and_then(UnixStream::connect) {
            Ok(mut s) => {
                eprintln!("yggd: connected to hyprland socket2");
                let _ = poke.send(());
                // A fresh buffer per connection: no stale partial line survives a reconnect.
                let mut lines = LineBuffer::default();
                let mut buf = [0u8; 4096];
                loop {
                    let n = match s.read(&mut buf) {
                        Ok(0) | Err(_) => break,
                        Ok(n) => n,
                    };
                    for line in lines.push(&buf[..n]) {
                        let ev = parse_event_line(&line);
                        if ev == HyprEvent::Other {
                            continue;
                        }
                        if tx.send_blocking(TrackerUpdate::Event(ev)).is_err() {
                            return;
                        }
                        let _ = poke.send(());
                    }
                }
                eprintln!("yggd: hyprland socket2 closed");
            }
            Err(e) => eprintln!("yggd: hyprland socket2 connect failed ({e}); retrying in 1s"),
        }
        std::thread::sleep(RECONNECT);
    }
}

fn poller(tx: async_channel::Sender<TrackerUpdate>, poke: mpsc::Receiver<()>) {
    let mut burst_until = Instant::now();
    let mut target_focused = false;
    let mut first = true;
    let mut last_active: Option<Option<Client>> = None;
    loop {
        let in_burst = Instant::now() < burst_until;
        let wait = if in_burst { FRAME } else { SLOW };
        let poked = match poke.recv_timeout(wait) {
            Ok(()) => {
                while poke.try_recv().is_ok() {}
                true
            }
            Err(mpsc::RecvTimeoutError::Timeout) => false,
            Err(mpsc::RecvTimeoutError::Disconnected) => return,
        };
        if poked {
            burst_until = Instant::now() + BURST;
        }
        if poked || first {
            first = false;
            if let Some(c) = request("j/clients").ok().and_then(|s| parse_clients(&s).ok()) {
                if tx.send_blocking(TrackerUpdate::Clients(c)).is_err() {
                    return;
                }
            }
            if let Some(m) = request("j/monitors").ok().and_then(|s| parse_monitors(&s).ok()) {
                if tx.send_blocking(TrackerUpdate::Monitors(m)).is_err() {
                    return;
                }
            }
        }
        if poked || in_burst || target_focused {
            if let Ok(s) = request("j/activewindow") {
                let active = parse_active_window(&s);
                target_focused = active.as_ref().is_some_and(is_target);
                if last_active.as_ref() != Some(&active) {
                    last_active = Some(active.clone());
                    if tx.send_blocking(TrackerUpdate::Active(active)).is_err() {
                        return;
                    }
                }
            }
        }
    }
}
