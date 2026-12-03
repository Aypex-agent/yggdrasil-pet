//! Agent event socket: a datagram socket at `$XDG_RUNTIME_DIR/yggdrasil-pet.sock`.

use std::io;
use std::os::unix::net::UnixDatagram;
use std::path::{Path, PathBuf};

use ygg_core::protocol::{Event, MAX_DATAGRAM, parse_datagram};

pub fn socket_path() -> Option<PathBuf> {
    if let Some(p) = std::env::var_os("YGG_SOCKET") {
        return Some(PathBuf::from(p));
    }
    let dir = std::env::var_os("XDG_RUNTIME_DIR")?;
    Some(PathBuf::from(dir).join("yggdrasil-pet.sock"))
}

/// Bind `path`, replacing a stale socket file. If another process answers on
/// the socket, fail with `AddrInUse` and leave it alone.
fn bind(path: &Path) -> io::Result<UnixDatagram> {
    match UnixDatagram::bind(path) {
        Ok(s) => Ok(s),
        Err(e) if e.kind() == io::ErrorKind::AddrInUse => {
            // An empty datagram is dropped by the owner's parser, so this is
            // a harmless liveness probe.
            let probe = UnixDatagram::unbound()?;
            if probe.send_to(b"", path).is_ok() {
                return Err(e);
            }
            std::fs::remove_file(path)?;
            UnixDatagram::bind(path)
        }
        Err(e) => Err(e),
    }
}

/// Bind the socket and forward every parseable datagram to `tx` from a
/// background thread. Datagrams that fail to parse are dropped.
pub fn listen(path: &Path, tx: async_channel::Sender<Event>) -> io::Result<()> {
    let sock = bind(path)?;
    std::thread::spawn(move || {
        let mut buf = vec![0u8; MAX_DATAGRAM + 1];
        loop {
            let n = match sock.recv(&mut buf) {
                Ok(n) => n,
                Err(e) if e.kind() == io::ErrorKind::Interrupted => continue,
                Err(e) => {
                    eprintln!("yggd: socket receive failed: {e}");
                    return;
                }
            };
            if let Ok(ev) = parse_datagram(&buf[..n]) {
                if tx.send_blocking(ev).is_err() {
                    return;
                }
            }
        }
    });
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_socket_file_is_replaced() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("s.sock");
        drop(UnixDatagram::bind(&p).unwrap()); // leaves the file behind
        assert!(p.exists());
        assert!(bind(&p).is_ok());
    }

    #[test]
    fn live_socket_is_not_stolen() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("s.sock");
        let _live = bind(&p).unwrap();
        let err = bind(&p).unwrap_err();
        assert_eq!(err.kind(), io::ErrorKind::AddrInUse);
    }

    #[test]
    fn listen_forwards_valid_and_drops_garbage() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("s.sock");
        let (tx, rx) = async_channel::unbounded();
        listen(&p, tx).unwrap();
        let c = UnixDatagram::unbound().unwrap();
        c.send_to(b"not json", &p).unwrap();
        c.send_to(
            br#"{"v":1,"source":"t","session":"s","event":"thinking"}"#,
            &p,
        )
        .unwrap();
        let ev = rx.recv_blocking().unwrap();
        assert_eq!(ev.session, "s");
        assert!(rx.try_recv().is_err());
    }
}
