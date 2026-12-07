# Porting brief: yggdrasil-pet visual

This brief lets you rebuild the yggdrasil-pet look on another platform. It covers what the desktop build (`yggd`, Rust + GTK4 layer shell on Hyprland) draws, when it draws it, and why, with the exact numbers from the code. Every number has a `file:line` reference. Where the code and the design docs disagree, the code is followed and the difference is listed in section 8.

Units: "px" means logical pixels on a scale-1 desktop. "Units" are raven units, and the art defines 1 unit = 1 px at perch scale (`docs/art-format.md:32`). Time is in seconds unless marked. Coordinates are y-down. Angles are in radians, and positive means clockwise on screen, as in Cairo.

---

## 1. Event pipeline

### 1.1 Shape

```
Claude Code hook ──stdin JSON──▶ ygg-emit --claude ──1 datagram──▶ yggd socket ──▶ SessionStore ──▶ PerchView {state, lead}
                                  (map hook → event)                (parse v1)        (per session)      + cue schedule (summons/peek)
```

- Installed hooks: these 11 events, each running `ygg-emit --claude` with `timeout: 5` (`install.sh:11-12`, `install.sh:87-93`): SessionStart, UserPromptSubmit, PreToolUse, PostToolUse, PostToolUseFailure, PermissionRequest, Notification, PreCompact, Stop, StopFailure, SessionEnd.
- The emitter reads only these hook fields: `hook_event_name`, `session_id`, `tool_name`, `notification_type` and `message`. Any field that is not a string counts as absent (`crates/ygg-core/src/claude.rs:13-20,29-76`).
- The emitter never blocks. It sends one non-blocking datagram, ignores every error, prints nothing and always exits 0 (`crates/ygg-emit/src/main.rs:69-79`).
- Socket: `$YGG_SOCKET`, else `$XDG_RUNTIME_DIR/yggdrasil-pet.sock` (`SOCK_DGRAM`) (`crates/ygg-emit/src/main.rs:11-17`).
- Datagrams are limited to 4096 bytes (`crates/ygg-core/src/protocol.rs:3`).
- `pid` is the emitter's **parent** pid, which is the hook's shell or Claude Code itself (`crates/ygg-emit/src/main.rs:55,63`). The daemon uses it to find the terminal window the session runs in (1.4).

### 1.2 Protocol v1 (`crates/ygg-core/src/protocol.rs:5-69`, `docs/protocol.md`)

| field | type | req | notes |
|---|---|---|---|
| `v` | int | yes | must be `1`, else the datagram is rejected |
| `source` | string | yes | the Claude mapping writes `"claude-code"`; manual sends write `"manual"`. The renderer never reads it |
| `session` | string | yes | Claude `session_id` |
| `event` | enum | yes | `idle` `thinking` `memory_read` `tool_exec` `complete` `error` `attention` `waiting` `session_end`. Any other value rejects the datagram |
| `pid` | int | no | binds the session to a window |
| `actor` | enum | no | `huginn`/`muninn`/`ratatoskr`: overrides the default lead |
| `detail` | string | no | the Claude mapping puts `tool_name` here. Nothing reads it |

Unknown extra fields are ignored. A datagram that fails to parse is dropped silently (`crates/yggd/src/ipc.rs:51-55`).

### 1.3 Hook → event (`crates/ygg-core/src/claude.rs:112-161`)

| hook (`hook_event_name`) | condition | event |
|---|---|---|
| UserPromptSubmit, PostToolUse | | `thinking` |
| PreToolUse | `tool_name` ∈ {Read, Grep, Glob, NotebookRead, WebFetch, WebSearch} (`:8`) | `memory_read` |
| PreToolUse | any other tool, or no tool | `tool_exec` |
| PostToolUseFailure, StopFailure | | `error` |
| PreCompact | | `memory_read` |
| PermissionRequest | | `attention` |
| Notification | `notification_type` ∈ {permission_prompt, elicitation_dialog, elicitation_url_dialog, agent_needs_input} | `attention` |
| Notification | `notification_type` = idle_prompt | `waiting` |
| Notification | any other `notification_type` | dropped |
| Notification | no `notification_type`: lower-cased `message` contains "permission" or "needs your" | `attention` |
| Notification | no `notification_type`: `message` contains "waiting for your input" | `waiting` |
| Stop | | `complete` |
| SessionStart | | `idle` |
| SessionEnd | | `session_end` |
| anything else (e.g. SubagentStop), or `hook_event_name`/`session_id` missing | | dropped |

During a normal turn the state therefore flips back and forth: thinking → tool_exec/memory_read (PreToolUse) → thinking (PostToolUse) → … → complete (Stop).

### 1.4 Sessions → what the perch shows (`crates/ygg-core/src/session.rs`)

- **Store:** keyed by `session`. Every event overwrites the session's `kind`, `actor` and timestamp `at` (`:108-122`). `session_end` deletes the session (`:109-112`).
- **Binding:**
  - The first event carrying a `pid` walks `/proc/<pid>/stat` parent links, up to 64 hops, until it reaches the pid of a target terminal window (`crates/ygg-core/src/procwalk.rs:16-29`).
  - If several windows share that pid, the one with the lowest `focusHistoryID` (the most recently focused) wins (`session.rs:90-98`).
  - The binding is cached. On later events its workspace is refreshed. If the window has disappeared, the session rebinds from that event's `pid` (`:132-141`).
  - Closing the window unbinds every session bound to it and cancels their cues (`:145-152`).
  - An unbound session never shows in a perch, but it can still fire a summons.
- **Which session shows:** the perch shows the session bound to the **focused** window. If several are bound to it, the one with the newest `at` wins. With no bound session the perch shows `idle` with no lead (`:154-163`).
- **Pruning:** a session with no event for 24 h is dropped (`:41,183`).

**Decay back to idle.** This is computed on read at time `now`; nothing runs on a timer (`:164-173`).

| stored event | shows as | after |
|---|---|---|
| `complete`, `error` | `idle` | 3 s (`DECAY`, `:37`) |
| `thinking`, `memory_read` | `idle` | `stale_thinking_s` = 180 s (`crates/ygg-core/src/config.rs:29`) |
| `tool_exec` | `idle` | `stale_tool_s` = 600 s (`config.rs:30`) |
| `waiting` | `idle` | immediately: the perch never shows `waiting`. It only drives a peek cue |
| `attention`, `idle` | itself | never decays |

**Lead:** the `actor` field if set. Otherwise Huginn for `thinking` and `tool_exec`, Muninn for `memory_read`, and none for every other state (`:174-179`). The renderer then treats "no lead" as Huginn, except that `memory_read` defaults to Muninn (`crates/yggd/src/draw/raven.rs:55-57,265`).

**Cue schedule (summons and peek)** (`session.rs:126-131,182-210`):

- `attention` arms a summons schedule `{fired: 0, next: now}`. A second `attention` while a schedule is still armed keeps that schedule rather than restarting it. This dedupes PermissionRequest followed by its Notification about 6 s later.
- `waiting` arms a single peek.
- Any other event cancels whatever is armed.
- On each poll:
  - If the session's window is focused, the armed cue is consumed silently.
  - Otherwise a peek fires once.
  - A summons fires when `now >= next`, then re-arms `next = max(next, now) + 90 s`, up to 3 summonses (`REPEAT`, `MAX_SUMMONS`, `:38-39`). Each cue carries `repeat` = 0, 1 or 2.
- **Polling:** the daemon polls cues at most once a second (`CUE_POLL`, `crates/yggd/src/main.rs:52,211-213`) on a 250 ms tick (`main.rs:319`), and also after every window-tracker update. An `attention` event therefore reaches the screen within about 1 s, not instantly.
- **One cue at a time:** a cue that comes due while another is playing is dropped, not queued (`crates/yggd/src/summons.rs:242-244`).

---

## 2. State → visual

The perch scene has three actors drawn in this order: the branch, then Huginn, then Muninn (`crates/yggd/src/draw/mod.rs:84-89`). "Lead" and "other" are the two ravens in each state's role (1.4).

- `raven_mode_for_state` gives the modes per state (`raven.rs:43-52`).
- `glow_for` gives each mode's glow target (`raven.rs:60-66`). Glow 0 shows the art's own colours, and 1 floods the theme colour (5.3).

| state | lead raven | other raven | branch (`crates/yggd/src/draw/branch.rs:218-275`) | theme colours used |
|---|---|---|---|---|
| `idle` (also `waiting`, and anything decayed) | Perch: breathing, idle head-tilt quirks, glow 0 | Perch, same | veins `vein_idle` α0.8; runes `vein_idle` α0.35 | none on the ravens |
| `thinking` | Huginn **Pace**: walks ±70 px around home at 55 px/s with a 1.5 px step bob; glow 1 | Muninn **Watch**: settles home, faces Huginn; glow 0.5 | runes lit `huginn_active` α1 | Huginn flood red; Muninn half-flooded green |
| `memory_read` | Muninn **Hop**: sways ±18 px, hops up to 6 px, faces Huginn; after each 3–6 s of hopping a 1.4 s **Fly** up into the headroom with flapping wings; glow 1 | Huginn **Watch**, faces Muninn; glow 0.5 | runes lit `muninn_active` α1 | Muninn green, Huginn half red |
| `tool_exec` | Huginn **Watch**; glow 0.5 | Muninn **Watch**; glow 0.5 | 3 cyan pulses travel left→right along the veins (`vein_active`); runes idle. **Both ravens face the lead pulse** (`raven.rs:236-238`) | `vein_active` cyan |
| `complete` (3 s, then idle) | Perch, glow → 0 | Perch | one bright sweep runs along the branch in 0.8 s (`sweep`) | `sweep` |
| `error` (3 s, then idle) | Perch; **ruffle**: vertical-stretch jitter for the first 0.6 s | Perch, ruffle | veins flicker 3× in 0.6 s: `error` yellow α0.8 on the beat, `vein_idle` α0.25 off the beat | `error` |
| `attention`, window focused | **Flare**: wings fully spread, faces the viewer (x scale 0.75), glow 1 | **Flare**, same | idle veins and runes | both full flood |
| `attention`, window not focused | the perch shows the focused window's session instead; this session plays the **summons** cue (3.6) | | | `huginn_active` (the summons always uses Huginn) |
| `waiting`, window not focused | the perch shows idle; one **peek** cue (3.6) | | | |

Other glow values: Watch and Peek target 0.5, Perch 0, and every other mode 1. Glow eases toward its target as `glow += (target − glow)·min(8·dt, 1)` (`raven.rs:275`).

Branch effects run on the renderer's own clock `t`. That is the number of seconds since the renderer last saw the state **or the lead** change (`crates/yggd/src/perch.rs:558-563`, `draw/mod.rs:32`). The pulses therefore restart from the left edge every time `thinking` and `tool_exec` alternate.

---

## 3. Animation details

### 3.1 Raven clocks and constants (`crates/yggd/src/draw/raven.rs`)

| constant | value | ref |
|---|---|---|
| `BEAT`: a mode switch waits for the next beat boundary (instant when leaving Perch) | 0.3 s | `:31,159-169` |
| breathing frequency, amplitude | 0.25 Hz, ±2.5 % vertical scale about the feet | `:36-37,325-327` |
| Muninn's clock offset (so the two don't breathe in sync) | +1.7 s | `:107` |
| idle quirk every | uniform 6–14 s, only counting down while in Perch | `:34,285-291` |
| idle quirk length and shape | 0.9 s, `head_tilt = 0.14·sin(π·q/0.9)` rad | `:35,371-375` |
| home x | Huginn `0.3·w`, Muninn `0.7·w` (w = band width) | `:180-182` |
| feet y | perch line at home x, + 2 px (`FEET_DROP`: the feet sink 2 px into the branch) | `:39,259` |
| x settle (Perch, Watch, Flare) | `x += (home − x)·min(10·dt, 1)` | `:190-192` |
| y settle (all modes except Fly) | `y += (target − y)·min(16·dt, 1)`, clamped to y ≥ 0 (the band top) | `:250` |
| initial facing | Huginn +1 (right), Muninn −1 (left); each faces the other at rest | `:103,185-187` |
| RNG | xorshift64 (`<<13`, `>>7`, `<<17`); seeds Huginn `0xD1B54A32D192ED03`, Muninn `0x9E3779B97F4A7C15`; value `lo + (rng>>11)/2^53·(hi−lo)` | `:118,126-131` |

Quirk times and flight intervals are random but reproducible thanks to the fixed seeds.

### 3.2 Modes (`raven.rs:194-251`)

| mode | motion |
|---|---|
| Perch | settles x. Facing is kept, or set toward the other raven if it was 0 (so after pacing, Huginn may stay facing left) |
| Watch | settles x. Faces the other raven, or in `tool_exec` faces the lead pulse (`pulse_x(t, w) >= x` → +1) |
| Pace | `x += dir·55·dt`. When `abs(x − home) > 70`, x is clamped to that edge and the direction flips. Facing = direction. y target `home − abs(sin(9·clock))·1.5` |
| Hop | `x = home + 18·sin(1.3·clock)`; y target `home − abs(sin(7·clock))·6`; faces the other raven. Counts down `fly_in` (rolled uniform 3–6 s on entering Hop) and then enters Fly |
| Fly | 1.4 s. `y = lerp(home_y, fly_min_y, sin(π·u))`, u = elapsed/1.4; no y smoothing. Without lanes, `fly_min_y = min(metrics.height + 1, home_y)`, so the head just reaches the band top. With a lane (section 6, flight lanes), `fly_min_y = min(max(32 − band_top_in_surface, −30), home_y)`. At the end it snaps to `home_y` and re-enters Hop, which re-rolls `fly_in`. A flight in progress is not interrupted while Hop is still wanted (`:269`) |
| Flare | settles x; facing 0 (toward the viewer) |
| Peek, Flyby | driven only by the summons (3.6) |

### 3.3 Pose → skin (`raven.rs:365-388`, `crates/yggd/src/draw/skin.rs:10-27`)

| pose field | value |
|---|---|
| `stretch` | `1 + 0.025·sin(2π·0.25·clock) + jitter`, where jitter = `0.06·sin(90·clock)` while `error` and `t < 0.6`, else 0 (`raven.rs:276-277`) |
| `spread` | Flare 1. Fly and Flyby flap: `0.5 + 0.5·sin(20·clock)` (20 rad/s ≈ 3.2 Hz). Every other mode 0 |
| `head_tilt` | the idle quirk (3.1); 0 otherwise |
| `facing` | −1, +1 or 0. The skin's x scale is `facing`, or 0.75 for facing 0 (`crates/yggd/src/draw/sprite_raven.rs:163-166`) |
| `glow` | eased value (section 2) |
| `peck` | always 0 in the perch; only the summons sets it |

### 3.4 Sprite part motion (`crates/yggd/src/draw/sprite_raven.rs`)

Whole raven: `translate(x, y)` to the feet, then `scale(sx, stretch)`. Each part is then drawn with `translate(pivot)`, the transform below, `translate(−pivot)`, and finally its image blitted with its top-left at `origin`, nearest-neighbour (`:123-140,172-176`).

| part | transform about its pivot | const |
|---|---|---|
| `wing_near` | rotate `−1.1·spread` (negative lifts the wing) | `:14` |
| `wing_far` | rotate `−0.9·spread` | `:15` |
| `head` | translate `(3·peck, 1·peck)`, then rotate `head_tilt`, then scale `1 + 0.15·peck` | `:20-22,130-135` |
| `tail` | rotate `0.08·(stretch − 1)/0.025`: it swings with each breath, and harder during the error ruffle | `:17-18,136` |
| `body`, `legs` | none | |

The rotation happens inside the mirrored frame, so a raven facing left tilts its head the mirrored way.

### 3.5 Branch effects (`crates/yggd/src/draw/branch.rs`)

All effects follow the branch **centreline** polyline (4.3). `y_at(line, x)` interpolates linearly between points and clamps beyond the ends (`skin.rs:67-81`).

| element | spec | ref |
|---|---|---|
| vein rails | Two rails at centreline −6 and +6, stroke width 2. Every 64 px cell alternates between "apart" (±6) and "merged onto the centreline". The step is a 6 px diagonal at 52–58 px into each 64 px cell, so the pattern repeats every 128 px | `:30,167,171-187,223` |
| vein nodes | Filled diamonds, radius 3 px, at x = 64, 128, … on both rails at centreline ±6. Same colour as the veins | `:113-122` |
| runes | From x = 50, every 112 px while `x < w − 30`; glyph `n mod 4`; stroke 1.5, centred on the centreline. Glyph strokes, relative to (x, centre): 0 = stem (0,−6)→(0,6), (0,−2)→(5,−6), (0,2)→(5,−2); 1 = stem, (0,−6)→(5,−3)→(0,0), (0,0)→(5,6); 2 = stem, (0,−4)→(5,0)→(0,4); 3 = (−3,−6)→(3,0)→(−3,6) and (3,−6)→(−3,0)→(3,6). Never mirrored | `:31,124-135,190-203` |
| pulses (`tool_exec`) | 3 pulses, 260 px/s. Position `pos_k = (t·260 + k·span/3) mod span − 60`, with span = w + 120. Each pulse strokes the vein path (width 2, `vein_active`) three times, clipped to x ∈ [pos ± 30] at α0.35, [± 18] at α0.7 and [± 7] at α1.0. The overlaps add up to a hot core with a soft falloff | `:28-29,39-42,241-254` |
| sweep (`complete`) | For t < 0.8 s, front = `(t/0.8)·(w + 90)`. A filled quad from `(front−90+14, c−24)`, `(front+14, c−24)`, `(front, c+24)`, `(front−90, c+24)` in `sweep` α0.35, where c = centreline at each x and 24 = branch height/2. On top of it, the vein path stroked in `sweep` α1 and clipped to [front − 90, front] | `:26,256-274` |
| flicker (`error`) | For t < 0.6 s: "on" while `floor(t/0.1)` is even (3 flashes), veins `error` α0.8; "off" veins `vein_idle` α0.25. Runes stay idle | `:27,45-47,225-229` |

### 3.6 Summons choreography (`crates/yggd/src/summons.rs`)

- **Surface:** a full-monitor, click-through overlay on the focused monitor (`:254-258`). The cue clock starts at the first drawn frame, not when the window is created (`:128-140`).
- **Raven:** always Huginn's skin and palette colour (`crates/yggd/src/main.rs:270-271`, `summons.rs:197`).
- **Pose:** glow forced to 1 (`raven.rs:143-150`), no breathing (`stretch` 1; `summons.rs:205`), facing into the screen (bottom-left → +1, bottom-right → −1; `:143-148`).
- **Corner:** bottom-left if the agent's workspace id is lower than the visible one. Otherwise, including the same workspace or an unbound session, bottom-right (`crates/ygg-core/src/geometry.rs:42-47`).

| constant | value | ref |
|---|---|---|
| peek scale | 3.0× | `:23` |
| peek slide-in / hold end / peek end | 0.3 / 1.5 / 1.8 s | `:28-30` |
| peek inset from the side edge | 35 units (105 px at 3×) | `:49` |
| feet below the bottom edge: hidden / holding | 35 / 15 units (105 / 45 px at 3×) | `:43-44` |
| peek tilt | 0.14 rad peak. The **whole raven** rotates about its feet by `tilt·face` | `:46,201-202` |
| peck jab starts / length | 0.55 s and 0.85 s / 0.12 s each | `:32-33` |
| tap flash | a 3×3-unit square, drawn while peck > 0.8 | `:36-37` |
| flyby start / length / cue end | 2.8 s / 1.2 s / 4.0 s | `:38-40` |
| flyby scale | far 2.5× → near 6.0× | `:26-27` |
| watchdog (destroys the window if frames stop) | cue length + 2 s | `:124-126` |

Timeline of one cue (`summons_frame`, `:164-182`):

| t (s) | peek raven | flyby raven |
|---|---|---|
| 0 – 0.3 | rises: feet y = `H + (35 − 20·ease_out_cubic(t/0.3))·3` px; x = 105 px from the side edge | — |
| 0.3 – 1.5 | holds (feet `H + 45` px); tilt `0.14·sin(π·(t−0.3)/1.2)`. **Repeat summons only** (`repeat ≥ 1`): two pecks, `peck = sin(π·(t−s)/0.12)` for s ∈ {0.55, 0.85} | — |
| 1.5 – 1.8 | sinks: rise `1 − ease_out_cubic((t−1.5)/0.3)` | — |
| 1.8 – 2.8 | gone. A `waiting` peek ends here (total 1.8 s) | — |
| 2.8 – 4.0 | — | summons only: flies the arc, scale `2.5 + 3.5·u²` (u = (t−2.8)/1.2), flapping `spread = 0.5 + 0.5·sin(20·t)`, no tilt, no peck |

- **Peck geometry:** the head moves +3, +1 units and grows 15 % about its pivot (3.4). The flash is centred on the beak tip after that transform, mirrored by facing (`sprite_raven.rs:193-208`, `summons.rs:186-189`). Its colour is `huginn_active` at α = peck (`:207-213`).
- **Flyby arc** (`:55-58`): points `(inset from the side edge, height above the bottom edge)` in px, **not scaled**: (−80,320) (40,300) (120,250) (190,180) (240,110) (275,40) (295,−30) (305,−110). The path is linear between points with equal time per segment (u·7 segments) (`:63-77`). x = `W − a` (bottom-right) or `a` (bottom-left); y = `H − b`. The raven enters off the side, clips the corner and leaves below the bottom edge. While on screen it never goes more than 360 px from either edge.
- **Easing:** `ease_out_cubic(t) = 1 − (1−t)³` (`crates/yggd/src/perch.rs:28-31`).

---

## 4. Layout and scaling

### 4.1 The band

| value | default | ref |
|---|---|---|
| band height `pad` | 96 px | `crates/ygg-core/src/config.rs:23`, `config/config.example.toml:7` |
| branch height | `floor(pad/2)` = 48; the branch top is at band y 48 | `crates/yggd/src/draw/branch.rs:17-24` |
| headroom | the top half (48 px) | |
| band width | the terminal window's width | `crates/ygg-core/src/geometry.rs:14-21` |
| band top | the window's top edge + `offset_y` (default 0) | `geometry.rs:24-26` |

- **Terminal padding:** the terminal itself gets top padding equal to `pad` (bottom 14), so no text is drawn under the band (`ghostty/ygg-ghostty:13`). The band must be exactly that padding: the band is the padding.
- **Desktop surface:** the drawing surface runs from the monitor top down to the band bottom, so it also covers the bar for flights (section 6, flight lanes). A port without a bar only needs the band.

### 4.2 Raven placement and size

- **Feet:** Huginn at x = 0.3·w, Muninn at x = 0.7·w. y = perch line(x) + 2 (3.1).
- **Scale:** **1 unit = 1 px** at the perch (`docs/art-format.md:32`); nothing is scaled in the perch scene.
- **Size:** with the shipped art each raven reaches `half_span` 31 units either side of its feet and is 32 units tall. These metrics are computed from the parts: the widest `|origin.x|` or `|origin.x + width|`, + 1, and the most negative `origin.y` (`sprite_raven.rs:180-191`).
- **Fit:** standing on the shipped branch (perch line ≈ 32 px above the band bottom, so feet near band y ≈ 66), a 32 px raven reaches to about y 34 and stays inside the 96 px band.
- **Width:** the layout follows the width live. Home x is recomputed every frame from w, and the branch is re-tiled when w changes (`raven.rs:258`, `branch.rs:208-212`).

### 4.3 Branch tiling (`crates/yggd/src/draw/sprite_branch.rs:32-55`)

Three slices, each 96 px tall and drawn with its bottom on the band bottom: `tip.png` 351 px wide, `middle.png` 280 px, `base.png` 178 px. Layout for width w:

1. The base is right-aligned at `w − 178`. If w < 178, the base is cropped from its left.
2. `left = w − 178`. If `left ≤ 351`, the tip alone fills it, cropped from **its left** (the source starts at `351 − left`).
3. Otherwise `n = ceil(left/280) − 1` whole middle tiles are laid leftward from the base, and the tip fills the remaining `rest = left − n·280` (always in (0, 280]), again cropped from its left.

Every seam is one the art was drawn for: tip→middle, middle→middle or middle→base. Only the leftmost piece is ever cropped. Example: w = 950 → base at 772, left 772, n = 2 tiles at 212 and 492, tip shows its right 212 px.

**Polylines:**
- Each slice carries a `centreline` (vein and rune path) and a `perch` line (where feet rest), in slice-local x, with y measured upward-negative from the image bottom (`docs/art-format.md:53-61`).
- Each piece's segment is clipped to its source range, shifted to band x and converted with `y = band_bottom + py`.
- The pieces are joined left to right. Each later piece's first point is nudged 0.001 px right so x stays strictly increasing (`sprite_branch.rs:83-126`).

The manifest's branch `height` (48) is validated but unused. The band split always comes from `pad` (`crates/yggd/src/art.rs:45-52`).

---

## 5. The art

### 5.1 Files (`assets/art/`, manifest `assets/art/parts.json`, format `docs/art-format.md`)

All files are 8-bit RGBA PNGs. Draw everything **nearest-neighbour**. The ravens have no anti-aliased edges: the reduce step cut alpha at 128, so it is 0 or 255 (`tools/art/README.md`, "reduce").

Huginn, with units feet-relative and facing right (from `assets/art/parts.json`):

| z | part | size | origin | pivot | masks |
|---|---|---|---|---|---|
| 0 | tail | 21×7 | (−30, −8) | (−14.36, −7.08) | accent `tail_accent.png` |
| 1 | wing_far | 36×15 | (−26, −24) | (4.81, −18.65) | — |
| 2 | legs | 11×5 | (−4, −4) | (0.43, −3.99) | — |
| 3 | body | 38×21 | (−21, −25) | (0.47, −13.37) | — |
| 4 | head | 22×17 | (7, −32) | (12.21, −20.19) | eye `head_eye.png`, accent `head_accent.png` |
| 5 | wing_near | 36×15 | (−24, −23) | (6.81, −17.65) | accent `wing_near_accent.png` |

Huginn's beak tip is (28.97, −25.94).

Muninn has the same z order with different art:

| part | size | origin | pivot | masks |
|---|---|---|---|---|
| tail | 18×7 | (−30, −8) | (−15.64, −7.11) | none |
| wing_far | 34×17 | (−24, −25) | (4.87, −19.25) | none |
| legs | 10×5 | (−3, −4) | (−0.03, −3.21) | none |
| body | 39×22 | (−23, −25) | (0.02, −13.17) | none |
| head | 22×18 | (7, −32) | (12.12, −20.43) | eye only |
| wing_near | 34×17 | (−22, −24) | (6.87, −18.25) | accent |

Muninn's beak tip is (28.84, −25.34).

The parts are drawn in ascending z: tail, far wing, legs, body, head, near wing (`crates/yggd/src/art.rs:14,230`). `wing_far` is the near wing darkened and offset by (−2, −1) (`tools/art/README.md`, "assemble").

### 5.2 Palette

Theme roles come from Omarchy's `$HOME/.local/state/omarchy/current/theme/colors.toml`, which is reloaded live on change. Any missing key falls back to the cybr value (`crates/yggd/src/theme.rs`, `crates/ygg-core/src/palette.rs:55-88`).

| role | colors.toml key | cybr value | used by the sprite build? |
|---|---|---|---|
| `huginn_active` | `accent` | `#EA0026` | yes: Huginn flood and halo, thinking runes, the summons tap flash |
| `muninn_active` | `green` | `#00FF41` | yes: Muninn flood and halo, memory_read runes |
| `vein_idle` | mix(`background`, `muted` `#4A5C91`, 0.7) | ≈ `#354269` | yes: veins, nodes, idle runes |
| `vein_active` | `cyan` | `#00C5D5` | yes: tool pulses |
| `error` | `yellow` | `#FCD800` | yes: error flicker |
| `sweep` | `bright_foreground` | `#C2C5CE` | yes: complete sweep |
| `branch_body`, `bark` | `background`, `lighter_background` | `#05070D`, `#1F273F` | no (procedural branch only) |
| `raven_body`, `feather_edge` | `dark_background`, `dark_foreground` | `#030408`, `#3A3C46` | no (procedural raven only) |
| `huginn_idle`, `muninn_idle` | `selection`; mix(`background`, `green`, 0.2) | `#5F0214`; ≈ `#043917` | no (procedural raven only) |

The art's own fixed palette has 16 entries (`tools/art/palette.json`). Two of them are reserved for the masks: eye `#ff0040` and accent `#00b8cc`, a cyan dimmed slightly so it does not fight the theme green (`docs/design/raven-art.md:95`). The branch uses its bark subset (`tools/art/palette_branch.json`).

### 5.3 Masks and the theme flood (`crates/yggd/src/draw/sprite_raven.rs:33-159`)

- **Mask files:** an `*_eye.png` or `*_accent.png` mask is the same size as its part. Alpha 255 marks a mask pixel. The part PNG already shows those pixels in the art colours: red eye, cyan accent.
- **At glow 0:** the art is drawn unchanged, with no theme colour at all.
- **At glow g > 0:** after blitting the part, inside the same part transform:
  1. **Halo (phosphor bloom), for each mask (eye first, then accent):**
     - Paint the **far ring** in the raven's active colour at α `0.2·g`. The far ring is the pixels at Chebyshev distance 2 from the mask and not within 1.
     - Then paint the **near ring** at α `0.45·g`: the pixels at Chebyshev distance 1, off the mask.
     - The rings are filled squares, so diagonals count. They may spill outside the silhouette.
     - Skip a ring whose alpha is below 1/255.
     - The rings are precomputed once per mask as coverage images with a 2-unit margin (`:43-83`).
  2. **Flood:** the active colour at α `min(g, 1)`, using the mask as the alpha mask. At g = 1 the mask pixels become the pure theme colour.
- **Active colour:** Muninn floods with `muninn_active`; Huginn and the summons raven flood with `huginn_active` (`:167-170`).
- **Beak:** it never glows. The pipeline puts no accent mask right of the eye.

### 5.4 Reuse

- **Reuse as-is:** every PNG under `assets/art/` plus `parts.json` (origins, pivots, z, beak tips and the branch polylines). They are platform-neutral data.
- **Re-implement (small):** the halo-ring precompute, the masked flood, the slice layout and the polyline stitching.
- **Not needed at runtime:** `tools/art/` (the ComfyUI generation pipeline; generation-time only) and the procedural skins (`procedural_raven.rs`, `procedural_branch.rs`), which are only a fallback when art is missing.
- **Scaling:** to make the band physically larger on a dense screen, scale **everything** (band height, branch slices, ravens, offsets in px such as the 64/112/260 constants) by one integer factor k. Then nearest-neighbour stays crisp and every ratio holds. The desktop runs at k = 1. The branch body is cached at the output's device scale for crispness on HiDPI (`branch.rs:138-163`).

---

## 6. Desktop-specific parts

| desktop mechanism | what it is for | refs |
|---|---|---|
| Hyprland tracking: socket2 events, plus `j/clients`, `j/monitors` and `j/activewindow` queries. Re-queried every 16 ms for 400 ms after an event or while the focused window moves, and the active window every 250 ms while an agent terminal is focused | (a) which terminal is focused: the perch shows that session and summons are skipped for it; (b) the window's position and size, so the band sits on its top padding; (c) the workspace id for the summons corner; (d) hiding when fullscreen or on a special workspace | `crates/yggd/src/tracker.rs:30-33,116-170`, `crates/ygg-core/src/geometry.rs:28-33` |
| target class `org.omarchy.agent` only | only Omarchy agent terminals get a perch; ordinary terminals are left alone | `crates/ygg-core/src/hypr.rs:5` |
| `/proc` parent walk from the hook's pid | binds a Claude session to the terminal window it runs in | `crates/ygg-core/src/procwalk.rs`, `session.rs:90-98` |
| layer-shell surfaces: empty input region, no keyboard, exclusive zone −1. Perch on layer **Top** (notifications on Overlay draw above it); summons on layer **Overlay** (above fullscreen apps) | draws over another app's window without taking input or focus | `crates/yggd/src/perch.rs:217-240,246`, `summons.rs:254` |
| perch easing: quintic ease-out over 380 ms toward the new window rect | keeps the band glued to the window during the compositor's open and move animation | `perch.rs:35-38,93-99`, `config.rs:28` |
| Ghostty padding wrapper: `--window-padding-y=<pad>,14`, only for the agent class | reserves the text-free band the art lives in | `ghostty/ygg-ghostty`, `install.sh:43-68` |
| flight lanes: hand-tuned monitor x-ranges of gaps in the bar | lets a flying raven rise out of the band into the bar gap (`fly_min_y` from 3.2), only where its full wingspan (`half_span`) fits. The default is empty: flights stay in the headroom | `config/config.example.toml:30-35`, `raven.rs:136-139,215-217` |
| multi-monitor: the perch moves to the focused window's monitor; the summons plays on the focused monitor | follow the user | `main.rs:142-165,193-208` |
| CPU-only rendering (`GSK_RENDERER=cairo`); frame timers instead of the vsync clock; sleeping until the next breath step or quirk when still | keeps the GPU free and costs almost nothing when idle | `main.rs:221`, `perch.rs:404-517` |
| frame rates: active 60, idle 30, `tool_exec` capped at 30 | battery and CPU budget | `config.rs:26-27`, `perch.rs:41,442-449` |
| Unix datagram socket, `ygg-emit` binary, systemd user unit | transport from the hooks to the renderer, and keeping the daemon running | `crates/ygg-emit`, `systemd/yggd.service` |

On a single-terminal-view platform, (a) "focused" becomes "the terminal view is the one on screen", and (c) the workspace corner rule collapses to bottom-right.

---

## 7. Suggested port order and acceptance checks

### 7.1 Order

1. **Static band.** Draw a 96-unit band at the top of the terminal view (with the terminal content padded below it), the tiled sprite branch (4.3), and both ravens at 0.3w and 0.7w on the perch line, facing each other at glow 0. This alone is the idle look. Compare it with `docs/visual-history/2026-12-03-03-paper-doll-art-fullwidth.png`.
2. **Life.** Add breathing (with the tail swing), the idle head-tilt quirks, and the vein rails, nodes and idle runes.
3. **Events.** Map hooks to events exactly as in 1.3. Reusing `ygg-emit --claude` is fine if it builds for the target; otherwise port `map_claude_hook`. Add the session store and decay (1.4) and the lead logic.
4. **States.** Add Pace, Watch, Hop, Fly and Flare with the 0.3 s beat, the glow flood and halo (5.3), lit runes, pulses, the sweep, the flicker and the ruffle.
5. **Summons.** Add the peek (3×), the flyby (2.5→6×), the cue scheduling (immediate, then +90 s, at most 3, peck only on repeats) and the `waiting` peek.
6. **Extras.** Multi-session handling, theme reload, frame-rate caps and sleeping.

### 7.2 Reference renders from the desktop code (pixel-compare targets)

```
YGGD_ART_CHECK_DIR=assets/art YGGD_ART_CHECK_OUT=<dir> cargo test -p yggd band_check -- --ignored --nocapture
YGGD_ART_CHECK_DIR=assets/art YGGD_ART_CHECK_OUT=<dir> cargo test -p yggd art_check  -- --ignored --nocapture
```

- `band_check` writes `band_{640,950,1910}_{idle,thinking}_{1,3}x.png` (`crates/yggd/src/draw/mod.rs:292-341`).
  - Each is the band after 90 fixed frames of dt = 1/30, which is deterministic thanks to the seeded RNG.
  - The background is `rgb(0.06, 0.08, 0.13)` and the cybr fallback palette is used.
  - To match: run the same 90 steps of 1/30 s from a fresh scene.
- `art_check` writes each raven at 1×, 4× and 8× with glow 0 and 1 (`crates/yggd/src/draw/sprite_raven.rs:525-584`).
- `yggd --demo` cycles idle, thinking, memory_read, tool_exec, complete, error and attention, 4 s each, on a 900 px band (`crates/yggd/src/main.rs:53-77`).

### 7.3 Behaviour checks

Manual sends:
- `ygg-emit <event> [--session S] [--pid N] [--actor A]`. Defaults: session `manual`, pid = the caller's parent.
- `--pid 1` makes a session **unbound** (no window), which always counts as not focused, so it fires cues at once.
- Equivalent raw datagram: `{"v":1,"source":"manual","session":"s1","event":"thinking","pid":1234}`.
- Hook-path test: `echo '{"hook_event_name":"PreToolUse","session_id":"s1","tool_name":"Read"}' | ygg-emit --claude` must act as `memory_read`.

| # | send (from inside the terminal so it binds, unless noted) | expect |
|---|---|---|
| 1 | nothing | both perched facing each other, breathing on a 4 s cycle, glow 0 (art colours: red eyes, cyan accents); occasional 0.9 s head tilt every 6–14 s |
| 2 | `thinking` | within one beat Huginn paces ±70 px at 55 px/s, red flood with halo; Muninn faces him half-lit green; runes red |
| 3 | `memory_read` | Muninn sways and hops, green flood; a 1.4 s flapping flight up into the headroom after each 3–6 s of hopping; Huginn watches half-lit; runes green |
| 4 | `tool_exec` | 3 cyan pulses cross left→right at 260 px/s, restarting from the left edge; both ravens half-lit, turning to face the lead pulse |
| 5 | `thinking`, then `tool_exec` within 0.3 s | Huginn finishes his beat (≤ 0.3 s), then changes mode; no snap |
| 6 | `complete` | one 0.8 s sweep; glow fades; at 3 s the session is idle |
| 7 | `error` | 3 yellow vein flashes in 0.6 s while both ravens shiver (vertical jitter, tail flick) for the same 0.6 s; idle at 3 s |
| 8 | `attention` (bound, terminal on screen) | both ravens face the viewer, wings fully spread, full flood; stays until the next event; no summons |
| 9 | `attention --session a1 --pid 1` | within ~1 s: Huginn's head (3×) rises bottom-right 105 px from the edge, tilts, sinks by 1.8 s; empty for 1 s; at 2.8 s a raven sweeps through the corner growing 2.5→6× and exits below; done at 4.0 s; **no peck** |
| 10 | keep #9 armed (send nothing else) | the same cue repeats at +90 s and +180 s, and these two **peck twice** (0.55 s and 0.85 s) with a red 3×3-unit flash on the beak; no 4th cue |
| 11 | `attention --session a1 --pid 1` twice, 6 s apart | the schedule is unchanged: still +90 s from the first |
| 12 | #9, then `thinking --session a1 --pid 1` | the repeats are cancelled |
| 13 | `waiting --session w1 --pid 1` | one peek only (1.8 s, no flyby, no peck), never repeated; the perch shows idle |
| 14 | `thinking --session x` and `tool_exec --session y`, both bound to the same terminal | the perch shows the most recent sender |
| 15 | `thinking`, then wait 180 s with no event | the perch decays to idle (`tool_exec`: 600 s) |
| 16 | `session_end` | the session is forgotten and the perch is idle |
| 17 | change the theme's `accent` | Huginn's flood, the runes and the flash recolour live; the art at rest is unchanged |
| 18 | resize the terminal across 529 / 530 / 950 px | branch: up to 529 px (178 + 351) the tip alone sits left of the base; from 530 px whole middle tiles appear; the seams never show; the ravens stay at 0.3w and 0.7w |

---

## 8. Code vs docs, and ambiguous spots

Where the docs disagree with the code, the code is what ships. Each item gives the doc, then the code.

1. **Band split.** `docs/design/yggdrasil-pet.md:135` says ~40 px of branch and ~56 of headroom. The code splits exactly `floor(pad/2)` = 48/48 (`branch.rs:17-24`), as that doc's own amendment at `:271` says.
2. **Targets.** The design says both Ghostty classes are targets (`:46`). The code only targets `org.omarchy.agent` (`hypr.rs:5`), as amended at `:264`.
3. **Summons condition.** The design fires a summons when the window "is not focused, or on a workspace that isn't visible" (`:157`). The code ignores visibility: `due_cues` takes `_visible_workspace` unused and only checks focus (`session.rs:182-190`).
4. **Peek timings.** The design says a "~1.5 s" peek with the flyby "1–2 s later". The code peeks for 1.8 s, leaves a 1 s gap and starts the flyby at 2.8 s, for 4.0 s in total (`summons.rs:28-40`).
5. **Rendering loop.** The design says `add_tick_callback` drives rendering (`:177`). The perch actually runs on glib timers and sleeps between pose changes; the tick callback is used only for the window-follow ease and the summons (`perch.rs:404-439,528-555`).
6. **Sprite sheets.** The design's Aseprite "Final art path" (`:191-194`) was replaced by the paper doll (`docs/design/raven-art.md`).
7. **Preen.** Idle "occasional preen" (design `:105`) is not implemented; the only idle quirk is the head tilt.
8. **Unknown events.** The design says they are "logged and dropped" (`:101`). The code drops them silently (`ipc.rs:51`).
9. **Source value.** `docs/protocol.md:16` gives `claude` as an example source. The code sends `claude-code` (`claude.rs:154`).
10. **`detail`.** The design says it is "shown in debug mode". Nothing reads it.
11. **Peek glow.** `glow_for(Peek)` = 0.5 (`raven.rs:63`), but the summons forces glow 1.0 through `pose_for_cue` (`raven.rs:149`) and never calls `update`. The drawn peek and flyby are at full glow.
12. **Attention when unfocused.** `raven_mode_for_state(Attention, false)` gives Perch, but the perch only ever shows the focused window's session and sets `focused_on_attention = (state == Attention)` (`perch.rs:489`). In practice `attention` in the perch always means Flare.
13. **`actor: ratatoskr`.** The protocol accepts it, but nothing draws it. As lead it matches neither raven, so both take the "other" mode (for example both Watch during thinking). The branch keeps the lead only in its repaint key.
14. **Head tilt in the two skins.** The procedural skin rotates the whole raven by `head_tilt` (`procedural_raven.rs:54`); the sprite skin rotates only the head about its pivot. Port the sprite behaviour.
15. **Unused theme colours.** The `*_idle` colours (`#5F0214`, `≈#043917`) and `raven_body`, `feather_edge`, `branch_body` and `bark` affect only the procedural fallback. With the art loaded, ravens at rest show the art's colours, and the branch body ignores the theme.
16. **Effect start time.** Effects and decay are timed by the renderer, not by the event. `PerchView.since` is computed but unused by the renderer, which keeps its own `changed_at` (`perch.rs:557-563`). The sweep and flicker therefore start when the renderer notices the change: immediately on an event, or on the next 250 ms tick for a decay. A repeated identical state (two `Stop`s) does not restart the sweep.
17. **Flight height in a lane.** With lanes, `fly_min_y = max(32 − band_top_in_surface, −30)` (`raven.rs:216`). The 32 is a bare constant; read from the context, it is the feet height just below a 30 px bar. With no lanes this branch never runs.
18. **Cue latency.** Cues are polled from the 250 ms tick at most once a second, and on window-tracker updates, not on socket events (`main.rs:174-215`). An `attention` therefore shows 0–1 s later.
