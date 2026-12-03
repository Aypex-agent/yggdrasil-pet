# yggdrasil-pet event protocol

Agents report state to `yggd` by sending one JSON object per Unix datagram.
Fire-and-forget: no reply, errors are ignored.

## Socket

`$YGG_SOCKET` if set, else `$XDG_RUNTIME_DIR/yggdrasil-pet.sock` (`SOCK_DGRAM`).
Maximum datagram size: 4096 bytes.

## Schema (version 1)

| Field     | Type    | Required | Notes |
|-----------|---------|----------|-------|
| `v`       | integer | yes      | Must be `1`. |
| `source`  | string  | yes      | Sender name, e.g. `claude`, `pi`, `hermes`. |
| `session` | string  | yes      | Session id, unique per agent session. |
| `event`   | string  | yes      | One of `idle`, `thinking`, `memory_read`, `tool_exec`, `complete`, `error`, `attention`, `waiting`, `session_end`. |
| `pid`     | integer | no       | Pid of the agent process; binds the event to its terminal window. |
| `actor`   | string  | no       | `huginn`, `muninn` or `ratatoskr`; overrides the default actor for the event. |
| `detail`  | string  | no       | Free text. |

## Python sender

```python
import json, os, socket
ev = {"v": 1, "source": "pi", "session": "abc", "event": "thinking", "pid": os.getpid()}
try:
    path = os.environ.get("YGG_SOCKET") or os.path.join(os.environ["XDG_RUNTIME_DIR"], "yggdrasil-pet.sock")
    socket.socket(socket.AF_UNIX, socket.SOCK_DGRAM).sendto(json.dumps(ev).encode(), path)
except Exception:
    pass
```

## ygg-emit CLI

```
ygg-emit <event> [--source S] [--session S] [--pid N] [--actor A] [--detail TEXT]
ygg-emit --claude          # reads a Claude Code hook JSON object on stdin
```

Manual events default to `source=manual`, `session=manual` and `pid` = the
parent process. `ygg-emit` is silent and always exits 0, so it never blocks a
hook.

## Hermes and Pi

Send `pid` = the agent process's own pid (`os.getpid()` in Python,
`process.pid` in Node). `yggd` walks the pid's ancestry to find the terminal
window, so the event binds to the terminal the agent runs in. Without a pid the
event cannot be placed on a window.

Only Omarchy agent terminals (window class `org.omarchy.agent`) carry a perch.
An agent in a plain Ghostty window, or any other terminal, never shows on a
perch; its attention events still play an unbound summons.
