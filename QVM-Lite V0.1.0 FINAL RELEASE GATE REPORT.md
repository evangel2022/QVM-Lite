# QVM-Lite V0.1.0 FINAL RELEASE GATE REPORT

> **UPDATE (window resize):** §1.5 below records resize as NOT VERIFIED. That item
> has since been **closed** — the window was resized for real in a console and
> passed, and a minimal-layout defect was found and fixed. See
> [`QVM-Lite V0.1.0 FINAL TUI RESIZE ACCEPTANCE REPORT.md`](QVM-Lite%20V0.1.0%20FINAL%20TUI%20RESIZE%20ACCEPTANCE%20REPORT.md).
> Test total is now **315**.

**Project:** QVM-Lite
**Version under gate:** v0.1.0
**Local path:** `E:\AI-Security\QVM-Lite`
**Remote:** `https://github.com/evangel2022/QVM-Lite.git` (private)
**Engine:** DeepSeek Harness
**Gate date:** 2026-12-09
**Environment:** Windows 11 (NT 10.0.26300), Intel Core i5-14600KF (20 logical
cores), rustc 1.100.0, interactive console session 17

> Every result below was produced by executing the command or program shown.
> Anything that could not be verified is marked **NOT VERIFIED**; no platform
> support is claimed on the basis of configuration alone.

---

## 1. Windows TUI real-terminal acceptance — **PASS**

### 1.1 Method

The TUI was **not** validated through `TestBackend`. A purpose-built driver
(`.release-gate/TuiProbe`) was launched in a **real Windows console window**
(conhost, interactive session 17 where `explorer.exe` is running). The driver:

1. starts `target\release\qvm.exe tui examples\bell.qvma` attached to a genuine
   console (no stdio redirection);
2. injects real `KEY_EVENT` records through `WriteConsoleInput`;
3. reads the console's character cells back with
   `ReadConsoleOutputCharacter` after each key, so the captured text **is the
   actual terminal screen buffer** produced by the real terminal host.

Captured frames: `01-startup`, `02-after-S`, `03-after-S-again`, `04-after-R`,
`05-after-P`, `06-after-H`, `07-after-Q`.

### 1.2 Results

| Requirement | Result | Evidence |
|---|---|---|
| TUI starts normally | **PASS** | window 120x30; all six panels rendered |
| Panels show real VM state | **PASS** | `pc 0/7`, `1.000+0.000i`, live trace |
| `R` run | **PASS** | full 7-instruction trace, real histogram |
| `S` step | **PASS** | PC 0→1→2, status `PAUSED`, trace grows |
| `P` pause/continue | **PASS** | status toggles `PAUSED`/`READY` |
| `H` help | **PASS** | overlay lists every key |
| `Q` quit | **PASS** | exit code **0** |
| Quantum state / amplitudes correct | **PASS** | Bell → `|11⟩`, GHZ → `|111⟩` |
| Measurement statistics correct | **PASS** | `1 shots 1 outcome(s)`, `111 100.00%` |
| Execution trace correct | **PASS** | Bell/GHZ correlations hold (`p=1.000`) |
| Terminal restored after exit | **PASS** | input mode `0x01F7` before **and** after |
| No panic / hang / corruption | **PASS** | none observed in any run |
| Window resize | **NOT VERIFIED interactively** — see §1.5 |

Sample of the captured real screen after `R` (GHZ):

```text
│QVM-Lite v0.1.0  │ ghz.qvma  pc -/11  |  shot 1/1  |  READY              │
┌ Assembly ──────────────────────────────────────┐┌ Quantum State ─────────┐
│    0  QALLOC q0   ; QALLOC q0                  ││basis  amplitude  |a|²  │
│    3  H q0   ; H q0                 ; (|0> + |1││|111⟩  1.000+0.000i 1.0│
│    4  CNOT q0, q1   ; CNOT q0, q1          ; en││                        │
│    5  CNOT q1, q2   ; CNOT q1, q2          ; en││                        │
│    6  BARRIER                                  ││                        │
│   10  HALT   ; HALT                            ││                        │
┌ Measurement ───────────────────────────────────┐
│  1 shots   1 outcome(s)                        │
│ 111 ████████████████████████████████████  1 (100.00%)
┌ Execution Trace ───────────────────────────────┐
│#7      @7    MEASURE q0, r0           M -> 1 (r0 = 1 (p=0.500))    │
│#8      @8    MEASURE q1, r1           M -> 1 (r1 = 1 (p=1.000))    │
│#9      @9    MEASURE q2, r2           M -> 1 (r2 = 1 (p=1.000))    │
│#10     @10   HALT                     #                            │
R run  S step  P pause  E example  H help  Q quit
```

### 1.3 Terminal restoration (separate probe)

`SetConsoleMode` is read before and after the TUI runs:

```text
console input mode BEFORE tui: 0x01F7
TUI exited on 'q': True (exit code 0)
console input mode AFTER tui:  0x01F7
console input mode restored exactly: True
raw mode off (ENABLE_LINE_INPUT set): True
echo restored (ENABLE_ECHO_INPUT set): True
input queue accepts new events: pending=7, readable text="ok"
result: PASS - terminal fully restored
```

### 1.4 Two real defects found — and fixed

The real-terminal run found two rendering bugs that `TestBackend` **cannot**
detect, because they come from a disagreement between `unicode-width` (what
Ratatui uses for layout) and the actual cursor advance of the terminal host.

| # | Defect | Symptom | Fix |
|---|---|---|---|
| 1 | Cursor marker `▶` is an East-Asian **wide** glyph (2 cells) but was laid out as 1 | every instruction line shifted one column whenever the cursor moved | ASCII `>` marker, exactly one cell in every row |
| 2 | Em dash `—` and arrow `→` are **ambiguous width**: Ratatui counts 1 cell, conhost advances 2 | replacing `no measurements yet — press R to run` with `  1 shots   1 outcome(s)` left a stray `n` on screen | all panel strings and trace markers made ASCII; `· ⤷ ■ ✗ →` became `. > # ! ->` |

Kept (single-width in both conhost and Windows Terminal): box drawing
`│ ─ ┌ ┐ └ ┘ ├ ┤`, histogram block `█`, `|a|²`, ket bracket `⟩`.

Locked in by new regression tests:
`crates/qvm-tui/tests/rendering_acceptance.rs` (4 tests) and
`crates/qvm-tui/tests/resize_acceptance.rs` (2 tests).

### 1.5 Window resize — **NOT VERIFIED interactively**

The console window in this session is owned by its host.
`SetConsoleWindowInfo` / `SetConsoleScreenBufferSize` were **accepted** but the
window stayed at 120x30 across three attempts (100x28, 140x36, 140x40), so an
interactive resize could not be produced.

What *was* verified is the exact resize code path:

- `TerminalSession::draw` re-reads `terminal.size()` on **every** frame, so no
  resize event needs to be queued (`terminal.rs`);
- `resize_acceptance.rs` drives that path across
  120x30 → 100x30 → 80x24 → 50x15 → 20x5 → 140x40, asserting the layout tier,
  that the rendered frame changes, and that nothing panics;
- `rendering_acceptance.rs` renders every tier and asserts the header survives.

**Action required before wide release:** one manual interactive resize on a
desktop terminal.

---

## 2. Linux CI — **NOT VERIFIED**

### 2.1 Why

| Fact | Evidence |
|---|---|
| Remote repository is **empty** | `gh repo view --json isEmpty` → `"isEmpty": true` |
| No branches | `gh api .../branches --jq length` → `0` |
| No commits | `gh api .../commits` → **409 "Git Repository is empty."** |
| No workflow runs, ever | `gh run list` → empty |
| GitHub Actions enabled but nothing to run | `gh api .../actions/permissions` → `enabled: true` |

CI cannot run until code is pushed. **`git push` is explicitly out of scope for
this task**, so CI was deliberately **not** triggered.

> The workflow file existing is **not** evidence that Linux works.

### 2.2 What was verified locally

The workflow `.github/workflows/ci.yml` (85 lines) was structurally validated
offline: parses cleanly, contains jobs `test` and `examples`, both covering
`windows-latest`, `ubuntu-latest`, `macos-latest`, no tab characters, and uses
`actions/checkout@v4`, `dtolnay/rust-toolchain@stable`,
`Swatinem/rust-cache@v2`.

**Linux: NOT VERIFIED — no build, no test, no clippy, no TUI.**

---

## 3. macOS CI — **NOT VERIFIED**

Identical situation to Linux: configured in the same matrix, never executed
because the repository is empty and pushing is out of scope.

**macOS: NOT VERIFIED — no build, no test, no clippy, no TUI.**

### Cross-platform plausibility (not a substitute for verification)

- No `#[cfg(windows)]`, `#[cfg(unix)]` or `#[cfg(target_os = ...)]` anywhere in
  `src/` — the code is platform-agnostic.
- Platform differences are confined to `crossterm`, which supports all three
  targets.
- This makes a green CI run likely, but **likelihood is not verification.**

---

## 4. Regression verification — **PASS**

Baseline carried forward from the V0.1.0 implementation phase. Because the TUI
fixes above changed code, the affected tests were re-run, and the full suite was
re-executed.

### 4.1 Full suite

```text
cargo test --workspace
  27 suites, 311 tests, 0 failures
```

| Suite | Tests |
|---|---:|
| `qvm-assembler` unit | 46 |
| `qvm-bytecode` unit | 14 |
| `qvm-cli` unit | 18 |
| `qvm-core` unit | 77 |
| `qvm-isa` unit | 17 |
| `qvm-tui` unit | 32 |
| `qvm-tui` `rendering_acceptance` (new) | 4 |
| `qvm-tui` `resize_acceptance` (new) | 2 |
| `qvm-tests` `bell_statistics` | 7 |
| `qvm-tests` `bytecode_format` | 12 |
| `qvm-tests` `bytecode_hostile` | 18 |
| `qvm-tests` `cli_end_to_end` | 16 |
| `qvm-tests` `examples_compile` | 7 |
| `qvm-tests` `ghz_and_decoherence` | 7 |
| `qvm-tests` `pipeline_roundtrip` | 8 |
| `qvm-tests` `quantum_gates` | 12 |
| `qvm-tests` `teleportation` | 6 |
| `qvm-tests` `unitarity` | 7 |
| doc-tests (`qvm-assembler`) | 1 |
| (empty suites: 8 × 0) | 0 |

Baseline was 305 tests; now 311 (the 6 new TUI acceptance tests).

### 4.2 The four specifically-named regression items

| Item | Test | Result |
|---|---|---|
| **CH gate unitarity** | `unitarity.rs::two_qubit_gates_are_unitary` | **PASS** (1/1) |
| **Teleportation classical feedback mapping** | `teleportation.rs::classical_feedback_*` | **PASS** (2/2) |
| **Classical register output bit order** | `cli_end_to_end.rs::teleportation_verification_bit_is_always_one`, `rendering`/`examples_compile` | **PASS** |
| **Bell / GHZ / Teleportation examples** | `bell_statistics`, `ghz_and_decoherence`, `examples_compile` | **PASS** (7 / 7 / 7) |

### 4.3 Live example output (release binary, 10 000 shots, seed 42)

```text
superposition        0: 4961 (49.61%)    1: 5039 (50.39%)
bell                00: 5011 (50.11%)   11: 4989 (49.89%)   [01/10 never occur]
ghz                000: 5007 (50.07%)  111: 4993 (49.93%)   [only these two]
teleportation       001/011/101/111 ~25% each, rightmost bit r0 = 1 in EVERY row
```

### 4.4 Tooling gates

```text
cargo build --workspace --release --locked   Finished, no warnings
cargo fmt --all -- --check                   exit 0
cargo clippy --all-targets -- -D warnings    no errors, no warnings
```

---

## 5. Release material audit — **PASS**

| Material | Present | Check |
|---|---|---|
| `README.md` (English) | ✅ 18 307 B | install, CLI reference, examples, conventions |
| `README.zh-CN.md` (Chinese) | ✅ 18 249 B | full translation |
| `LICENSE` | ✅ 1 078 B | MIT, `Copyright (c) 2026 QVM-Lite Contributors` |
| `CHANGELOG.md` | ✅ 4 887 B | `[Unreleased]`, `[0.1.0] - 2026-12-06`, Added + Fixed + Known limitations |
| `CONTRIBUTING.md` | ✅ 11 322 B | build/test/style/PR guidance |
| `docs/ARCHITECTURE.md` | ✅ 29 464 B | |
| `docs/ISA-SPEC.md` | ✅ 28 727 B | 32 opcodes, encoding, limits |
| `docs/BYTECODE-SPEC.md` | ✅ 19 889 B | `QVMB` container layout |
| `docs/ASSEMBLY-SPEC.md` | ✅ 27 092 B | grammar + diagnostics |
| `docs/TUI-DESIGN.md` | ✅ 34 072 B | panels, tiers, **glyph policy** (updated) |
| `docs/VALIDATION.md` | ✅ updated | now records the real-terminal run |
| `docs/DEPENDENCIES.md` | ✅ 4 074 B | license audit |
| `.github/workflows/ci.yml` | ✅ 2 477 B | three-OS matrix, structurally validated |
| `examples/*.qvma` | ✅ 4 files | superposition, bell, ghz, teleportation |

**Not modified:** copyright attribution, repository visibility (still private),
license text. No remote write of any kind was performed.

---

## 6. Known limitations

1. **Linux and macOS are unverified.** CI is configured but has never run; the
   remote repository is empty. Do not advertise support for either platform.
2. **Interactive window resize is unverified.** The resize code path is tested;
   a live resize was impossible to trigger in this session.
3. **Classical simulator only.** 16 qubits maximum (65 536 amplitudes). No QPU
   execution.
4. **No qubit reuse within a shot.** `QFREE` releases the register name, but
   each `QALLOC` takes a new physical qubit.
5. **Outcome strings print the highest classical register first**; `r0` is the
   rightmost character.
6. **Teleportation example** teleports the known state `|1>` and applies only the
   observable correction (`X`); the `Z` correction is a global phase for this
   preparation. Documented inline.
7. **ASCII-only TUI markers.** Deliberate, after the wide-glyph defects in §1.4.
8. **No OpenQASM import/export.**
9. **`inspect --listing` is accepted but the listing prints by default.**
10. **A UTF-8 BOM at the start of a source file is rejected.**
11. **License audit is manual** (no `cargo-deny` in the environment).

---

## 7. Evidence files

| Path | Contents |
|---|---|
| `docs/evidence/tui-real-terminal.log` | 7 real-console captures (bell.qvma), startup → quit |
| `docs/evidence/tui-real-terminal-ghz.log` | real-console captures (ghz.qvma) |
| `docs/evidence/tui-terminal-restore.log` | console mode before/after, input-queue check |
| `docs/evidence/tui-resize-attempt.log` | resize API attempts and their (failed) effect |
| `docs/evidence/TuiProbe.Program.cs` | the real-console key-injection / capture driver |
| `docs/evidence/RestoreProbe.Program.cs` | terminal-restoration driver |
| `docs/evidence/ResizeProbe.Program.cs` | window-resize attempt driver |
| `docs/VALIDATION.md` | full validation record, incl. §6.1 real-terminal run |
| `docs/TUI-DESIGN.md` | glyph policy and panel specification |
| `crates/qvm-tui/tests/rendering_acceptance.rs` | locks in the glyph/redraw fixes |
| `crates/qvm-tui/tests/resize_acceptance.rs` | locks in the resize code path |

Reproduce the real-terminal run:

```powershell
cargo build --release --locked -p qvm-cli
dotnet new console -o .gate/TuiProbe
copy docs\evidence\TuiProbe.Program.cs .gate\TuiProbe\Program.cs
(Get-Content .gate\TuiProbe\TuiProbe.csproj) -replace 'net\d+\.\d+', 'net10.0' |
  Set-Content .gate\TuiProbe\TuiProbe.csproj
dotnet build .gate\TuiProbe
Start-Process .gate\TuiProbe\bin\Debug\net10.0\TuiProbe.exe `
  -ArgumentList "target/release/qvm.exe","tui","examples/bell.qvma"
# → .gate/TuiProbe/bin/Debug/net10.0/tui_probe.log
```

The drivers must run in an **interactive desktop console session**; they require
`GetStdHandle(STD_OUTPUT_HANDLE)` to be a real console.

---

## 8. Final conclusion

### **RELEASE GO — for the Windows x86_64 source release, with two conditions disclosed**

| Gate | Verdict |
|---|---|
| Windows TUI real-terminal acceptance | ✅ **PASS** (resize excluded) |
| Regression / test baseline | ✅ **PASS** — 311 tests, 0 failures |
| Build, format, clippy | ✅ **PASS** |
| Release materials | ✅ **PASS** |
| Linux CI | ❌ **NOT VERIFIED** |
| macOS CI | ❌ **NOT VERIFIED** |

**The Windows V0.1.0 release is approved.** The two serious defects found by the
real-terminal gate were fixed on the spot, covered by new regression tests, and
the entire suite passes with no regression.

The release must be described as **Windows-only, verified on Windows 11
x86_64**. Linux and macOS must be labelled **unverified** in release notes until
the CI workflow actually runs.

**Recommended (non-blocking) before announcing cross-platform support:**

1. Push to `evangel2022/QVM-Lite` **under separate authorization**, let CI run,
   and attach the three green job URLs as evidence.
2. Perform one manual interactive window-resize check on a desktop terminal.

**Blocking only for a cross-platform announcement:**

3. Green `ubuntu-latest` and `macos-latest` jobs.

No remote write, commit, push, release, or repository-visibility change was
performed. The working tree at `E:\AI-Security\QVM-Lite` contains the final
state.
