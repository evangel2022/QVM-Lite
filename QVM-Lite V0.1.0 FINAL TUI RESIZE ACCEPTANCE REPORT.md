# QVM-Lite V0.1.0 — FINAL TUI RESIZE ACCEPTANCE REPORT

**Project:** QVM-Lite
**Version:** v0.1.0
**Local path:** `E:\AI-Security\QVM-Lite`
**Engine:** DeepSeek Harness
**Date:** 2026-12-09
**Scope:** close the last open Windows TUI interaction item — real-terminal
window resize.

> Every size, frame and exit code below was produced by actually resizing a real
> console window and reading its screen buffer back. No simulated resize is
> presented as a pass.

---

## 1. Actual test environment

| Item | Value |
|---|---|
| OS | Microsoft Windows 11 企业版 (Enterprise) |
| Kernel | Windows NT 10.0.26300.0 |
| Terminal type | **conhost.exe** (classic Win32 console host), version 10.0.26100.9949 |
| Session | 17 — `console`, state **Active**, interactive desktop (`explorer.exe` running) |
| Console HWND | e.g. `0x2C0742` (real OS window, verified visible) |
| Console window at start | 120x30 cells |
| OS window rect | 993x519 px; client 960x480 px |
| Measured cell size | 8.00 x 16.00 px; chrome 33x39 px |
| CPU / toolchain | Intel Core i5-14600KF / rustc 1.100.0 |
| Binary under test | `target\release\qvm.exe` (cargo `--release`) |

### How the resize was performed (and why it is real)

The console window is a real OS window. It was resized with
`SetWindowPos` / `MoveWindow` on the console HWND; conhost reflows the console
geometry and the TUI picks it up on its next frame — the same path a human
drag-resize takes.

Each step was confirmed by reading `GetConsoleScreenBufferInfo().srWindow` back
and by capturing the screen with `ReadConsoleOutputCharacter`.

> `SetConsoleWindowInfo` was tested first and **rejected as evidence**: it
> returns `TRUE` but has no effect while another process drives the console. It
> is not used anywhere in this run.

---

## 2. Per-size acceptance results

Every requested size was hit **exactly**:

| # | Requested | Actual console | Layout tier | Result |
|---|---|---|---|---|
| 00 | start | **120x30** | Full | PASS — six panels |
| 01 | 120x30 → 100x30 | **100x30** | Full | PASS — laid out correctly |
| 02 | 100x30 → 80x24 | **80x24** | Compact | PASS — reflowed to 3-panel tier |
| 03 | 80x24 → 50x15 | **50x15** | Minimal | PASS — after fix (see §3) |
| 04 | 50x15 → 120x30 | **120x30** | Full | PASS — restored |
| 05 | 120x30 → 140x40 | **140x40** | Full | PASS — grows correctly |
| — | extra: 34x9 | **34x9** | Tiny | PASS — "terminal too small" message |
| 11 | 34x9 → 120x30 | **120x30** | Full | PASS — restored, no residue |

### Frames (real console captures)

**100x30** — full tier:

```text
┌──────────────────────────────────────────────────────────────────────────────────────────────────┐
│QVM-Lite v0.1.0  │ bell.qvma  pc 0/7  |  shot 1/1  |  READY                                       │
└──────────────────────────────────────────────────────────────────────────────────────────────────┘
┌ Assembly ──────────────────────────────┐┌ Quantum State ─────────────────────────────────────────┐
│>   0  QALLOC q0   ; QALLOC q0          ││basi amplitude                                  |a|²    │
│    1  QALLOC q1   ; QALLOC q1          ││|0⟩  1.000+0.000i                               1.0000  │
```

**80x24** — compact tier (borders snap to exactly 80 columns):

```text
┌──────────────────────────────────────────────────────────────────────────────┐
│QVM-Lite v0.1.0  │ bell.qvma  pc 0/7  |  shot 1/1  |  READY                   │
└──────────────────────────────────────────────────────────────────────────────┘
┌ Assembly ────────────────────────────┐┌ Quantum State ───────────────────────┐
│>   0  QALLOC q0   ; QALLOC q0        ││qubits 1  registers 0                 │
│    1  QALLOC q1   ; QALLOC q1        ││|0⟩  1.0000                           │
```

**50x15** — minimal tier (after the fix in §3):

```text
┌────────────────────────────────────────────────┐
│QVM-Lite v0.1.0  |  bell.qvma  |  pc 0/7  |  sho│
└────────────────────────────────────────────────┘
┌ QVM-Lite (compact) ────────────────────────────┐
│pc 0/7  |  shot 1/1  |  READY                   │
│next: QALLOC q0                                 │
│src: QALLOC q0                                  │
│probabilities: 1.000 0.000                      │
└────────────────────────────────────────────────┘
R run  S step  P pause  E example  H help  Q quit
```

**34x9** — tiny tier:

```text
┌────────────────────────────────┐
│QVM-Lite                        │
│terminal too small - enlarge the│
│window                          │
│current size: 34x9 (need at     │
│least 40x12)                    │
│Q: quit                         │
└────────────────────────────────┘
```

**140x40** — grown full tier, then `R` produced real measurement output; `H`
rendered the help overlay over the panels.

### Behaviour checks

| Check | Result |
|---|---|
| Layout updates promptly after each resize | **PASS** — one frame, no lag observed |
| Six panels correct at Full sizes | **PASS** — 120x30, 140x40 |
| Graceful degradation (Compact / Minimal / Tiny) | **PASS** — 80x24, 50x15, 34x9 |
| No panic at any size | **PASS** — `alive: True` after every step |
| Large-window layout fully restored | **PASS** — 120x30 and 140x40 |
| `S` (step) after resizes | **PASS** |
| `R` (run) after resizes | **PASS** — real histogram |
| `P` (pause/continue) after resizes | **PASS** |
| `H` (help) after resizes | **PASS** — overlay renders |
| `Q` (quit) after resizes | **PASS** — exit code **0** |
| Residue / misalignment / flicker / crash / hang | **none** (see §5 scan) |

---

## 3. Problems found and fixed

### Defect: minimal tier rendered an empty header box

**Symptom (first real run, 80x24 → 50x15):** a stray empty bordered box appeared
above the compact panel:

```text
┌────────────────────────────────────────────────┐
└────────────────────────────────────────────────┘     <-- empty frame, no content
┌ QVM-Lite (compact) ────────────────────────────┐
│pc 0/7  |  shot 1/1  |  READY                   │
```

**Root cause:** the minimal tier split its area with percentages
`[15, 70, 15]`. At 15 rows that gives the header **2 rows**; at the 40x12 minimum
it gives **1 row**. `ui::draw_header` needs 4 rows (border + 2 text lines +
border), so it drew nothing legible, leaving an empty frame.

This was invisible to every pre-existing test — `TestBackend` assertions only
checked `header.height > 0` — and only became apparent when the tier was painted
over a previous larger frame in a real console.

**Fix** (`crates/qvm-tui/src/layout.rs`, `crates/qvm-tui/src/ui.rs`):

- the minimal tier now reserves a fixed **3 rows** for the header
  (`Constraint::Length(3)`), with `Min(5)` for content and `Length(2)` for the
  footer, instead of percentages;
- a dedicated one-line header `draw_header_compact()` is drawn in that space
  (product name, version, program name, status), so the 3 rows are actually used
  rather than blank;
- the now-unused percentage helper `split_vertical` was removed.

**Verified fixed** in the real console: 50x15 now shows the one-line header plus
the compact panel, and the empty frame is gone.

### No other defects

No flicker, crash, hang, panic or character residue was observed in any of the
runs. Two earlier rendering defects (wide `▶` cursor marker, ambiguous-width
`—`/`→` residue) were fixed in the preceding gate and did not reappear.

---

## 4. Regression tests

New file: **`crates/qvm-tui/tests/minimal_layout_acceptance.rs`** (4 tests)

| Test | What it locks in |
|---|---|
| `minimal_tier_header_is_tall_enough_to_be_legible` | every minimal size (50x15, 40x12, 69x24, 60x14) reserves ≥3 header rows, ≥5 content rows, and header/content don't overlap |
| `minimal_tier_has_no_empty_frame_and_no_wasted_rows` | row 0 = header top border, row 1 = header text, row 2 = header bottom border, row 3 = content panel border |
| `shrinking_after_a_larger_frame_leaves_no_artefacts` | draw at 120x30 then shrink to 50x15: stale Full-tier panel titles gone, exactly 2 top borders, no row exceeds the width |
| `repeated_tier_transitions_stay_consistent` | walks 120x30 → 100x30 → 80x24 → 50x15 → 34x9 → 50x15 → 80x24 → 120x30 → 140x40, asserting width correctness and no panic |

Also re-run (pre-existing): `resize_acceptance.rs` (2), `rendering_acceptance.rs`
(4), and all 32 `qvm-tui` unit tests.

### Full suite

```text
cargo test --workspace
  28 suites, 315 tests, 0 failures
```

(Was 311; +4 new minimal-layout tests.)

### Static gates

```text
cargo build --workspace --release --locked   Finished, no warnings
cargo fmt --all -- --check                   exit 0
cargo clippy --all-targets -- -D warnings    no errors, no warnings
```

---

## 5. Terminal restoration after exit

```text
exit code                     : 0
console input mode after exit : 0x01F7
  ENABLE_LINE_INPUT           : True
  ENABLE_ECHO_INPUT           : True
  ENABLE_PROCESSED_INPUT      : True
console window after exit     : 120x30
```

`0x01F7` is the normal cooked-mode value (identical to the pre-TUI value
recorded in the earlier gate run), so raw mode was fully undone and typed input
behaves normally again.

### Automated residue scan

`docs/evidence/scan_residue.py` parsed all 12 captured frames and checked:

- no row longer than the window width (no overflow);
- no unexpected glyph (only ASCII plus `│ ─ ┌ ┐ └ ┘ ├ ┤ █ ² ⟩`);
- correct panel set per tier.

```text
sections analysed: 12
  00-startup-120x30          120x30  panels: Assembly, Quantum State, Measurement, Execution Trace
  01-resize-to-100x30        100x30  panels: Assembly, Quantum State, Measurement, Execution Trace
  02-resize-to-80x24          80x24  panels: Assembly, Quantum State, Measurement
  03-resize-to-50x15          50x15  panels: QVM-Lite (compact)
  04-restore-to-120x30       120x30  panels: Assembly, Quantum State, Measurement, Execution Trace
  05-grow-to-140x40          140x40  panels: Assembly, Quantum State, Measurement, Execution Trace
  06-step-after-resizes      140x40  panels: Assembly, Quantum State, Measurement, Execution Trace
  07-run-after-resizes       140x40  panels: Assembly, Quantum State, Measurement, Execution Trace
  08-pause-after-resizes     140x40  panels: Assembly, Quantum State, Measurement, Execution Trace
  09-help-after-resizes      140x40  panels: Assembly, Quantum State, Measurement, Execution Trace, Help
  10-tiny-window              34x9   panels: -
  11-back-to-120x30          120x30  panels: Assembly, Quantum State, Measurement, Execution Trace

PASS: no residue, no overflow, only single-width glyphs in every frame
```

---

## 6. Evidence files

| Path | Contents |
|---|---|
| `docs/evidence/tui-window-resize-real.log` | **primary evidence** — 63 KB, all 12 real-console frames + resize records + exit/terminal state |
| `docs/evidence/scan_residue.py` | automated residue/overflow/glyph scanner |
| `docs/evidence/ResizeAcceptance.Program.cs` | the real-window resize driver |
| `docs/evidence/TuiProbe.Program.cs` | key-injection / capture driver (previous gate) |
| `docs/evidence/RestoreProbe.Program.cs` | terminal-restoration driver |
| `docs/evidence/tui-real-terminal.log` | previous gate: 7 frames, bell.qvma |
| `docs/evidence/tui-real-terminal-ghz.log` | previous gate: ghz.qvma |
| `docs/evidence/tui-terminal-restore.log` | previous gate: console-mode evidence |
| `crates/qvm-tui/tests/minimal_layout_acceptance.rs` | new regression tests |
| `docs/VALIDATION.md` §6.1 | updated with the verified resize table |

Reproduce:

```powershell
cargo build --release --locked -p qvm-cli
# driver lives in docs/evidence; build it as a .NET console app and run in an
# interactive desktop console session:
#   ResizeAcceptance.exe target\release\qvm.exe tui examples\bell.qvma
#   → resize_acceptance.log
python docs\evidence\scan_residue.py   # point it at the log first
```

---

## 7. Final conclusion

### **PASS**

Real-terminal window resizing was performed and verified on Windows 11 x86_64
(conhost, session 17):

- every required size was reached **exactly** (120x30 → 100x30 → 80x24 → 50x15
  → 120x30, plus 140x40 and 34x9);
- all four layout tiers rendered correctly, with graceful degradation and full
  restoration;
- run / step / pause / help / quit all still worked after the resizes;
- no panic, hang, crash, residue or misalignment in any frame;
- exit code 0 and the terminal was fully restored (`0x01F7`, line input, echo,
  processed input).

One genuine defect was found by this run — the minimal tier's empty header box —
and was fixed with a matching regression suite; the full workspace suite is
green at **315 tests**.

The previously open item "interactive window resize" is now **closed**. The
remaining unverified items for V0.1.0 are **Linux and macOS**, which stay
**NOT VERIFIED** because the remote repository is empty and pushing was out of
scope.

No remote Git operation, commit, push, release, or visibility change was
performed.
