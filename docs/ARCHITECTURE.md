# QVM-Lite Architecture

**System design of QVM-Lite V0.1.0 — normative for structural constraints, descriptive for implementation choices.**

This document describes how the six QVM-Lite crates fit together: the
dependency graph, the pipeline from source text to measurement results, the data
model of each stage, the resource-safety strategy, the error taxonomy and the
design trade-offs behind the current architecture.

Statements using **MUST**, **MUST NOT**, **SHOULD** and **MAY** are normative
per [RFC 2119](https://www.rfc-editor.org/rfc/rfc2119); the rest describes the
reference implementation.

## Table of contents

- [1. What QVM-Lite is](#1-what-qvm-lite-is)
- [2. Workspace and dependency rules](#2-workspace-and-dependency-rules)
- [3. The pipeline](#3-the-pipeline)
- [4. Crate-by-crate design](#4-crate-by-crate-design)
  - [4.1 `qvm-isa`](#41-qvm-isa)
  - [4.2 `qvm-bytecode`](#42-qvm-bytecode)
  - [4.3 `qvm-assembler`](#43-qvm-assembler)
  - [4.4 `qvm-core`](#44-qvm-core)
  - [4.5 `qvm-cli`](#45-qvm-cli)
  - [4.6 `qvm-tui`](#46-qvm-tui)
- [5. Execution model](#5-execution-model)
- [6. Resource safety](#6-resource-safety)
- [7. Error taxonomy](#7-error-taxonomy)
- [8. Determinism](#8-determinism)
- [9. Performance characteristics](#9-performance-characteristics)
- [10. Design decisions and trade-offs](#10-design-decisions-and-trade-offs)
- [11. Build and release configuration](#11-build-and-release-configuration)
- [12. Extension points](#12-extension-points)
- [Appendix A: data-flow invariants](#appendix-a-data-flow-invariants)

---

## 1. What QVM-Lite is

QVM-Lite is a **classical state-vector simulator of quantum programs**, packaged
as an assembler, a verified bytecode format, an execution core, a command-line
tool and an interactive terminal UI.

It does **not** run on physical quantum hardware, and no part of the system
claims QPU execution. Every measurement is sampled from a seeded pseudorandom
stream on the CPU; "quantum" in this project always means "simulated by a
state-vector machine", never "executed in hardware".

The system is deliberately single-machine, single-process and single-threaded.

## 2. Workspace and dependency rules

### 2.1 Crates

| Crate | Kind | Library / binary name | Responsibility |
|---|---|---|---|
| `qvm-isa` | library | `qvm_isa` | Opcode table, instruction classes, operand layouts, architectural limits, instruction encode/decode, disassembly |
| `qvm-bytecode` | library | `qvm_bytecode` | The `QVMB` container, `Program` model, checksums, full verification |
| `qvm-assembler` | library | `qvm_assembler` | Lexer, parser, symbol table, semantic analysis, diagnostics, linking |
| `qvm-core` | library | `qvm_core` | State vector, gate kernels, quantum machine, RNG, VM, trace, run configuration |
| `qvm-cli` | library + binary | `qvm_cli` / **`qvm`** | Subcommand definitions, command implementations, output formatting |
| `qvm-tui` | library | `qvm_tui` | Ratatui/Crossterm application, layout, widgets, terminal lifecycle |

All crates share the workspace version (`0.1.0`), edition (`2021`), MSRV
(`1.86`), licence (`MIT`) and authors (`QVM-Lite Contributors`).

### 2.2 Dependency graph

```text
                        ┌───────────┐
                        │  qvm-isa  │  (no dependencies)
                        └─────┬─────┘
                              │
                        ┌─────▼────────┐
                        │ qvm-bytecode │  + thiserror
                        └─────┬────────┘
                              │
                        ┌─────▼─────────┐
                        │ qvm-assembler │  (isa + bytecode)
                        └─────┬─────────┘
                              │
        ┌───────────┐   ┌─────▼──────┐
        │ rand      │──▶│  qvm-core  │  (isa + bytecode + rand + rand_chacha + thiserror)
        │rand_chacha│   └─────┬──────┘
        └───────────┘         │
                              │
        ┌──────────┐    ┌─────▼──────┐        ┌─────────┐    ┌───────────┐
        │  clap    │───▶│  qvm-cli   │───────▶│ qvm-tui │◀───│  ratatui  │
        └──────────┘    └────────────┘        └─────────┘    │ crossterm │
                                                             └───────────┘
```

Normative rules:

1. Dependencies **MUST** point only in the direction of this graph. A lower layer
   **MUST NOT** depend on a higher one.
2. `qvm-isa` **MUST** remain dependency-free. It is the common vocabulary every
   other crate needs.
3. Simulation logic **MUST** live in `qvm-core`. `qvm-cli` and `qvm-tui` are
   presentation layers and **MUST NOT** implement gates, measurement or the shot
   loop.
4. `qvm-cli` **MAY** depend on `qvm-tui` solely to serve the `qvm tui`
   subcommand; the TUI **MUST NOT** be started by any other command.
5. External dependencies are declared once, in `[workspace.dependencies]`, and
   referenced with `workspace = true`.

### 2.3 External dependencies

| Crate | Version | Used by | Purpose |
|---|---|---|---|
| `clap` (derive) | 4.6 | `qvm-cli` | Argument parsing and help text |
| `thiserror` | 2 | `qvm-bytecode`, `qvm-core` | Error trait implementations |
| `rand` | 0.9 | `qvm-core` | RNG traits and `f64` sampling |
| `rand_chacha` | 0.9 | `qvm-core` | ChaCha20 PRNG for reproducible measurement |
| `ratatui` | 0.29 | `qvm-tui` | Widgets, layout, buffers |
| `crossterm` | 0.28 | `qvm-tui` | Terminal backend, events, raw mode |

The Rust standard library is used directly everywhere; there is no async runtime
and no unsafe code (`#![forbid(unsafe_code)]` in every crate).

## 3. The pipeline

```text
  .qvma source
      │
      │  qvm-assembler: lex → parse → collect → analyse → resolve → link
      │                 └──────────── AssemblyReport {diagnostics, program?}
      ▼
  qvm_bytecode::Program  (instructions, qubit_count, classical_registers,
                          source_map, constants, metadata)
      │
      │  qvm-bytecode: encode → bytes ──(write file)──▶  .qbc
      │  qvm-bytecode: bytes → decode → validate ──▶ Program
      ▼
  qvm_core::Vm::load(Program, RunConfig)
      │
      │  per shot: ready → step* → halted | failed
      ▼
  ExecutionSummary {counts, shots, total_steps, successful_shots,
                    duration, overhead, seed, qubits}
      │
      ├── qvm-cli::output  → histogram, summary, state dump, JSON, trace
      └── qvm-tui::ui      → live panels
```

Three properties of this pipeline are fundamental:

1. **Every stage validates its input.** The assembler validates the source, the
   bytecode loader validates the file *and* the program, `Vm::load` validates the
   configuration and the qubit budget, and the executor validates every operand
   at run time.
2. **Programs travel as `qvm_bytecode::Program`.** There is exactly one
   in-memory representation of a program; the assembler produces it, the
   bytecode layer serialises and re-verifies it, and the VM consumes it.
3. **The assembler round-trips its own output.** Before returning a program, the
   assembler encodes it and loads it again; a failure is reported as `E0500`
   (internal verification failure). This makes "the assembler produced a program
   that the loader rejects" a testable impossibility rather than an untested
   assumption.

## 4. Crate-by-crate design

### 4.1 `qvm-isa`

**Purpose:** define the stable vocabulary of the machine.

Contents:

| Module | Contents |
|---|---|
| `opcode` | `OpCode` (32 opcodes), `InstructionClass` (8 classes), `OperandLayout` |
| `instruction` | `Instruction` — a flat record `{op, q: [u8;3], c: [u8;2], addr: u16}` |
| `encoding` | `decode_body`, `decode_stream` (`DecodeStep` with byte offsets) |
| `error` | `DecodeError`, `EncodeError` |
| `limits` | Architectural limits (`MAX_QUBITS = 16`, `MAX_QUANTUM_REGISTERS = 32`, `MAX_CLASSICAL_REGISTERS = 64`, `CLASSICAL_RESULT_BITS = 16`, `MAX_INSTRUCTIONS`, `ADDRESS_MAX`, …) |
| `dis` | Textual rendering: `format_instruction`, `format_listing`, `qreg`, `creg` |
| `lib` | `ISA_MAJOR = 1`, `ISA_MINOR = 0`, `isa_version_string()`, `OPCODE_BITS = 8` |

Design notes:

- **Flat instruction record, not an enum.** A struct with fixed-width operand
  arrays makes the bytecode codec trivially lossless (encode → decode → encode
  is the identity), keeps the VM's decode loop branch-predictable and avoids a
  30-variant enum whose variants differ only in arity.
- **Operand widths are a pure function of the opcode.** `OperandLayout` is
  `const fn`, so the encoded length of an instruction is always known from its
  first byte — no length prefixes, no self-describing encoding.
- **Reserved bytes must be zero.** Unused operand slots and superfluous address
  fields are required to be zero, so a program has exactly one valid encoding.
  This is what lets the bytecode verifier trust the decoder.
- **Compile-time limit assertions.** `const _: () = assert!(…)` statements pin
  invariants such as `MAX_QUBITS <= 30` and `MAX_CLASSICAL_REGISTERS <= 64`, so
  a careless constant change fails the build instead of silently overflowing.

### 4.2 `qvm-bytecode`

**Purpose:** the on-disk container and the verified in-memory program model.

Contents:

| Module | Contents |
|---|---|
| `lib` | Magic `QVMB`, format version, `HEADER_SIZE = 36`, `SECTION_ENTRY_SIZE = 12`, `format_version_string()` |
| `file` | `Program`, `SourceMap`, `SourceLine`, `ConstantEntry`; `to_bytes`, `from_bytes`, `validate` |
| `section` | `SectionId` (`Code = 1`, `SourceMap = 2`, `Constants = 3`, `Metadata = 4`), `Section` |
| `checksum` | CRC-32 (IEEE) with a one-time-generated 256-entry table |
| `limits` | `MAX_FILE_SIZE = 4 MiB`, `MAX_INSTRUCTION_SECTION = 1 MiB`, `MAX_INSTRUCTIONS = 65 536`, `MAX_SECTIONS = 16`, … |
| `error` | `BytecodeError` — 28 structural variants |

`Program` is the single in-memory representation:

```rust
pub struct Program {
    pub instructions: Vec<Instruction>,
    pub qubit_count: u32,          // peak qubit requirement
    pub classical_registers: u16,  // width of the outcome bit string
    pub source_map: SourceMap,     // instruction → source location
    pub constants: Vec<String>,    // entry 0 = source name
    pub metadata: Vec<(String, String)>, // sorted key=value
}
```

Design notes:

- **Hand-written byte codec.** The format is defined byte by byte, so it does
  not depend on Rust layout, padding or `usize` width. A file written on one
  platform loads identically on another.
- **Verification is part of parsing.** `from_bytes` returns a `Program` only
  after 27 ordered checks (see `docs/BYTECODE-SPEC.md` §9), the last of which
  re-validates every instruction semantically. A `Program` value therefore
  carries an invariant: *it came either from the assembler or from a verified
  file*.
- **The `Code` section has no checksum, deliberately.** A CRC proves transit
  integrity, not validity. QVM-Lite therefore relies on full re-decoding and
  re-validation, which catches corrupted opcodes and operand bytes as well as
  well-formed-but-different instructions. See `docs/BYTECODE-SPEC.md` §7.3.
- **Deterministic output.** No timestamps, no hash-ordered collections:
  assembling the same source twice produces byte-identical files.

### 4.3 `qvm-assembler`

**Purpose:** translate `.qvma` text into a verified `Program` with high-quality
diagnostics.

Contents:

| Module | Contents |
|---|---|
| `lexer` | `lex(source) → LexedFile`; tokens, comments, string escapes, spans |
| `parser` | `parse(LexedFile) → (Ast, Vec<Diagnostic>)`; line grammar, operand arity/kind checks |
| `ast` | `Item::{Label, Instruction, Directive}`, `Expr`, `ExprKind`, `operand_signature` |
| `symbols` | `Symbols` — labels, `.equ` constants, register aliases; duplicate detection |
| `assembler` | `assemble_str`, `assemble_file`; `FlowState` analysis, name resolution, linking, program construction, round-trip |
| `diagnostic` | `DiagnosticCode` (stable codes), `Severity`, `Span`, `Diagnostic`, caret rendering |

Pipeline inside `assemble_inner`:

```text
lex ──▶ [diagnostics]
  │
parse ──▶ AST ──▶ [diagnostics]
  │
collect (labels bound to instruction indices, .equ/.alias, declarations)
  │
  ├── errors so far? ──▶ return report (no program)
  │
  ├── FlowState::analyse   : QALLOC/QFREE liveness, peak qubits, MEASURE_ALL,
  │                          classical read/write sets, unused qubits, HALT presence
  ├── resolve              : registers, aliases, constants, labels, +N/-N patching
  └── warn_style           : redundant gates, unreachable code, NOP, QFREE,
                             unobserved measurements, unused aliases
  │
  ├── errors? ──▶ return report
  │
build_program → Program → to_bytes → from_bytes (round trip) ──▶ verified Program
```

Design notes:

- **Diagnostics never abort the pipeline.** The lexer and parser are
  error-tolerant (an invalid token becomes an `Invalid` token plus a diagnostic),
  so a user sees all their mistakes in one run. Linking is skipped only once an
  error is known to exist.
- **Two-pass name resolution.** Collection first, resolution second, which makes
  forward label references work naturally.
- **Stable diagnostic codes.** `E0100`–`E0500` for errors and `W1100`–`W1107` for
  warnings; the numeric value is public API (`DiagnosticCode::as_str()`).
- **Liveness is linear, not flow-sensitive.** `QALLOC`/`QFREE` are tracked in
  source order. This is simple, predictable and cheap; a register used on a path
  that skipped its `QALLOC` is caught at run time, not at assembly time. See
  `docs/ASSEMBLY-SPEC.md` §9 for the consequences.
- **Warnings are advisory.** They never block output unless `--deny-warnings` is
  passed to `qvm assemble`.

### 4.4 `qvm-core`

**Purpose:** everything needed to run a program, and nothing else.

Layer diagram (bottom to top):

```text
┌──────────────────────────────────────────────────────────────┐
│ Vm            instruction loop, PC, shots, fuel, trace        │
├──────────────────────────────────────────────────────────────┤
│ QuantumMachine  shot lifecycle, register→qubit binding,       │
│                 measurement, QALLOC/QFREE/RESET/QRESET        │
├──────────────────────────────────────────────────────────────┤
│ StateVector     2^n complex amplitudes + gate kernels         │
├──────────────────────────────────────────────────────────────┤
│ Amplitude       f64 complex arithmetic                        │
│ rng::Sampler    ChaCha20Rng, seeded sampling                  │
└──────────────────────────────────────────────────────────────┘
```

| Module | Responsibility |
|---|---|
| `amplitude` | Complex `f64` pairs with `+, -, *, /`, conjugate, norm, phase helpers |
| `state` | `StateVector`: 2ⁿ amplitudes, gate kernels, projection, probabilities, renormalisation |
| `gates` | `apply(state, op, qubits)` — dispatch from an `OpCode` to a kernel |
| `machine` | `QuantumMachine`: one shot's qubit pool, register binding, classical file, measurements |
| `rng` | `Sampler`: seeded ChaCha20 wrapper; `next_unit()`, `sample_cumulative()`, `fork()` |
| `config` | `RunConfig` and default limits |
| `trace` | `Trace`: bounded ring buffer of `StepRecord`s; `StepStatus` |
| `vm` | `Vm`: state machine, `step`, `run_shot`, `run`, `snapshot`, `ExecutionSummary`, `OutcomeCounts` |

Key invariants:

1. **Little-endian basis ordering.** `q0` is the least significant bit of the
   basis index; `kron(state, |0⟩)` therefore appends a qubit by keeping the old
   amplitudes in the lower half. Every kernel is written against this rule.
2. **Bindings are stable for a shot.** `register → qubit` never changes while the
   register is live, so qubit indices stay valid for the whole shot.
3. **Qubits are append-only within a shot.** `QALLOC` and `QRESET` always take a
   *new* pool index; `QFREE` releases only the name. This is why a program that
   allocates more than 16 qubits in a shot fails even if it frees registers — the
   documented V0.1.0 limitation.
4. **Every shot is independent.** `reset_shot` rebuilds the state as |0…0⟩,
   unbinds all registers, zeroes the classical file and clears the measurement
   log.
5. **One code path for step and run.** `run_shot` is a loop over `step`; the TUI
   single-steps and the CLI runs through exactly the same logic.

`Vm` is a state machine:

```text
        load()
          │
          ▼
      ┌────────┐  step()   ┌────────┐
      │ Ready  │──────────▶│Halted  │
      │(pc=n)  │  on HALT   │(steps) │
      └───┬────┘            └────────┘
          │ step() error
          ▼
      ┌────────┐
      │ Failed │
      │(pc,msg)│
      └────────┘
          ▲
          └── reset_shot() ──▶ Ready (next shot)
```

### 4.5 `qvm-cli`

**Purpose:** a thin, scriptable shell around the library crates.

| Module | Responsibility |
|---|---|
| `cli` | clap derive definitions: `Cli`, `Command`, `ExecutionArgs`, `AssembleArgs`, `RunArgs`, `ExecArgs`, `InspectArgs`, `TuiArgs` |
| `commands` | One function per subcommand, each returning `CommandOutcome {exit_code, stdout, stderr}` |
| `output` | Histogram, summary block, state dump, JSON encoding, escaping |
| `main` | Parse arguments, dispatch, emit output, map the exit code |

Design notes:

- **Commands return output instead of printing it.** Every command builds a
  `CommandOutcome`; `main` writes it. This makes the commands callable from unit
  tests without capturing process streams.
- **Input type detection.** `qvm run` accepts both `.qvma` and `.qbc`: by
  extension, falling back to sniffing the `QVMB` magic.
- **Exit codes are documented and stable:** `0` success, `1` verification or
  execution failure, `2` usage error (missing/unreadable file, invalid
  configuration, bad arguments).

### 4.6 `qvm-tui`

**Purpose:** an interactive view over `qvm_core::Vm`.

| Module | Responsibility |
|---|---|
| `app` | `App`: loaded programs, key handling, run/step/pause, bookkeeping |
| `layout` | Pure `(width, height) → LayoutRects` with four tiers |
| `ui` | Ratatui widgets for six panels, palette, help overlay |
| `terminal` | Raw mode, alternate screen, event loop, restoration, `run_cli` |

See `docs/TUI-DESIGN.md` for the complete design.

## 5. Execution model

### 5.1 One instruction

`Vm::step`:

1. If the VM is not `Ready`, return `Ok(None)` (a no-op — this keeps "press S
   repeatedly" simple).
2. Fetch `instruction_at(pc)`; if the PC is out of range, fail with
   `ProgramCounterOutOfRange`.
3. Check the per-shot fuel (`steps_in_shot < max_steps_per_shot`) and the global
   budget; fail with `FuelExhausted` / `GlobalFuelExhausted` if exceeded.
4. Execute the opcode (see `docs/ISA-SPEC.md` §8–§13):
   - control instructions update the PC;
   - `QALLOC`/`QFREE`/`QRESET`/`RESET` manipulate the binding table;
   - gates resolve registers to qubits and call a `StateVector` kernel, then
     check the state's numerical health;
   - measurements sample from `Sampler`, project the state and write a classical
     register.
5. Push a `StepRecord` into the trace ring buffer.
6. Return the record, or fail the shot.

### 5.2 One shot

`Vm::run_shot`: call `step` until it reports `None` (finished) or fails.

### 5.3 A run

`Vm::run`:

```text
restart()                     // clears counts, trace and shot log
for shot in 0..config.shots:
    reset_shot()              // fresh machine → Ready
    run_shot()                // to HALT (or failure)
aggregate: ExecutionSummary {counts, shots, total_steps, durations, seed}
```

The summary distinguishes **successful shots** (those that reached `HALT`) from
failed ones. A failure aborts the run: `run` returns the first error.

### 5.4 Outcome aggregation

After each shot the classical register file is rendered as a bit string with
highest register first (`r0` is the rightmost bit) and aggregated in a
`BTreeMap<String, u64>`. Ordering is therefore
deterministic (bit-string order for iteration, descending count for display).

## 6. Resource safety

QVM-Lite is designed so that no input can make it hang or exhaust memory. Four
independent limits apply:

| Layer | Limit | Enforced by |
|---|---|---|
| Architecture | 16 qubits → 65 536 amplitudes → 16 MiB state | `qvm-isa`, `qvm-core`, bytecode verifier |
| Program size | 65 536 instructions, 4 MiB file, 1 MiB code section | bytecode verifier |
| Per-shot fuel | 1 000 000 instructions (default) | `Vm::step` |
| Memory budget | 256 MiB (default), checked before every state-vector allocation | `StateVector::new` / `QuantumMachine` |
| Shot count | 1 000 000 (default maximum) | `RunConfig::validate` |
| Trace memory | 16 384 records (CLI `--trace`), 256 otherwise, 4096 in the TUI | `Trace` ring buffer |

The trace is a **ring buffer** (`VecDeque` with capacity), so a looping program
cannot grow it without bound; evicted records are counted and reported.

`RunConfig::state_bytes(n)` computes the exact state-vector size (`2ⁿ × 16`
bytes) so the budget check happens before allocation rather than after.

## 7. Error taxonomy

Each layer has its own typed error enum; nothing uses stringly-typed errors
internally.

| Layer | Error type | Examples |
|---|---|---|
| Assembly source | `qvm_assembler::Diagnostic` with `DiagnosticCode` | `E0400` unallocated register, `W1100` unused qubit |
| Bytecode container | `BytecodeError` | `BadMagic`, `SectionChecksum`, `InvalidJumpTarget` |
| Instruction codec | `DecodeError`, `EncodeError` | `UnknownOpcode`, `UnexpectedEnd`, `RegisterOutOfRange` |
| State vector | `StateError` | `QubitOutOfRange`, `MemoryBudgetExceeded`, `NumericalFailure` |
| Quantum machine | `MachineError` | `RegisterNotLive`, `RegisterAlreadyLive`, `TooManyQubits` |
| VM | `VmError` | `ProgramCounterOutOfRange`, `FuelExhausted`, `QubitBudget` |
| CLI | `CommandOutcome` (exit code + text) | exit `1` / `2` |
| TUI | `Result<(), String>` at the boundary | `terminal error: …` |

Errors convert upward (`From<MachineError> for VmError`,
`From<StateError> for VmError`) so the VM can propagate lower-layer failures
without losing information.

**Panics are not part of the contract.** Library code returns `Result` for every
input-dependent failure. The only documented panic is
`StateVector::zeros`, which is reserved for callers that have already validated
the qubit count (the VM does).

## 8. Determinism

| What | Deterministic? | How |
|---|---|---|
| Assembly → bytecode | yes, byte-identical | no timestamps or hash ordering |
| Bytecode → program | yes | verified parse |
| Measurement outcomes | yes, given `--seed` | ChaCha20 seeded via `seed_from_u64` |
| Outcome counts | yes, given `--seed` | same PRNG stream, same shot order |
| Floating-point state | yes on one target; cross-target not verified | binary64 arithmetic |
| Wall-clock fields | no | `Instant::elapsed` |

Without `--seed`, the initial seed is derived from the system time in
nanoseconds, the address of a stack local and the process id, mixed through a
SplitMix64 finaliser. The chosen seed is reported in the summary so a run can be
replayed.

## 9. Performance characteristics

- **Gate application is O(2ⁿ)** per gate, touching only the pairs/sets of
  amplitudes that the mask selects — no full-matrix multiplication.
- **Measurement** is O(2ⁿ) for the marginal probability, the projection and the
  renormalisation.
- **State growth** on `QALLOC` copies the whole vector O(2ⁿ), which is
  amortised O(1) per qubit.
- **Shots** cost one fresh state vector each; a small program (≤ 8 qubits)
  reuses a hot allocation path and reaches the throughputs shown in the README
  (hundreds of thousands of shots per second on a debug build in this
  environment).
- Simulation is **single-threaded**; there is no parallelism and no GPU path.

Measured throughput figures are hardware-dependent and are included only as
illustrations in `README.md`; no performance target is normative in V0.1.0.

## 10. Design decisions and trade-offs

| Decision | Alternative rejected | Why |
|---|---|---|
| Classical state-vector simulation | Hardware execution, tensor networks, MPS | Small, auditable, exact for ≤ 16 qubits; no hardware claim |
| 16-qubit hard cap | Configurable larger state | Keeps memory bounded by construction (16 MiB) and validation cheap |
| Append-only qubits per shot | Free-list reuse of qubit indices | Stable bindings make every kernel trivially correct; reuse is a V0.2 candidate |
| Hand-written bytecode codec | `serde`/`bincode`, `repr(C)` structs | Stable across platforms, little-endian throughout, one valid encoding per program |
| `Code` section without CRC | CRC over the code section | Full re-validation is strictly stronger; a CRC would add a format constraint without adding safety |
| Flat `Instruction` struct | One enum variant per opcode | Lossless codec, branch-predictable decode loop, no arity-code duplication |
| Stable diagnostic codes | Free-form messages only | Testable, greppable, documentable |
| TUI as a thin `Vm` client | Separate simulator in the UI | One execution core means one set of semantics to audit |
| Synchronous `R` in the TUI | Background execution thread | No threading, no data races, trivially testable; blocking is acceptable at these sizes |
| Layout as a pure function | Widget-driven responsive layout | Testable at every size without a terminal |

## 11. Build and release configuration

Workspace profiles:

```toml
[profile.release]
opt-level = 3
lto = "thin"
codegen-units = 1
panic = "unwind"       # the TUI panic hook must be able to restore the terminal

[profile.bench]
opt-level = 3
lto = "thin"

[profile.dev.package."*"]
opt-level = 2          # dependencies optimised once: keeps test/clippy fast
```

- `panic = "unwind"` is required: the TUI installs a panic hook that restores the
  terminal before the default hook prints the message. `panic = "abort"` would
  break that contract.
- Every crate enforces `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]` and
  `#![warn(clippy::pedantic)]`.

## 12. Extension points

The architecture anticipates these changes without restructuring:

| Extension | Where it lands |
|---|---|
| New gate / opcode | `qvm-isa` table + `qvm-core` kernel and VM arm + tests; bump `ISA_MINOR` |
| New directive | `qvm-assembler` parser and `collect` + `docs/ASSEMBLY-SPEC.md` |
| New diagnostic | `DiagnosticCode` variant + `explanation()` + spec table |
| New CLI flag | `qvm-cli::cli` + `RunConfig`/`AssembleArgs` + README tables |
| New TUI panel | `qvm-tui::layout` tier + `ui` draw function + `docs/TUI-DESIGN.md` |
| Qubit reuse after `QFREE` | `QuantumMachine::grow_and_take` (a free list) + spec change |
| Multi-threaded shots | `Vm::run` (shots are independent) without touching `qvm-core` semantics |

## Appendix A: data-flow invariants

These invariants hold across the whole system and are worth stating explicitly:

1. **A `Program` is verified.** Any `Program` reachable by a user either came
   from the assembler (which round-trips it) or from `Program::from_bytes`
   (which fully validates it). Hand-constructed programs are a library-only
   concern and are the caller's responsibility.
2. **Instruction addresses are indices.** Byte offsets appear only in
   disassembly listings and bytecode diagnostics.
3. **Highest register first.** Outcome bit strings are ordered by descending
   classical register index, so `r0` is the rightmost bit.
4. **`q0` is the least significant bit.** Basis-state display is
   most-significant-first, so the two orderings are exact mirrors; both are
   documented and tested.
5. **One shot = one fresh machine.** No state leaks between shots.
6. **One simulation core.** CLI and TUI call the same `Vm` methods.
7. **No unvalidated bytes are executed** — and because `Code` is unchecksummed,
   that guarantee rests on full re-validation rather than on a CRC.
