use std::io::Write;
use std::os::unix::net::UnixDatagram;
use std::path::Path;
use std::process::{Command, Output, Stdio};
use std::time::{Duration, Instant};

use ygg_core::protocol::{parse_datagram, EventKind};

fn run(sock: &Path, args: &[&str], stdin: Option<&str>) -> Output {
    let mut child = Command::new(env!("CARGO_BIN_EXE_ygg-emit"))
        .args(args)
        .env("YGG_SOCKET", sock)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let mut si = child.stdin.take().unwrap();
    if let Some(s) = stdin {
        let _ = si.write_all(s.as_bytes());
    }
    drop(si);
    child.wait_with_output().unwrap()
}

fn listener(dir: &Path) -> (UnixDatagram, std::path::PathBuf) {
    let path = dir.join("s.sock");
    let sock = UnixDatagram::bind(&path).unwrap();
    sock.set_read_timeout(Some(Duration::from_secs(2))).unwrap();
    (sock, path)
}

fn assert_silent_ok(out: &Output) {
    assert!(out.status.success());
    assert!(out.stdout.is_empty());
    assert!(out.stderr.is_empty());
}

#[test]
fn emit_manual_event_arrives() {
    let dir = tempfile::tempdir().unwrap();
    let (sock, path) = listener(dir.path());
    let out = run(&path, &["thinking", "--session", "t1"], None);
    assert_silent_ok(&out);
    let mut buf = [0u8; 4096];
    let n = sock.recv(&mut buf).unwrap();
    let e = parse_datagram(&buf[..n]).unwrap();
    assert_eq!(e.event, EventKind::Thinking);
    assert_eq!(e.session, "t1");
    assert_eq!(e.source, "manual");
    assert!(e.pid.is_some());
}

#[test]
fn emit_manual_flags_arrive() {
    let dir = tempfile::tempdir().unwrap();
    let (sock, path) = listener(dir.path());
    let out = run(
        &path,
        &["memory_read", "--source", "x", "--pid", "42", "--actor", "huginn", "--detail", "d"],
        None,
    );
    assert_silent_ok(&out);
    let mut buf = [0u8; 4096];
    let n = sock.recv(&mut buf).unwrap();
    let e = parse_datagram(&buf[..n]).unwrap();
    assert_eq!(e.event, EventKind::MemoryRead);
    assert_eq!(e.source, "x");
    assert_eq!(e.pid, Some(42));
    assert_eq!(e.actor, Some(ygg_core::protocol::Actor::Huginn));
    assert_eq!(e.detail.as_deref(), Some("d"));
}

#[test]
fn emit_claude_stdin_arrives() {
    let dir = tempfile::tempdir().unwrap();
    let (sock, path) = listener(dir.path());
    let hook = r#"{"hook_event_name":"PreToolUse","session_id":"abc","tool_name":"Bash","tool_input":{"command":"ls"}}"#;
    let out = run(&path, &["--claude"], Some(hook));
    assert_silent_ok(&out);
    let mut buf = [0u8; 4096];
    let n = sock.recv(&mut buf).unwrap();
    let e = parse_datagram(&buf[..n]).unwrap();
    assert_eq!(e.event, EventKind::ToolExec);
}

#[test]
fn emit_with_no_socket_exits_zero() {
    let dir = tempfile::tempdir().unwrap();
    let out = run(&dir.path().join("missing.sock"), &["idle"], None);
    assert_silent_ok(&out);
}

#[test]
fn emit_with_stale_socket_exits_zero() {
    let dir = tempfile::tempdir().unwrap();
    let (sock, path) = listener(dir.path());
    drop(sock);
    let t = Instant::now();
    let out = run(&path, &["idle"], None);
    assert_silent_ok(&out);
    assert!(t.elapsed() < Duration::from_millis(50), "took {:?}", t.elapsed());
}

#[test]
fn emit_garbage_stdin_exits_zero() {
    let dir = tempfile::tempdir().unwrap();
    let (sock, path) = listener(dir.path());
    sock.set_read_timeout(Some(Duration::from_millis(200))).unwrap();
    let out = run(&path, &["--claude"], Some("not json"));
    assert_silent_ok(&out);
    let mut buf = [0u8; 4096];
    assert!(sock.recv(&mut buf).is_err());
}

#[test]
fn emit_bad_event_or_flag_sends_nothing() {
    let dir = tempfile::tempdir().unwrap();
    let (sock, path) = listener(dir.path());
    sock.set_read_timeout(Some(Duration::from_millis(200))).unwrap();
    for args in [&["bogus"][..], &["idle", "--pid", "x"], &["idle", "--actor", "zzz"], &["idle", "--nope", "1"], &["idle", "--pid"]] {
        assert_silent_ok(&run(&path, args, None));
    }
    let mut buf = [0u8; 4096];
    assert!(sock.recv(&mut buf).is_err());
}

#[test]
fn emit_non_utf8_arg_exits_zero() {
    use std::os::unix::ffi::OsStrExt;
    let dir = tempfile::tempdir().unwrap();
    let (sock, path) = listener(dir.path());
    sock.set_read_timeout(Some(Duration::from_millis(200))).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_ygg-emit"))
        .arg(std::ffi::OsStr::from_bytes(b"\xff"))
        .env("YGG_SOCKET", &path)
        .output()
        .unwrap();
    assert_silent_ok(&out);
    let mut buf = [0u8; 4096];
    assert!(sock.recv(&mut buf).is_err());
}

#[test]
fn emit_full_queue_does_not_block() {
    let dir = tempfile::tempdir().unwrap();
    let (_rx, path) = listener(dir.path());
    let mut filled = false;
    for _ in 0..1_000_000 {
        // A fresh sender each time: one sender's own send buffer fills long
        // before the receiver's queue limit (net.unix.max_dgram_qlen).
        let tx = UnixDatagram::unbound().unwrap();
        tx.set_nonblocking(true).unwrap();
        match tx.send_to(&[0u8; 16], &path) {
            Ok(_) => {}
            Err(e) if e.kind() == std::io::ErrorKind::WouldBlock => {
                filled = true;
                break;
            }
            Err(e) => panic!("{e}"),
        }
    }
    assert!(filled, "queue never filled");
    let mut child = Command::new(env!("CARGO_BIN_EXE_ygg-emit"))
        .arg("idle")
        .env("YGG_SOCKET", &path)
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    let t = Instant::now();
    let status = loop {
        if let Some(s) = child.try_wait().unwrap() {
            break s;
        }
        if t.elapsed() > Duration::from_millis(500) {
            let _ = child.kill();
            let _ = child.wait();
            panic!("ygg-emit blocked on a full queue");
        }
        std::thread::sleep(Duration::from_millis(5));
    };
    assert!(status.success());
}

#[test]
fn emit_claude_large_tool_response_is_fast() {
    // PostToolUse carries the whole tool output; only five fields matter.
    let dir = tempfile::tempdir().unwrap();
    let (sock, path) = listener(dir.path());
    let line = r#"{"n":12345,"text":"lorem ipsum dolor sit amet \"quoted\" \u00e9\n","tags":["a","b",true,null,1.5]},"#;
    let mut resp = String::from("[");
    while resp.len() < 2 * 1024 * 1024 {
        resp.push_str(line);
    }
    resp.push_str("{}]");
    let hook = format!(
        r#"{{"hook_event_name":"PostToolUse","session_id":"big","tool_name":"Bash","tool_input":{{"command":"cat"}},"tool_response":{resp}}}"#
    );
    assert!(hook.len() > 2 * 1024 * 1024);
    let t = Instant::now();
    let out = run(&path, &["--claude"], Some(&hook));
    let took = t.elapsed();
    assert_silent_ok(&out);
    assert!(took < Duration::from_millis(200), "took {took:?}");
    let mut buf = [0u8; 4096];
    let n = sock.recv(&mut buf).unwrap();
    let e = parse_datagram(&buf[..n]).unwrap();
    assert_eq!(e.event, EventKind::Thinking);
    assert_eq!(e.session, "big");
    assert_eq!(e.detail.as_deref(), Some("Bash"));
}
