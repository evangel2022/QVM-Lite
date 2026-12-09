# QVM-Lite TUI Design

**The interactive terminal interface — normative where marked, descriptive otherwise.**

This document describes the design of the QVM-Lite terminal user interface
(crate `qvm-tui`, started by `qvm tui`): the technology stack, the panel model,
the key map, the responsive layout tiers, the update model, the terminal
lifecycle and the testability approach.

Statements using **MUST**, **MUST NOT**, **SHOULD** and **MAY** are normative
per [RFC 2119](https://www.rfc-editor.org/rfc/rfc2119); the rest describes the
reference implementation in `qvm-tui` 0.1.0.

## Table of contents

- [1. Goals and non-goals](#1-goals-and-non-goals)
- [2. Technology](#2-technology)
- [3. Architecture](#3-architecture)
- [4. The panel model](#4-the-panel-model)
- [5. Key map](#5-key-map)
- [6. Layout tiers](#6-layout-tiers)
- [7. Panel contents](#7-panel-contents)
- [8. Colour and typography](#8-colour-and-typography)
- [9. Update model](#9-update-model)
- [10. Terminal lifecycle](#10-terminal-lifecycle)
- [11. Error handling](#11-error-handling)
- [12. Testing strategy](#12-testing-strategy)
- [13. Accessibility and small terminals](#13-accessibility-and-small-terminals)
- [14. Known limitations](#14-known-limitations)
- [Appendix A: rendered frame](#appendix-a-rendered-frame)
- [Appendix B: help overlay](#appendix-b-help-overlay)

---

## 1. Goals and non-goals

### Goals

1. **Show the truth.** Every number displayed comes from the real VM: the state
   vector from `qvm_core::StateVector`, the live register bindings from
   `QuantumMachine`, the measurement counts from `OutcomeCounts`, the trace from
   `Trace`. The TUI never fabricates, smooths or caches a statistic.
2. **No simulation logic in the UI.** The TUI drives the same `Vm` the CLI
   drives. Keys call `Vm::step`, `Vm::reset_shot` and `Vm` accessors; there is no
   second implementation of gates, measurement or the shot loop.
3. **Readable at any size.** From a 140×45 terminal down to 20×5, the UI **MUST**
   render without panicking and **SHOULD** stay useful.
4. **Never damage the terminal.** Raw mode, alternate screen and the hidden
   cursor **MUST** be undone on every exit path, including panics.
5. **Testable headlessly.** Layout and rendering **MUST** be pure functions of
   application state so they can be exercised with Ratatui's `TestBackend` in
   CI without a TTY.

### Non-goals

- **Not an editor.** There is no source editing, syntax completion, cursor or
  file saving. Programs are written in a text editor and loaded from disk.
- **Not a debugger with breakpoints.** Stepping is instruction-by-instruction;
  there are no conditional breakpoints, watch expressions or call stacks.
- **Not a charting library.** Histograms are rendered as block characters with
  the ten most frequent outcomes; there are no axes, tooltips or export.
- **Not remote.** There is no client/server split; the TUI runs in one process
  on one machine.

## 2. Technology

| Layer | Choice | Version |
|---|---|---|
| Terminal widget library | [`ratatui`](https://crates.io/crates/ratatui) | 0.29 |
| Terminal backend, input and raw mode | [`crossterm`](https://crates.io/crates/crossterm) | 0.28 |
| Language | Rust | edition 2021, MSRV 1.86 |
| Rendering target | Crossterm backend writing to `stdout` | — |

Both are declared once in the workspace `Cargo.toml`
(`[workspace.dependencies]`) and consumed by `qvm-tui` with `workspace = true`.
`qvm-cli` links `qvm-tui` only to serve the `qvm tui` subcommand; the execution
paths of `assemble`, `run`, `exec`, `inspect` and `examples` never touch the
TUI.

Drawing uses `Frame::area()` for the terminal rectangle, `Layout` with
`Length`/`Percentage`/`Min` constraints, and the `Block`, `Borders`, `Paragraph`,
`Table`, `Row`, `Cell`, `Line`, `Span`, `Style`, `Modifier`, `Clear` and `Wrap`
widgets.

## 3. Architecture

```text
            ┌─────────────────────────────────────────────┐
  stdin ──▶ │ crossterm Event::Key  ──▶ App::translate_key │
            └──────────────────────┬──────────────────────┘
                                   │ Key
            ┌──────────────────────▼──────────────────────┐
            │ app::App                                    │
            │  programs: Vec<LoadedProgram>               │
            │  active: usize, mode: RunMode               │
            │  vm: qvm_core::Vm          ← the only core  │
            │  show_help, scrolling, log, frames          │
            └───────┬──────────────────────────┬──────────┘
                    │ &App (read)              │ Vm calls
            ┌───────▼────────┐        ┌────────▼──────────┐
            │ ui::draw(Frame)│        │ qvm_core::Vm      │
            │  layout::compute│       │  step/run/reset   │
            └───────┬────────┘        └───────────────────┘
                    │ buffer
            ┌───────▼────────┐
            │ terminal backend│ ──▶ stdout
            └────────────────┘
```

Module responsibilities:

| Module | Responsibility | Terminal dependency |
|---|---|---|
| `app` | Loading programs, key handling, run/step/pause state machine, bookkeeping | none (tests use `Key` values) |
| `layout` | Pure function `(width, height) -> Rect` per panel and the tier choice | Ratatui `Rect` only |
| `ui` | Widgets, palette, help overlay | `ratatui::Frame` |
| `terminal` | Raw mode, alternate screen, event loop, restoration, `run_cli` | crossterm + ratatui backend |

Key design rule: **`app` and `layout` do not import terminal types.** `layout`
only computes rectangles, and `app` only maps logical `Key` values to actions.
`terminal` is the only module that touches the real terminal.

### Application state

`App` holds:

```text
programs      Vec<LoadedProgram>   -- user file (if any) + the four built-ins
active        usize                -- index of the current program
vm            qvm_core::Vm         -- rebuilt on program switch / restart
mode          RunMode              -- Idle | Running | Paused
show_help     bool
assembly_scroll  usize             -- Up/Down scroll offset
compact_trace    bool              -- T toggles the trace rendering
message       Option<String>       -- last error, shown in the footer
seed          Option<u64>          -- session seed for every rebuilt VM
log           Vec<String>          -- bounded (100) event log
frames        u64                  -- frames drawn
terminal      (u16, u16)           -- last drawn size
```

`RunMode::Idle` displays `READY`, `Running` displays `RUNNING`, `Paused`
displays `PAUSED`. Switching examples or pressing `B` rebuilds the VM and
returns to `Idle`.

`LoadedProgram` carries the display name, the origin (`File`, `BytecodeFile`,
`Builtin`), the assembly text used by the Assembly panel, the assembled
`Program`, and assembly warnings.

The four built-in examples are embedded with `include_str!` from
`examples/superposition.qvma`, `bell.qvma`, `ghz.qvma` and
`teleportation.qvma`, in that order. `qvm tui <file>` prepends the user's file,
so `E` cycles through it first and then the built-ins.

## 4. The panel model

The interface is composed of **six regions**:

| # | Panel | Title | Purpose |
|---|---|---|---|
| 1 | Header | *(none)* | Title, version, program name, status line, current instruction, qubit count |
| 2 | Assembly | `Assembly` | Instruction listing with program-counter marker and source comments |
| 3 | Quantum State | `Quantum State` | Basis states, amplitudes and probabilities |
| 4 | Measurement | `Measurement` | Outcome histogram of the accumulated shots |
| 5 | Execution Trace | `Execution Trace` | Most recent executed instructions |
| 6 | Footer | *(none)* | Key help and the last error message |

Panel titles are rendered in the accent colour inside the top border. All
panels use the standard `Block::bordered()` frame in the dim colour, except the
header, whose border is in the accent colour.

Priority order when space is short (highest first): header -> footer -> assembly
-> quantum state -> measurement -> execution trace. The trace is the first panel to
go, because it is the most verbose and the least useful while paused.

## 5. Key map

Keys are matched **case-insensitively** and only on key *press* events
(`KeyEventKind::Press`); key release and repeat events are ignored.

| Physical key | Logical `Key` | Action |
|---|---|---|
| `R` / `r` | `Run` | Run the program to completion for all queued shots |
| `S` / `s` | `Step` | Execute one instruction; when the shot has halted, start the next shot |
| `P` / `p` | `PauseToggle` | Pause a running simulation / resume a paused one (from idle, start running) |
| `E` / `e` | `NextExample` | Switch to the next program (wrapping), restart the VM |
| `H` / `h` / `?` | `Help` | Toggle the help overlay |
| `B` / `b` | `Restart` | Rebuild the VM for the current program, back to instruction 0 |
| `T` / `t` | `ToggleTrace` | Toggle the compact one-line trace format |
| `↑` | `Up` | Scroll the assembly panel up by one line |
| `↓` | `Down` | Scroll the assembly panel down by one line |
| `Q` / `q` / `Esc` | `Quit` | Leave the event loop and restore the terminal |
| *(anything else)* | `Other` | Ignored |

Notes:

- `H` is bound to help, not to "halt"; there is no halt key because `HALT` is a
  program instruction.
- The footer advertises `R S P E H Q` only; `B`, `T`, `↑`/`↓` and `?` are
  documented in the `H` overlay.
- Scrolling does not wrap and is clamped to `0..=lines-1`.
- `Esc` quits; it does not cancel the help overlay. Press `H` again to close it.

## 6. Layout tiers

The layout is a pure function of the terminal size, exposed as
`layout::tier_for(width, height)` and `layout::compute(area)`.

### 6.1 Tier selection

| Tier | Condition (width AND height) | Panels shown |
|---|---|---|
| `Full` | `width ≥ 100` and `height ≥ 30` | header, assembly, quantum state, measurement, execution trace, footer |
| `Compact` | `width ≥ 70` and `height ≥ 20` | header, assembly, quantum state (compact), measurement, footer |
| `Minimal` | `width ≥ 40` and `height ≥ 12` | header, compact status panel, footer |
| `Tiny` | otherwise | a single message in the whole area |

Constants: `FULL_MIN = (100, 30)`, `COMPACT_MIN = (70, 20)`,
`MINIMAL_MIN = (40, 12)`, `TINY_MIN = (24, 6)`.

Tier selection checks `Full`, then `Compact`, then `Minimal`, then falls back to
`Tiny`. `TINY_MIN` documents the size below which nothing is rendered; the
`Tiny` tier is selected for any size that fails `MINIMAL_MIN`, including sizes
smaller than `TINY_MIN`.

### 6.2 Full layout

```text
rows  = [ Length(3)   header
          Min(10)     body
          Length(2)   footer ]

body  = vertical [ 62%  upper
                    38%  trace ]

upper = horizontal [ 42%  assembly
                      58%  right ]

right = vertical   [ 55%  quantum state
                     45%  measurement ]
```

Nothing in the full layout is below one row: an assembly panel of 42% of the
width and 62% of the body height, and so on.

### 6.3 Compact layout

```text
rows  = [ Length(3)   header
          Min(6)      body
          Length(2)   footer ]

body  = horizontal [ 50%  assembly
                     50%  right ]

right = vertical   [ 60%  quantum state (compact form)
                     40%  measurement ]
```

The execution-trace panel is dropped entirely (its rectangle has zero size).

### 6.4 Minimal layout

```text
rows = [ 15%  header (status line)
         70%  compact status panel
         15%  footer ]
```

### 6.5 Tiny layout

The whole area is one bordered paragraph:

```text
┌──────────────────────────────────────────┐
│ QVM-Lite                                 │
│ terminal too small — enlarge the window  │
│ current size: 20x5 (need at least 40x12) │
│ Q: quit                                  │
└──────────────────────────────────────────┘
```

The application keeps running so that the terminal can be enlarged again.

## 7. Panel contents

### 7.1 Header

The header is a bordered `Length(3)` block: one content row between the top and
bottom border. `ui::draw_header` puts the title, version, program name and status
line on that row; the `state` / `current` / `qubits` line it also builds does not
fit inside a three-row block in the 0.1.0 layout and is not visible. The visible
row is:

```text
QVM-Lite v0.1.0  │ bell   pc 5/7  |  shot 1/1  |  READY
```

| Field | Source |
|---|---|
| Title and version | `env!("CARGO_PKG_VERSION")` |
| Program name | `program().name` |
| `pc n/N` | `VmState::pc()` and `program.instructions.len()`; `-` when halted |
| `shot k/K` | `vm.shot() + 1` and the queued shot count |
| Mode | `RunMode::label()` — `READY`, `RUNNING`, `PAUSED` |
| `state` | Built but not visible in 0.1.0 (`VmState::name()` uppercased — `READY`, `HALTED`, `FAILED`) |
| `current` | Built but not visible in 0.1.0 (`Vm::current_instruction()`, or `—`) |
| `qubits` | Built but not visible in 0.1.0 (`vm.snapshot().qubits`) |

### 7.2 Assembly

One line per instruction:

```text
▶   5  MEASURE q1, r1   ; MEASURE q1, r1
  ^   ^   ^             ^
  |   |   |             source comment (from the source map, ≤ 48 chars)
  |   |   instruction text (disassembly of the encoded instruction)
  |   instruction index, width 3
  marker: "▶" on the current pc, two spaces otherwise
```

- The current instruction is drawn in bold warning colour; other lines in the
  normal text colour.
- Source comments come from the source map: the record for instruction `i`
  gives a 1-based line number, which indexes the stored source text. Comments
  longer than 48 characters, or on blank lines, are omitted.
- Loading a `.qbc` file (which has no source text) produces a listing with the
  encoded text only.
- If the program is empty, the panel shows `(program is empty)`.
- `↑`/`↓` scroll the panel; the offset is clamped so the panel cannot scroll
  past the last line.

### 7.3 Quantum State (full form)

A three-column table:

```text
basis                amplitude       |a|²
|00⟩                 +0.707+0.000i   0.5000
|11⟩                 +0.707+0.000i   0.5000
```

- One row per basis state whose probability exceeds `1e-12`, up to 64 rows,
  in ascending basis index.
- `basis` is formatted most-significant-first: `q_{n-1}` is the leftmost digit.
- The columns are `Length(n+3)`, `Min(10)` and `Length(8)`.
- With no qubits allocated the panel reads
  `no qubits allocated yet — press S to start`.

Compact form (Compact tier) is a paragraph instead of a table:

```text
qubits 2  registers 2
|00⟩  0.5000
|11⟩  0.5000
```

with at most 8 basis lines above a `1e-9` threshold.

### 7.4 Measurement

```text
  1024 shots   2 outcome(s)
  00 ████████████████████████████████      512 (50.00%)
  11 ████████████████████████████████      512 (50.00%)
```

- The header line shows `OutcomeCounts::total()` and `distinct()`.
- At most the **10** most frequent outcomes are listed, sorted by descending
  count and then by bit string.
- The bar is scaled to the most frequent outcome and sized from the panel width
  (`width - 30`, minimum 4 columns).
- With no measurements yet the panel reads
  `no measurements yet — press R to run`, plus the classical registers of the
  last shot if there was one.

### 7.5 Execution Trace

- Full form: `StepRecord::render()` lines, e.g.
  `#4      @4    MEASURE q0, r0           M -> 1 (r0 = 1 (p=0.500))`.
- Compact form (after `T`): `pc`, status marker and instruction only.
- Status markers and colours:

| Status | Marker | Colour |
|---|---|---|
| `Ok` | `.` | normal text |
| `Branch` | `>` | accent |
| `Measured` | `M` | warning |
| `Halt` | `#` | good |
| `Error` | `!` | bad |

### Glyph policy: ASCII-only markers

All glyphs the TUI writes into a panel are **one terminal cell wide**. Ratatui
measures text with `unicode-width`, but real terminal hosts (Windows conhost and
Windows Terminal) advance the cursor differently for East-Asian *ambiguous-width*
glyphs such as `—`, `▶`, `→`, `↑` and `⚠`. That mismatch caused two visible
defects during the V0.1.0 real-terminal acceptance run:

* the assembly cursor marker `▶` is two cells wide, so every instruction line
  shifted by one column whenever the cursor moved;
* replacing `no measurements yet — press R to run` with the shorter
  `  1 shots   1 outcome(s)` left a stray character behind.

Both are fixed by using ASCII markers (`>`, `.`, `M`, `#`, `!`, `->`) and ASCII
text in panel strings. Box-drawing characters (`│`, `─`, `┌`, ...), the block
element `█` used for the histogram, `|a|²` and the ket bracket `⟩` are
single-width in the supported terminals and are kept.
`crates/qvm-tui/tests/rendering_acceptance.rs` enforces the policy.



- The most recent records are shown, filling the panel height (`height - 2`).
- With no records the panel reads `execution trace is empty — press S to step`.
- The ring buffer retains up to 4096 records in a TUI session; older records are
  dropped before display.

### 7.6 Footer

A single row of key hints:

```text
R run  S step  P pause  E example  H help  Q quit
```

If the last action produced an error, the footer appends `⚠ <message>` in the
bad colour. The footer has a dark background that sets it apart from the panels.

### 7.7 Help overlay

`H` toggles a centred modal overlay (`Clear` + bordered paragraph) of at most
70×18 cells:

```text
QVM-Lite keyboard help

  R          Run the program (all queued shots)
  S          Step one instruction
  P          Pause / continue
  E          Switch to the next example program
  H  or  ?   Toggle this help
  B          Restart the current program
  ↑ / ↓      Scroll the assembly panel
  T          Toggle compact trace
  Q  or Esc  Quit and restore the terminal

Every number shown comes from the real VM state.
QVM-Lite is a classical state-vector simulator.
```

The last two lines are deliberate: the interface states the simulator caveat in
product, not only in documentation.

## 8. Colour and typography

The palette is a restrained dark-terminal palette using 24-bit RGB values.

| Role | Colour | Typical use |
|---|---|---|
| `ACCENT` | `#5EC8F0` | Titles, basis states, key letters, branch status |
| `GOOD` | `#7ED37E` | Halt status, `RUNNING` mode |
| `WARN` | `#F0C85E` | Current instruction, `PAUSED` mode, measurements |
| `DIM` | `#808894` | Borders, secondary text, `READY` mode |
| `TEXT` | `#D8DEE9` | Primary text |
| `BAD` | `#F06C6C` | Errors |
| `BAR` | `#4E9AD9` | Histogram bars |
| footer background | `#1B1F26` | Footer strip |
| help background | `#12151A` | Help overlay |

Bold weight marks titles and the current instruction. Status is conveyed by the
**text** (`READY`/`RUNNING`/`PAUSED`, `.>M#!`) as well as by colour, so a
monochrome or colour-blind terminal still conveys the state.

## 9. Update model

The event loop is a **fixed-cadence polled loop**, not a background thread:

```text
loop {
    app.tick();                                  // advance an animated run
    session.draw(app);                           // full redraw
    if poll(16ms) { match read() {
        Key(press) => translate -> handle_key -> maybe Quit
        Resize(..) => ignored; next draw re-reads the size
        _          => ignored
    }}
}
```

- The redraw rate is bounded by a 16 ms poll timeout (≈ 60 fps).
- `App::tick` only advances the simulation in `RunMode::Running`, at most once
  per 16 ms, executing `steps_per_tick` instructions (1 by default).
- `R` is synchronous: it runs every queued shot to completion before the next
  frame is drawn. For a large multi-shot session this blocks the UI until the
  run finishes. Pressing `S` afterwards walks through shots one instruction at a
  time. A TUI session queues one shot by default; the shot count is a field on
  `App` (set with `App::set_shots`) and is not bound to a key in 0.1.0.
- Resize events need no handling: `TerminalSession::draw` reads
  `terminal.size()` on every frame and stores it in `App::terminal`, and
  `layout::compute` derives everything from `Frame::area()`.
- There is **no incremental diffing**: each frame redraws every visible widget.
  Ratatui's buffer diffing keeps the actual terminal writes minimal.

## 10. Terminal lifecycle

### 10.1 Entry

`TerminalSession::enter()`:

1. Installs a panic hook that restores the terminal and then chains to the
   previously installed hook (so the panic message is still printed).
2. `enable_raw_mode()`.
3. `execute!(stdout, EnterAlternateScreen, Hide)`.
4. Creates the `Terminal<CrosstermBackend<Stdout>>`.

If step 3 fails, raw mode is disabled again before the error is returned; if
step 4 fails, `restore_terminal()` runs first.

### 10.2 Restoration

`restore_terminal()` performs, best-effort:

```text
disable_raw_mode()
execute!(stdout, LeaveAlternateScreen, Show)
```

Errors are ignored: if the TTY has gone away there is nothing useful to do, and
a broken terminal must never hang the process in raw mode.

`TerminalSession::restore()` is **idempotent** (guarded by a `restored` flag)
and is invoked from three places:

| Path | Mechanism |
|---|---|
| Normal exit (`Q`, `Esc`) | The event loop returns; `run()` calls `session.restore()` |
| `Drop` | `TerminalSession` implements `Drop` and restores |
| Panic | The panic hook calls `restore_terminal()` before chaining |

Errors are propagated to `qvm tui`, which prints
`error: terminal error: <cause>` and exits with code `1`.

### 10.3 Exit

`qvm tui` emits no stdout of its own on success; all output was drawn into the
alternate screen, which the terminal restores on exit. Exit code `0` on a normal
quit.

## 11. Error handling

| Condition | Behaviour |
|---|---|
| The input file cannot be read or does not assemble | `qvm tui` prints `error: …` and exits `1`; the TUI is never entered |
| A key-triggered simulation error (fuel exhausted, register not live, …) | Stored in `App::message`, shown in the footer; mode returns to `Idle` |
| Switching programs fails | Same footer mechanism; the current program stays active |
| A draw fails (I/O error on the terminal) | The event loop returns the error, the terminal is restored, `qvm tui` exits `1` |
| A panic occurs | The hook restores the terminal, then the default hook prints the panic |

The UI never panics on user input or on terminal-size changes: the tier system
guarantees a valid rectangle set for every size from `0×0` upward.

## 12. Testing strategy

Almost all of the UI is testable without a real terminal:

1. **`layout` tests** — tier boundaries (120×40 -> Full, 99×40 -> Compact,
   69×24 -> Minimal, 39×12 -> Tiny), panel rectangles inside the area, no overlap,
   the compact layout dropping the trace, the tiny layout covering the whole
   area, and every tested size rendering.
2. **`app` tests** — loading the four built-ins, switching programs resetting
   the VM, stepping moving the program counter, `R` producing counts whose
   outcomes are only `00`/`11` for the Bell example, pause toggling, help
   toggling, key translation, bounded log, missing-file errors.
3. **`ui` tests** — render into `ratatui::backend::TestBackend` at
   140×45, 100×30, 80×24, 50×15 and 20×5 and assert on buffer text (panel
   titles present, version shown, `READY` shown, `0.5000` probabilities after
   stepping the superposition example, `too small` in the tiny tier).
4. **`terminal` tests** — restoration is idempotent and safe without a session;
   the draw path works headlessly.

Interactive behaviour in a real terminal — actual key delivery, raw-mode
restoration after a real panic, resize handling on a real TTY — was **not
verified in this environment**. The TUI was validated through `TestBackend`
rendering tests only.

## 13. Accessibility and small terminals

- Status is encoded in text as well as colour (§8).
- The `Minimal` tier keeps the status line, the next instruction, the matching
  source line and the first six probabilities readable at 40×12.
- Below 40×12 the `Tiny` tier explains exactly what is needed:
  `current size: WxH (need at least 40x12)`.
- The interface runs fine inside `tmux`, Windows Terminal, iTerm2 and most
  VT-compatible terminals. It requires 24-bit colour for the intended palette;
  terminals that quantise colour will show approximate hues.
- Screen readers are not supported beyond whatever the terminal emulator
  provides; the alternate screen has no text export.

## 14. Known limitations

- **No editor** — see §1. This is a product decision for V0.1.0, not a bug.
- **No breakpoints or conditional stopping** — only instruction stepping.
- **`R` blocks the UI** while all queued shots complete.
- **Only 10 histogram rows** and **64 state rows** are displayed; the numbers
  are real but truncated, with no scrolling for those two panels.
- **One interactive session per process**; no detach/reattach.
- **The trace is capped at 4096 records** in a TUI session; older instructions
  are not reachable.
- **No mouse support, no copy/paste, no export to file.**
- **`T` only changes the trace rendering**; it does not enable/disable tracing.

## Appendix A: rendered frame

An accurate representation of the `Full` tier at **120×40** after stepping the
`bell` example to `pc = 5` and running one shot (`--seed` fixed). Panel titles,
column headers, markers and field layout match `ui::draw`; the exact row counts
follow the `layout::compute` percentages described in §6.2.

```text
┌──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┐
│ QVM-Lite v0.1.0  | bell   pc 5/7  |  shot 1/1  |  READY                                                              │
└──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
┌ Assembly ──────────────────────────────────────┐┌ Quantum State ─────────────────────────────────────────────────────┐
│    0  QALLOC q0                                ││basis                amplitude      |a|²                            │
│    1  QALLOC q1                                ││|00⟩                 +0.707+0.000i  0.5000                          │
│    2  H q0                                     ││|11⟩                 +0.707+0.000i  0.5000                          │
│    3  CNOT q0, q1                              ││                                                                    │
│    4  MEASURE q0, r0                           ││                                                                    │
│▶   5  MEASURE q1, r1                           ││                                                                    │
│    6  HALT                                     ││                                                                    │
│                                                ││                                                                    │
│                                                ││                                                                    │
│                                                ││                                                                    │
│                                                ││                                                                    │
│                                                │└────────────────────────────────────────────────────────────────────┘
│                                                │┌ Measurement ───────────────────────────────────────────────────────┐
│                                                ││  2 shots   2 outcome(s)                                            │
│                                                ││  00 ████████████████████████████████      1 (50.00%)               │
│                                                ││  11 ████████████████████████████████      1 (50.00%)               │
│                                                ││                                                                    │
│                                                ││                                                                    │
│                                                ││                                                                    │
│                                                ││                                                                    │
│                                                ││                                                                    │
└────────────────────────────────────────────────┘└────────────────────────────────────────────────────────────────────┘
┌ Execution Trace ─────────────────────────────────────────────────────────────────────────────────────────────────────┐
│  #0      @0    QALLOC q0                .                                                                            │
│  #1      @1    QALLOC q1                .                                                                            │
│  #2      @2    H q0                     .                                                                            │
│  #3      @3    CNOT q0, q1              ·                                                                            │
│  #4      @4    MEASURE q0, r0           M -> 1 (r0 = 1 (p=0.500))                                                     │
│  #5      @5    HALT                     ■                                                                            │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
│                                                                                                                      │
└──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
┌ R run  S step  P pause  E example  H help  Q quit────────────────────────────────────────────────────────────────────┐
└──────────────────────────────────────────────────────────────────────────────────────────────────────────────────────┘
```

## Appendix B: help overlay

```text
┌─ Help ──────────────────────────────────────────────┐
│ QVM-Lite keyboard help                              │
│                                                     │
│   R          Run the program (all queued shots)     │
│   S          Step one instruction                   │
│   P          Pause / continue                       │
│   E          Switch to the next example program     │
│   H  or  ?   Toggle this help                       │
│   B          Restart the current program            │
│   ↑ / ↓      Scroll the assembly panel              │
│   T          Toggle compact trace                   │
│   Q  or Esc  Quit and restore the terminal          │
│                                                     │
│ Every number shown comes from the real VM state.    │
│ QVM-Lite is a classical state-vector simulator.     │
└─────────────────────────────────────────────────────┘
```

The overlay is centred and clipped to at most 70 columns × 18 rows; the exact
width in a given terminal is `min(terminal_width, 70)`.
