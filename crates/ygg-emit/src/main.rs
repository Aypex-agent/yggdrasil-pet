//! Fire-and-forget event sender. Called from hooks: silent, always exits 0.

use std::io::Read;
use std::os::unix::net::UnixDatagram;
use std::path::PathBuf;

use serde_json::Value;
use ygg_core::claude::map_claude_hook;
use ygg_core::protocol::{Actor, Event, EventKind};

fn socket_path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("YGG_SOCKET") {
        return Some(PathBuf::from(p));
    }
    let dir = std::env::var_os("XDG_RUNTIME_DIR")?;
    Some(PathBuf::from(dir).join("yggdrasil-pet.sock"))
}

/// Parse a snake_case name through the serde names in ygg-core.
fn kind_from(name: String) -> Option<EventKind> {
    serde_json::from_value(Value::String(name)).ok()
}

fn actor_from(name: String) -> Option<Actor> {
    serde_json::from_value(Value::String(name)).ok()
}

fn manual_event(args: Vec<String>, ppid: u32) -> Option<Event> {
    let mut it = args.into_iter();
    let kind = kind_from(it.next()?)?;
    let mut ev = Event {
        v: 1,
        source: "manual".into(),
        session: "manual".into(),
        event: kind,
        pid: Some(ppid),
        actor: None,
        detail: None,
    };
    while let Some(flag) = it.next() {
        let val = it.next()?;
        match flag.as_str() {
            "--source" => ev.source = val,
            "--session" => ev.session = val,
            "--pid" => ev.pid = Some(val.parse().ok()?),
            "--actor" => ev.actor = Some(actor_from(val)?),
            "--detail" => ev.detail = Some(val),
            _ => return None,
        }
    }
    Some(ev)
}

fn build_event() -> Option<Event> {
    let ppid = std::os::unix::process::parent_id();
    let args: Vec<String> = std::env::args_os()
        .skip(1)
        .map(|a| a.into_string().ok())
        .collect::<Option<_>>()?;
    if args.first().map(String::as_str) == Some("--claude") {
        let mut buf = Vec::new();
        std::io::stdin().read_to_end(&mut buf).ok()?;
        let hook: Value = serde_json::from_slice(&buf).ok()?;
        map_claude_hook(&hook, ppid)
    } else {
        manual_event(args, ppid)
    }
}

fn main() {
    let Some(event) = build_event() else { return };
    let (Some(path), Ok(bytes)) = (socket_path(), serde_json::to_vec(&event)) else {
        return;
    };
    if let Ok(sock) = UnixDatagram::unbound() {
        // A backlogged daemon must never stall a hook.
        let _ = sock.set_nonblocking(true);
        let _ = sock.send_to(&bytes, path);
    }
}
