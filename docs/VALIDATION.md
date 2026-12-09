# QVM-Lite V0.1.0 — Validation Report

Every number and command output in this document was produced by actually
running the command in the environment below. Nothing here is inferred from
code review.

## 1. Environment

| Item | Value |
|---|---|
| OS | Microsoft Windows NT 10.0.26300.0 (Windows 11) |
| CPU | Intel(R) Core(TM) i5-14600KF, 20 logical cores |
| rustc | 1.100.0 (0ef1bc386 2026-11-09) |
| cargo | 1.100.0 (3acc79c0c 2026-11-05) |
| Toolchain | `stable-x86_64-pc-windows-msvc` |
| Components | `rustfmt`, `clippy` installed |

## 2. Build

Commands (run from the repository root):

```text
cargo build --workspace --release --locked
    Finished `release` profile [optimized] target(s) in 4.74s

cargo build --workspace --all-targets --locked
    Finished `dev` profile [unoptimized + debuginfo] target(s)
```

Result: **success**, no warnings.

## 3. Test suite

Command:

```text
cargo test --workspace
```

Result: **all suites pass, 315 tests total, 0 failures.**

| Suite | Tests | Result |
|---|---:|---|
| `qvm-isa` unit tests | 17 | ok |
| `qvm-bytecode` unit tests | 14 | ok |
| `qvm-assembler` unit tests | 46 | ok |
| `qvm-core` unit tests | 77 | ok |
| `qvm-cli` unit tests | 18 | ok |
| `qvm-tui` unit tests | 32 | ok |
| doc-tests | 1 | ok |
| `tests/quantum/quantum_gates.rs` | 12 | ok |
| `tests/quantum/bell_statistics.rs` | 7 | ok |
| `tests/quantum/ghz_and_decoherence.rs` | 7 | ok |
| `tests/quantum/teleportation.rs` | 6 | ok |
| `tests/quantum/unitarity.rs` | 8 | ok |
| `tests/bytecode/bytecode_format.rs` | 12 | ok |
| `tests/bytecode/bytecode_hostile.rs` | 18 | ok |
| `tests/integration/cli_end_to_end.rs` | 16 | ok |
| `tests/integration/examples_compile.rs` | 7 | ok |
| `tests/integration/pipeline_roundtrip.rs` | 7 | ok |

### Coverage of the required test categories

| Task-book requirement | Where |
|---|---|
| assembler parsing | `crates/qvm-assembler/src/lexer.rs`, `parser.rs` tests |
| ISA encoding | `crates/qvm-isa/src/instruction.rs`, `encoding.rs` tests |
| bytecode encode/decode | `crates/qvm-bytecode/src/file.rs` tests, `tests/bytecode/` |
| illegal input | `tests/bytecode/bytecode_hostile.rs`, assembler diagnostic tests |
| register management | `crates/qvm-core/src/machine.rs` tests |
| quantum gates | `tests/quantum/quantum_gates.rs`, `unitarity.rs` |
| measurement | `tests/quantum/quantum_gates.rs` (`measurement_collapses_the_state`) |
| VM execution | `crates/qvm-core/src/vm.rs` tests |
| CLI | `crates/qvm-cli/src/commands.rs` tests, `tests/integration/cli_end_to_end.rs` |
| TUI state transitions | `crates/qvm-tui/src/app.rs` tests |
| physical correctness (10 items) | `tests/quantum/quantum_gates.rs` (one test per item) |
| statistical Bell ≥ 10 000 shots | `tests/quantum/bell_statistics.rs` (`SHOTS = 10_000`) |
| security (opcodes, indices, corruption, huge memory, jumps, random input, infinite loops) | `tests/bytecode/bytecode_hostile.rs` |

## 4. Physical correctness

### 4.1 The ten properties (`tests/quantum/quantum_gates.rs`)

1. initial state `|0…0⟩` — `initial_state_is_all_zeros`
2. X gate — `x_gate_flips_and_is_involutive`
3. H gate — `h_gate_creates_an_even_superposition`
4. CNOT — `cnot_uses_q0_as_control_and_q1_as_target`
5. Bell state — `bell_state_has_only_00_and_11`
6. GHZ state — `ghz_state_has_only_000_and_111`
7. measurement collapse — `measurement_collapses_the_state`
8. probability normalisation — `probabilities_are_normalised`
9. fixed-seed reproducibility — `fixed_seed_reproduces_results_exactly`
10. gate unitarity — `every_gate_is_unitary` (plus the matrix-level suite in
    `tests/quantum/unitarity.rs`, which checks `U†U = I` for every gate)

### 4.2 Bell statistics (10 000 shots, five seeds)

`tests/quantum/bell_statistics.rs` runs the shipped `examples/bell.qvma`:

- outcomes `01` and `10`: **exactly 0** in every seed;
- `P(00)` and `P(11)` must stay inside `0.5 ± 4.5·√(p(1−p)/n)`
  (≈ 0.4775 … 0.5225 for n = 10 000).

Real CLI output (`qvm run examples/bell.qvma --shots 10000 --seed 42`):

```text
  state             count  frequency  histogram
  ---------- ------------ ----------  ----------------------------------------
  00                 5011     50.11%  ████████████████████████████████████████
  11                 4989     49.89%  ████████████████████████████████████████

Execution summary
  qubits          : 2
  shots           : 10000
  successful      : 10000
  instructions    : 70000
  seed            : 42
  elapsed         : 10.125 ms
  throughput      : 987684 shots/s
```

### 4.3 GHZ (10 000 shots)

```text
  000                5007     50.07%
  111                4993     49.93%
```

Only `000` and `111` occur, as required.

### 4.4 Superposition (10 000 shots)

```text
  1                  5039     50.39%
  0                  4961     49.61%
```

### 4.5 Teleportation (10 000 shots)

```text
  101                2567     25.67%
  011                2550     25.50%
  111                2443     24.43%
  001                2440     24.40%
```

The rightmost bit is `r0`, the verification measurement. **It is `1` in all
four outcome classes and in every shot** (asserted by
`tests/quantum/teleportation.rs::teleported_state_is_always_verified` and by the
CLI test `teleportation_verification_bit_is_always_one`). Both feedback branches
are exercised (`classical_feedback_really_depends_on_the_measurements`).

### 4.6 Independent reference validation (Qiskit)

Qiskit **2.6.3** was installed in an isolated virtual environment (`.qvm-dev/venv`,
git-ignored). It is **not** a runtime or build dependency. The script
`docs/reference/qiskit_check.py` runs it as an offline reference check.

Real output:

```text
  [PASS] Bell state (H q0, CNOT q0,q1) (2 basis states)
  [PASS] GHZ state (3 qubits) (2 basis states)
  [PASS] Gate H (4 basis states)
  [PASS] Gate X (4 basis states)
  [PASS] Gate Y (4 basis states)
  [PASS] Gate Z (4 basis states)
  [PASS] Gate S (4 basis states)
  [PASS] Gate SDG (4 basis states)
  [PASS] Gate T (4 basis states)
  [PASS] Gate TDG (4 basis states)
  [PASS] Gate SX (4 basis states)
  [PASS] Gate SXDG (4 basis states)
  [PASS] Gate I (4 basis states)
  [PASS] Gate CNOT (4 basis states)
  [PASS] Gate CZ (4 basis states)
  [PASS] Gate SWAP (4 basis states)
  [PASS] Gate CH (4 basis states)
  [PASS] Gate CCX (Toffoli) (4 basis states)
  [PASS] Gate CSWAP (Fredkin) (4 basis states)

  Sampled distributions from the shipped examples (10 000 shots):
  [PASS] Bell: only 00/11 occur ['00', '11']
  [PASS] Bell: P(00) ~ 0.5 0.5011
  [PASS] Bell: P(11) ~ 0.5 0.4989
  [PASS] GHZ: only 000/111 occur ['000', '111']
  [PASS] Superposition: P(0) ~ 0.5 0.4961
  [PASS] Teleportation: verification bit r0 = 1 in every outcome ['101', '011', '111', '001']

25/25 checks passed
```

Every gate in ISA v1.0 produces the **same probability distribution as
Qiskit's `Statevector`** for a generic 2- and 3-qubit input state (tolerance
`5e-7`, set by the 6-decimal precision of the CLI's `--state` output).
Convention note: QVM-Lite prints basis labels MSB-first with `q0` on the right,
which is the same textual convention Qiskit uses for `probabilities_dict()`
keys — so the comparison is a direct one.

## 5. CLI validation

```text
qvm --version
qvm 0.1.0
```

`qvm --help` lists `assemble`, `run`, `exec`, `inspect`, `tui`, `examples` and
documents that QVM-Lite is a classical simulator.

Assemble → inspect → exec round trip (real output):

```text
> qvm assemble examples/bell.qvma -o bell.qbc
assembled examples/bell.qvma -> bell.qbc (443 bytes, 7 instructions, 2 qubits)

> qvm inspect bell.qbc
bell.qbc — QVM-Lite bytecode
  format        : QVMB/1.0 (qvm-isa/1.0)
  source        : bell.qvma
  instructions  : 7
  qubits        : 2
  classical regs: 2
   0  0000  QALLOC q0
   1  0002  QALLOC q1
   2  0004  H q0
   3  0006  CNOT q0, q1
   4  0009  MEASURE q0, r0
   5  000C  MEASURE q1, r1
   6  000F  HALT

> qvm exec bell.qbc --shots 1000 --seed 7
  00                  507     50.70%
  11                  493     49.30%
```

### Error handling

```text
> qvm run bad.qvma           # CNOT q0
bad.qvma:3:1: error[E0202]: CNOT expects 2 operand(s), found 1
  |
3 | CNOT q0
  | ^^^^ error[E0202]
  = help: usage: `CNOT q0, q1`
error: assembly failed (1 error), no program produced
```

Exit codes: `0` success, `1` program/verification/execution failure, `2` usage
error (bad arguments, unreadable file). `--deny-warnings` turns warnings into a
`1` exit.

### Reproducibility

Two runs with the same `--seed` produce identical counts; two runs with
different seeds produce different counts. Both are asserted in
`crates/qvm-cli/src/commands.rs` and in `tests/integration/cli_end_to_end.rs`.

## 6. TUI validation

The TUI was validated headlessly through `ratatui::backend::TestBackend`
(32 tests in `crates/qvm-tui`), and a full frame was rendered with
`cargo run -p qvm-tui --example dump_frame`. Abridged real output:

```text
┌─────────────────────────────────────────────────────────────────────────┐
│QVM-Lite v0.1.0  │ superposition  pc -/4  |  shot 1/64  |  READY         │
└─────────────────────────────────────────────────────────────────────────┘
┌ Assembly ──────────────────┐┌ Quantum State ─────────────────────────────┐
│    0  QALLOC q0            ││basi amplitude              |a|²             │
│    1  H q0                 ││|0⟩  1.000+0.000i           1.0000           │
│    2  MEASURE q0, r0       ││                                           │
│    3  HALT                 ││                                           │
└────────────────────────────┘└────────────────────────────────────────────┘
┌ Measurement ──────────────────────────────────────────────────────────┐
│ 64 shots   2 outcome(s)                                               │
│   0 ████████████████████████████████████████     32 (50.00%)          │
│   1 ████████████████████████████████████████     32 (50.00%)          │
└───────────────────────────────────────────────────────────────────────┘
┌ Execution Trace ──────────────────────────────────────────────────────┐
│#1      @1    H q0                     ·                               │
│#2      @2    MEASURE q0, r0           M → 0 (r0 = 0 (p=0.500))        │
│#3      @3    HALT                     ■                               │
└───────────────────────────────────────────────────────────────────────┘
R run  S step  P pause  E example  H help  Q quit
```

Every value in the frame (64 shots, 32/32 split, `p=0.500`, trace order) comes
from the real VM state. Layout degradation was verified at 120×38 (full),
80×24 (compact), 50×15 (minimal) and 20×5 (a "terminal too small" message);
`layout::tests::every_size_renders_without_panicking` sweeps 64 size
combinations.

### 6.1 Real-terminal acceptance (V0.1.0 release gate)

The TUI was subsequently verified in a **real Windows console window**
(conhost, interactive session 17, `explorer.exe` present) using a purpose-built
driver that hosts the console, injects genuine `KEY_EVENT` records and reads the
console character cells back with `ReadConsoleOutputCharacter`. This is the
actual terminal buffer, not a `TestBackend` simulation.

| Check | Result |
|---|---|
| Starts in a 120x30 real console | PASS — all six panels rendered |
| `R` run | PASS — full 7-instruction trace, `00`/`11` histogram |
| `S` step | PASS — PC advances, status becomes `PAUSED` |
| `P` pause/continue | PASS |
| `H` help overlay | PASS — renders over the panels |
| `Q` quit | PASS — exit code 0 |
| Terminal restored | PASS — console input mode `0x01F7` before **and** after; line input and echo re-enabled; input queue accepts new events |
| Panic / hang / corruption | none observed |

Real captured frame after `R`:

```text
│QVM-Lite v0.1.0  │ bell.qvma  pc -/7  |  shot 1/1  |  READY               │
┌ Assembly ──────────────────────────────────────┐┌ Quantum State ──────────┐
│    0  QALLOC q0   ; QALLOC q0                  ││basis amplitude   |a|²   │
│    1  QALLOC q1   ; QALLOC q1                  ││|11⟩  1.000+0.000i 1.0000│
│    2  H q0   ; H q0                 ; superposi││                         │
│    4  MEASURE q0, r0   ; MEASURE q0, r0       ;││                         │
┌ Measurement ───────────────────────────────────┐
│  1 shots   1 outcome(s)                        │
│  11 ████████████████████████████      1 (100%) │
┌ Execution Trace ───────────────────────────────┐
│#0      @0    QALLOC q0                .        │
│#4      @4    MEASURE q0, r0           M -> 1 (r0 = 1 (p=0.500))   │
│#5      @5    MEASURE q1, r1           M -> 1 (r1 = 1 (p=1.000))   │
│#6      @6    HALT                     #        │
```

**Two real defects were found and fixed by this run** (they could not be
observed through `TestBackend`):

1. **Wide cursor marker.** `▶` is an East-Asian wide glyph (2 terminal cells)
   while Ratatui counted it as 1 during layout, so every instruction line
   shifted one column whenever the cursor moved. Replaced with the ASCII `>`.
2. **Ambiguous-width glyphs leaving residue.** `—` (em dash) and `→` are
   measured by Ratatui as one cell but advanced as two by the terminal host.
   When `no measurements yet — press R to run` was replaced by the shorter
   `  1 shots   1 outcome(s)`, a stray character remained. All panel strings and
   trace markers are now ASCII; the histogram block `█`, box drawing and `⟩`
   are kept (single-width in both conhost and Windows Terminal).

Both are locked in by `crates/qvm-tui/tests/rendering_acceptance.rs`.

**Window resize — VERIFIED in a real console.** The console window was
resized for real by resizing its OS window (`SetWindowPos` / `MoveWindow`);
conhost then reflows the console geometry and the TUI picks up the new size on
its next frame. `SetConsoleWindowInfo` returns success but has no effect while
another process drives the console, so it was not used for the resizes.

Sequence actually achieved (each verified by reading
`GetConsoleScreenBufferInfo().srWindow` back):

| Requested | Actual console | Layout tier | Result |
|---|---|---|---|
| start | 120x30 | Full | six panels |
| 100x30 | **100x30** | Full | six panels, borders fit exactly |
| 80x24 | **80x24** | Compact | assembly / state / measurement |
| 50x15 | **50x15** | Minimal | one-line header + compact panel |
| 120x30 | **120x30** | Full | restored |
| 140x40 | **140x40** | Full | grows correctly |
| 34x9 | **34x9** | Tiny | "terminal too small" message |
| 120x30 | **120x30** | Full | restored again, no residue |

Keys still worked after all resizes (`S`, `R`, `P`, `H`, `Q`), the process
exited 0, and the console input mode was restored to `0x01F7` with line input
and echo re-enabled. An automated scan of all 12 captured frames found **no
residue, no overflow past the window width, and only single-width glyphs**.

**Defect found and fixed by this run:** at 50x15 the minimal tier gave the
header only 1-2 rows (a percentage split). `draw_header` needs 4 rows, so
nothing legible was drawn and a stray empty box appeared above the content
panel. The tier now reserves a fixed 3 rows for a dedicated one-line header
(`ui::draw_header_compact`). Covered by
`crates/qvm-tui/tests/minimal_layout_acceptance.rs`.

`crates/qvm-tui/tests/resize_acceptance.rs` additionally drives the layout code
path from 120x30 through 20x5 and back, asserting the tier, that the frame
changes and that nothing panics.

## 7. Static analysis

```text
cargo fmt --all -- --check
    (no output; exit 0)

cargo clippy --all-targets -- -D warnings
    Finished `dev` profile [optimized + debuginfo] target(s)   (no warnings)
```

## 8. Cross-platform status

| Platform | Build | Test | Clippy | TUI |
|---|---|---|---|---|
| Windows 11 (x86_64-msvc) | ✅ verified | ✅ 315 tests | ✅ | ✅ real console |
| Linux | ⚠️ CI configured, **NOT VERIFIED** | ⚠️ **NOT VERIFIED** | ⚠️ **NOT VERIFIED** | ⚠️ **NOT VERIFIED** |
| macOS | ⚠️ CI configured, **NOT VERIFIED** | ⚠️ **NOT VERIFIED** | ⚠️ **NOT VERIFIED** | ⚠️ **NOT VERIFIED** |

The remote repository `evangel2022/QVM-Lite` is **private and empty** (0 commits,
0 branches, `isEmpty: true`), so no workflow has ever run on GitHub Actions. CI
was **not** executed because triggering it requires a `git push`, which is
outside this task's authorization. **Do not claim Linux or
macOS support until the CI workflow has actually run.**

## 9. Security / robustness

`tests/bytecode/bytecode_hostile.rs` (18 tests) covers:

- all 224 undefined opcode bytes rejected;
- 2 000 pseudo-random byte strings never panic the loader;
- every bit of a valid file flipped (3 flip patterns) handled without panic;
- out-of-range registers, illegal jump targets, unallocated/freed registers,
  duplicate operands, too many qubits rejected;
- 17-qubit declaration, oversized/undersized memory budget rejected;
- infinite loops stopped by the per-shot step limit;
- zero/excessive shot counts rejected;
- empty and whitespace-only sources rejected.

Resource limits: 16 qubits, 1 000 000 instructions per shot,
256 MiB state-vector budget, 1 000 000 shots, 4 MiB bytecode file, 65 536
instructions per program.

## 10. Known defects found and fixed during validation

| Defect | Caught by | Fix |
|---|---|---|
| `CH` lost the imaginary components and was not unitary | `tests/quantum/unitarity.rs`, `every_gate_is_unitary` | compute `s·(a+b)` / `s·(a−b)` on full amplitudes |
| Teleportation correction mapping wrong | `tests/quantum/teleportation.rs` | correction selected by the measured bit that actually determines it; verified empirically for all branches |
| Outcome bit order ambiguous across tools | integration tests | documented as "highest register first"; `r0` is the rightmost character |
| `Amplitude::Mul` used `mul_add` on exact-cancelling products | unitarity tests | replaced with explicit products |
| `--listing` flag inert | docs audit | documented; listing prints unless `--header` |

## 11. Reproducing this report

```sh
cargo build --workspace --release --locked
cargo test --workspace
cargo fmt --all -- --check
cargo clippy --all-targets -- -D warnings
./target/release/qvm run examples/bell.qvma --shots 10000 --seed 42
./target/release/qvm run examples/ghz.qvma --shots 10000 --seed 42
./target/release/qvm run examples/teleportation.qvma --shots 10000 --seed 42
cargo run -p qvm-tui --example dump_frame
```
