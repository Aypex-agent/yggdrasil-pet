---
name: "yggdrasil-pet"
created: 2026-12-02
updated: 2026-12-10
status: active
kind: service
check: unit:yggd.service
last:
  - "Public release: README, MIT license, package metadata and a porting brief for other platforms (2026-12-06)"
  - "Paper-doll raven and branch art installed (2026-12-03)"
  - "Feature-complete: perch, agent states, summons, hooks installer"
next:
  - "Keep it running; fix what turns up"
  - "Before calling it ready for general use, test with screen sleep and lock turned on. The summons watchdog and the monitor unplug and resume handling have not been exercised on a machine that sleeps"
  - "Maybe someday: Ratatoskr, the messenger squirrel"
blockers: none
---

> This file is internal project tracking. The repo does not need it to
> work; please disregard it.

<!-- Current state only, never a log. At the end of a work session, rewrite
last / next / blockers and set `updated` to today. Status is one of:
active, paused, blocked, idea, done. Put double quotes around any line that
contains a colon. Free notes go below. -->

`kind: service` marks something kept running, as opposed to something being built. `check` names
the systemd user unit that shows whether it is up.
