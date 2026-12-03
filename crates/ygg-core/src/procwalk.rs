use std::collections::HashSet;
use std::path::Path;

const MAX_HOPS: usize = 64;

/// Parent pid from the contents of a `/proc/<pid>/stat` file. The comm field
/// may contain spaces or `)`, so parse after the last `)`.
fn parse_ppid(stat: &str) -> Option<u32> {
    let rest = &stat[stat.rfind(')')? + 1..];
    // After comm: state, ppid, ...
    rest.split_whitespace().nth(1)?.parse().ok()
}

/// Walk the parent chain from `start` until a pid in `client_pids` is found.
/// Stops at pid 1, on read errors, and after 64 hops.
pub fn find_client_pid(start: u32, client_pids: &HashSet<u32>, proc_root: &Path) -> Option<u32> {
    let mut cur = start;
    for _ in 0..MAX_HOPS {
        if client_pids.contains(&cur) {
            return Some(cur);
        }
        if cur <= 1 {
            return None;
        }
        let stat = std::fs::read_to_string(proc_root.join(cur.to_string()).join("stat")).ok()?;
        cur = parse_ppid(&stat)?;
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn write_proc(root: &Path, pid: u32, comm: &str, ppid: u32) {
        let dir = root.join(pid.to_string());
        std::fs::create_dir_all(&dir).unwrap();
        std::fs::write(dir.join("stat"), format!("{pid} ({comm}) S {ppid} {pid} {pid} 0 -1 0\n")).unwrap();
    }

    fn set(p: &[u32]) -> HashSet<u32> {
        p.iter().copied().collect()
    }

    #[test]
    fn walk_finds_ancestor_client() {
        let d = tempfile::tempdir().unwrap();
        write_proc(d.path(), 300, "node", 200);
        write_proc(d.path(), 200, "bash", 100);
        write_proc(d.path(), 100, "kitty", 1);
        assert_eq!(find_client_pid(300, &set(&[100]), d.path()), Some(100));
    }

    #[test]
    fn walk_handles_paren_in_comm() {
        let d = tempfile::tempdir().unwrap();
        write_proc(d.path(), 300, "(a) b)", 200);
        write_proc(d.path(), 200, "x y", 100);
        assert_eq!(find_client_pid(300, &set(&[100]), d.path()), Some(100));
    }

    #[test]
    fn walk_stops_without_match() {
        let d = tempfile::tempdir().unwrap();
        write_proc(d.path(), 300, "node", 200);
        write_proc(d.path(), 200, "bash", 1);
        write_proc(d.path(), 1, "init", 0);
        assert_eq!(find_client_pid(300, &set(&[999]), d.path()), None);
    }

    #[test]
    fn walk_survives_missing_proc() {
        let d = tempfile::tempdir().unwrap();
        assert_eq!(find_client_pid(300, &set(&[100]), d.path()), None);
    }

    #[test]
    fn walk_caps_hops_on_cycle() {
        let d = tempfile::tempdir().unwrap();
        write_proc(d.path(), 5, "a", 6);
        write_proc(d.path(), 6, "b", 5);
        assert_eq!(find_client_pid(5, &set(&[100]), d.path()), None);
    }
}
