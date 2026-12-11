<p align="center">
  <img src="docs/assets/logo.svg" width="104" height="104" alt="QVM-Lite logo">
</p>

<h1 align="center">QVM-Lite</h1>

<p align="center">
  <b>Quantum assembly language &amp; virtual machine</b><br>
  Classical state-vector simulation on a CPU — written in Rust
</p>

<p align="center">
  <a href="CHANGELOG.md"><img src="https://img.shields.io/badge/version-0.1.0-5EC8F0" alt="version 0.1.0"></a>
  <img src="https://img.shields.io/badge/license-MIT-5EC8F0" alt="MIT license">
  <img src="https://img.shields.io/badge/tests-315%20passing-7ED37E" alt="315 tests passing">
  <img src="https://img.shields.io/badge/platforms-Windows%20%7C%20Ubuntu%20%7C%20macOS-4E9AD9" alt="platforms">
</p>

<p align="center">
  <img src="docs/assets/hero-banner.svg" alt="QVM-Lite banner">
</p>

---

### Contact the Author

**Lei Meng**

📧 [evangel2022@163.com](mailto:evangel2022@163.com)

For collaboration, technical discussion, feedback and project inquiries, feel free to contact the author.

---

## What is QVM-Lite?

QVM-Lite assembles QVM assembly (`.qvma`), stores verified programs as QVM
bytecode (`.qbc`), and executes them against a simulated quantum state. It also
ships an interactive terminal interface for stepping through a program and
watching the state vector change.

> **QVM-Lite is a classical simulator of quantum programs.** It does **not** run
> on physical quantum hardware, and it makes no claim of QPU execution. Every
> measurement outcome is produced by a seeded pseudorandom number generator on
> the CPU.

> **Scope of V0.1.0:** at most **16 qubits** (`MAX_QUBITS = 16`); **no** GPU
> acceleration is claimed; **no** claim of full OpenQASM compatibility.

[简体中文](README.zh-CN.md) · [Architecture](docs/ARCHITECTURE.md) ·
[ISA specification](docs/ISA-SPEC.md) ·
[Bytecode specification](docs/BYTECODE-SPEC.md) ·
[Assembly specification](docs/ASSEMBLY-SPEC.md) ·
[TUI design](docs/TUI-DESIGN.md) · [Changelog](CHANGELOG.md)

---

## Architecture overview

<p align="center">
  <img src="docs/assets/architecture-overview.svg" alt="QVM-Lite architecture: Assembly → Assembler → Bytecode → VM → State Vector">
</p>

A program travels through five stages, each a separate crate with its own
tests: **assembly source**, the **assembler**, the **`QVMB` bytecode container**,
the **virtual machine**, and the **state-vector simulator** that hosts the
quantum gates, measurement and classical registers.

## Table of contents

- [What is QVM-Lite?](#what-is-qvm-lite)
- [Architecture overview](#architecture-overview)
- [Features](#features)
- [Quick start](#quick-start)
- [Quantum examples](#quantum-examples)
- [Example output](#example-output)
- [The four example programs](#the-four-example-programs)
- [CLI reference](#cli-reference)
- [Assembly at a glance](#assembly-at-a-glance)
- [The interactive TUI](#the-interactive-tui)
- [Cross-platform validation](#cross-platform-validation)
- [Architecture limits](#architecture-limits)
- [Default run limits](#default-run-limits)
- [Workspace layout](#workspace-layout)
- [Building and testing](#building-and-testing)
- [Determinism and reproducibility](#determinism-and-reproducibility)
- [Known limitations (V0.1.0)](#known-limitations-v010)
- [License check](#license-check)
- [License](#license)

---

## Features


- **Complete toolchain in one binary.** Assemble, run, disassemble, inspect and
  interactively explore a program - no external tools required.
- **Verified bytecode container.** The `QVMB` format carries a CRC-32 header,
  per-section checksums for every section except `Code`, and a section table
  that is bounds-checked. Loading re-validates *every instruction*, which is why
  the `Code` section deliberately does not carry a checksum of its own.
- **Deterministic measurements.** With `--seed`, a program produces identical
  outcome counts on every platform and every run. Randomness comes from a
  ChaCha20 PRNG (`rand_chacha`).
- **Resource safety by construction.** Hard architectural limits (16 qubits),
  a per-shot instruction fuel budget (default 1 000 000), a state-vector memory
  budget (default 256 MiB) and a shot ceiling (default 1 000 000) mean a
  malicious or buggy program cannot hang the machine or exhaust memory.
- **Stable diagnostics.** Every assembler error and warning has a stable code
  (`E0400`, `W1100`, ...), a source span, a caret snippet and, where possible, a
  fix-it hint.
- **Two front ends, one core.** The CLI and the TUI are thin shells around the
  same `Vm`; neither re-implements simulation logic.
- **Testable UI.** Layout and rendering are pure functions of application state,
  so the TUI is exercised headlessly with Ratatui's `TestBackend`.

## Quick start

Requirements: Rust 1.86 or newer (edition 2021).

```console
$ git clone https://github.com/qvm-lite/qvm-lite
$ cd qvm-lite
$ cargo build -p qvm-cli
```

Run a bundled example directly from source:

```console
$ ./target/debug/qvm run examples/bell.qvma --shots 10000 --seed 42
```

Assemble it to bytecode, inspect the bytecode, then execute the bytecode:

```console
$ ./target/debug/qvm assemble examples/bell.qvma -o bell.qbc
$ ./target/debug/qvm inspect bell.qbc
$ ./target/debug/qvm exec bell.qbc --shots 10000 --seed 42
```

Start the interactive interface:

```console
$ ./target/debug/qvm tui examples/bell.qvma
```

On Windows use `.\target\debug\qvm.exe` instead of `./target/debug/qvm`.

## Quantum examples

<p align="center">
  <img src="docs/assets/quantum-examples.svg" alt="Superposition, Bell state and GHZ state outcome distributions">
</p>

Superposition, the Bell state and the GHZ state as produced by the simulator.
The bars are the **exact probabilities** computed from the state vector; the
shipped programs reproduce them through repeated measurement.

## Example output

The following is real output from `qvm run examples/bell.qvma --shots 10000 --seed 42`
(captured in this repository's development environment):

```text
  state             count  frequency  histogram
  ---------- ------------ ----------  ----------------------------------------
  00                 5011     50.11%  
  11                 4989     49.89%  

Execution summary
  qubits          : 2
  shots           : 10000
  successful      : 10000
  instructions    : 70000
  seed            : 42
  elapsed         : 33.049 ms
  throughput      : 302577 shots/s
```

Only `00` and `11` appear - never `01` or `10` - because the two qubits are
entangled. All 10 000 shots completed successfully.

> **The numbers depend on the seed.** `--seed 42` reproduces exactly the outcome
> counts above on any platform; a different seed, or omitting `--seed` entirely
> (which draws a fresh seed from the system clock, process id and a stack
> address at start-up), produces different counts. The `elapsed` and
> `throughput` lines are wall-clock measurements, so they differ between runs
> even with a fixed seed - the values shown here are from one specific machine
> and are illustrative only.

`--json` produces the same information as a machine-readable document:

```console
$ ./target/debug/qvm run examples/bell.qvma --shots 100 --seed 42 --json
```

```json
{
  "qubits": 2,
  "shots": 100,
  "successful_shots": 100,
  "instructions": 700,
  "seed": 42,
  "elapsed_ms": 0.340100,
  "shots_per_second": 294031.167,
  "counts": {
    "11": { "count": 60, "frequency": 0.600000000000 },
    "00": { "count": 40, "frequency": 0.400000000000 }
  }
}
```

The `counts` object is fully reproducible with the seed; `elapsed_ms` and
`shots_per_second` vary from run to run.

## The four example programs

All four programs live in [`examples/`](examples) and are also compiled into the
TUI (`qvm tui` with no argument starts on them). They are listed by
`qvm examples`.

| Program | Qubits | What it shows | Representative result (`--shots 1000`) |
|---|---|---|---|
| [`superposition.qvma`](examples/superposition.qvma) | 1 | `H` on one qubit: a fair coin flip | `0` 490 / `1` 510 (`--seed 7`) |
| [`bell.qvma`](examples/bell.qvma) | 2 | Bell pair - perfectly correlated outcomes | `00` / `11` only |
| [`ghz.qvma`](examples/ghz.qvma) | 3 | 3-qubit GHZ state plus a `BARRIER` | `000` 510 / `111` 490 (`--seed 42`) |
| [`teleportation.qvma`](examples/teleportation.qvma) | 3 | Classical feedback with `JMP_IF` + `X` | verification bit `r0 = 1` in every shot |

The **teleportation** example teleports the *known* state `|1>` (prepared with
`X q0`). Bob's correction is selected from the measured Bell-basis bit `r2`
via `JMP_IF`, and the closing `MEASURE q2, r0` reads `1` in every shot. If the
classical feedback were wrong, roughly half of the shots would report `0`.
Because the counterfactual branch is important, the test suite additionally
checks that Bob's correction path differs from shot to shot.

## CLI reference

The binary is `qvm` (crate `qvm-cli`). Run `qvm <subcommand> --help` for the
authoritative flag list.

### Subcommands

| Command | Purpose |
|---|---|
| `qvm assemble <INPUT>` | Assemble a `.qvma` source file into a `.qbc` bytecode file |
| `qvm run <INPUT>` | Assemble and run a `.qvma` file - or run a `.qbc` file directly |
| `qvm exec <INPUT>` | Run an existing `.qbc` bytecode file |
| `qvm inspect <INPUT>` | Describe a `.qbc` file: header fields, metadata and instruction listing |
| `qvm tui [INPUT]` | Start the interactive terminal interface |
| `qvm examples` | List the built-in example programs |

`qvm run` detects the input type by extension (`.qbc`/`.qvmb` are bytecode,
`.qvma`/`.asm` are source) and falls back to sniffing the four-byte `QVMB` magic
for unknown extensions.

### Flags

**`qvm assemble`**

| Flag | Default | Meaning |
|---|---|---|
| `-o, --output <PATH>` | `<input>.qbc` | Output bytecode path |
| `--deny-warnings` | off | Treat warnings as errors: nothing is written and the exit code is `1` |
| `-v, --verbose` | off | Also print the classical-register count, the format version and the instruction listing |
| `-h, --help` | - | Print help |

**`qvm run` and `qvm exec`** (shared execution options)

| Flag | Default | Meaning |
|---|---|---|
| `-n, --shots <N>` | `1` | Number of independent shots |
| `--seed <N>` | none | PRNG seed for reproducible measurements |
| `--max-steps <N>` | `1000000` | Maximum instructions per shot (infinite-loop protection) |
| `--max-memory-mb <N>` | `256` | Maximum state-vector memory in MiB |
| `--trace` | off | Print every executed instruction |
| `--state` | off | Print the final state vector (basis states with non-zero amplitude) |
| `--json` | off | Print the execution summary as JSON |

**`qvm inspect`**

| Flag | Default | Meaning |
|---|---|---|
| `-l, --listing` | off | Print the disassembled listing |
| `--header` | off | Print the header fields and metadata only, without the listing |
| `--json` | off | Print the structure as JSON |

> Note: the text listing is printed by default; `--listing` is currently inert.
> Use `--header` to suppress it.

**`qvm tui`**

| Flag | Default | Meaning |
|---|---|---|
| `<INPUT>` (positional, optional) | built-in examples | A `.qvma` or `.qbc` file to load alongside the four built-in examples |
| `--seed <N>` | none | PRNG seed for the measurements of the TUI session |

### Exit codes

| Code | Meaning |
|---|---|
| `0` | Success |
| `1` | Execution or verification failure: assembly errors, invalid bytecode, runtime failure, or `--deny-warnings` with warnings present |
| `2` | Usage error: bad arguments, unknown subcommand, unreadable input or output file, invalid run configuration |

## Assembly at a glance

```asm
# bell.qvma - the Bell state (Phi+): (|00> + |11>) / sqrt(2)
.source "bell.qvma"
.name "bell"
.desc "Bell pair: perfectly correlated measurement outcomes"

QALLOC q0
QALLOC q1

        H q0                 ; superposition on q0
        CNOT q0, q1          ; flip q1 when q0 is |1>
        MEASURE q0, r0
        MEASURE q1, r1

HALT
```

- One instruction or directive per line, optionally preceded by any number of
  `label:` definitions.
- Comments: `#`, `//` and `;` to end of line; `/* ... */` may span lines.
- Mnemonics are case-insensitive (`h q0` and `H q0` both assemble to `H q0`).
- Jump targets may be a label, an integer instruction index, or a relative
  offset `+N` / `-N` measured from the address of the *next* instruction.
- Every program must contain `HALT`.

The full grammar, directive set and diagnostic-code table are in
[`docs/ASSEMBLY-SPEC.md`](docs/ASSEMBLY-SPEC.md).

## The interactive TUI

<p align="center">
  <img src="docs/assets/qvm-tui.png" alt="QVM-Lite TUI running examples/teleportation.qvma">
</p>

<p align="center"><sub>
Real console capture of <code>qvm tui examples/teleportation.qvma</code> after
pressing <code>R</code>. Six panels: assembly listing, quantum state,
measurement histogram, and the execution trace showing the classical feedback
jump <code>JMP_IF r2, 13</code> taken as <code>JMP 14</code>.
</sub></p>


`qvm tui` opens a six-panel interface built with **Ratatui 0.29** and
**Crossterm 0.28**:

| Panel | Contents |
|---|---|
| Header | Title, version, program name, `pc n/N  \|  shot k/K  \|  MODE`, current instruction |
| Assembly | Instruction listing with a `` marker on the program counter |
| Quantum State | Basis states above a probability threshold with amplitude and \|a\| |
| Measurement | Outcome histogram of the shots accumulated so far |
| Execution Trace | The most recent executed instructions |
| Footer | Key help and the last error |

| Key | Action |
|---|---|
| `R` | Run the program (all queued shots) |
| `S` | Step one instruction |
| `P` | Pause / continue |
| `E` | Switch to the next example program |
| `H` or `?` | Toggle the help overlay |
| `B` | Restart the current program |
| `T` | Toggle the compact execution trace |
| `` / `` | Scroll the assembly panel |
| `Q` or `Esc` | Quit and restore the terminal |

The layout degrades gracefully with the terminal size: Full at >= 100x30,
Compact at >= 70x20, Minimal at >= 40x12, and a single explanatory message below
that. The terminal is restored on normal exit, on error and on panic.

See [`docs/TUI-DESIGN.md`](docs/TUI-DESIGN.md) for the complete design.

## Cross-platform validation

<p align="center">
  <img src="docs/assets/cross-platform-ci.svg" alt="CI results for Windows, Ubuntu and macOS">
</p>

Every push runs the full suite on three operating systems in
[GitHub Actions](https://github.com/evangel2022/QVM-Lite/actions/runs/48193404311):

| Platform | Runner | Test suites | Tests passed | Failures |
|---|---|---:|---:|---:|
| Windows | `windows-latest` | 28 | **315** | 0 |
| Ubuntu | `ubuntu-latest` | 28 | **315** | 0 |
| macOS | `macos-latest` | 28 | **315** | 0 |

On each platform CI also builds in release mode, runs `cargo fmt --check`,
`cargo clippy -- -D warnings`, and executes all four examples through
`run → assemble → exec → inspect` plus a same-seed reproducibility check.

## Architecture limits

These are hard limits of ISA v1, enforced by the assembler, the bytecode
verifier and the VM alike.

| Limit | Value | Notes |
|---|---|---|
| Qubits (state vector) | **16** | 2 = 65 536 amplitudes; 16 MiB at 2 x `f64` per amplitude |
| Quantum registers | **32** (`q0`..`q31`) | At most 16 can be *live* at once because of the qubit limit |
| Classical registers | **64** (`r0`..`r63`) | Backed by one 64-bit word |
| Registers in the summary bit string | **16** (`r0`..`r15`) | Only the first 16 classical registers appear in the run summary; all 64 are executable |
| Jump addresses | **`u16`** | Targets are instruction indices, valid range `0..instruction_count-1` |
| Instructions per program | 65 536 | |
| Bytecode file size | 4 MiB | Loader rejects larger files before allocating |

## Default run limits

Tunable at run time through `RunConfig` and the matching CLI flags.

| Limit | Default | CLI flag |
|---|---|---|
| Shots per run | 1 | `-n, --shots` |
| Instructions per shot (fuel) | 1 000 000 | `--max-steps` |
| State-vector memory budget | 256 MiB | `--max-memory-mb` |
| Maximum shots accepted | 1 000 000 | - (validated, exceeding it is a usage error) |
| Trace records retained | 16 384 (CLI, `--trace`) | - |

`RunConfig.max_total_steps` provides an additional global budget across all
shots; it is `0` (unlimited) and is not exposed on the command line.

## Workspace layout

A Cargo workspace of **six crates**:

```
qvm-lite/
 Cargo.toml                 workspace manifest (version 0.1.0, edition 2021, Rust 1.86)
 README.md                  this file
├── README.zh-CN.md            Simplified Chinese translation
 CHANGELOG.md               Keep a Changelog history
 CONTRIBUTING.md            how to build, test and contribute
 LICENSE                    MIT
 crates/
    qvm-isa/               opcodes, operand layouts, limits, instruction codec
    qvm-bytecode/          the QVMB container: file, sections, checksums
    qvm-assembler/         lexer, parser, symbols, semantic checks, diagnostics
    qvm-core/              state vector, gates, machine, RNG, VM, trace
    qvm-cli/               the `qvm` binary (assemble/run/exec/inspect/tui/examples)
    qvm-tui/               Ratatui + Crossterm interface
 docs/                      normative specifications
 examples/                  superposition, bell, ghz, teleportation
```

| Crate | Depends on |
|---|---|
| `qvm-isa` | *(nothing)* |
| `qvm-bytecode` | `qvm-isa`, `thiserror` |
| `qvm-assembler` | `qvm-isa`, `qvm-bytecode` |
| `qvm-core` | `qvm-isa`, `qvm-bytecode`, `rand`, `rand_chacha`, `thiserror` |
| `qvm-cli` | `qvm-isa`, `qvm-bytecode`, `qvm-assembler`, `qvm-core`, `qvm-tui`, `clap` |
| `qvm-tui` | `qvm-isa`, `qvm-bytecode`, `qvm-assembler`, `qvm-core`, `ratatui`, `crossterm` |

Data flows in one direction: assembly text -> `qvm-assembler` -> `qvm-bytecode`
`Program` -> `qvm-core` `Vm` -> CLI/TUI presentation. See
[`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md).

## Building and testing

```console
$ cargo build                     # build every crate (debug)
$ cargo build --release -p qvm-cli
$ cargo test                      # run the test suites
$ cargo clippy --all-targets
$ cargo fmt --check
```

The release profile uses `opt-level = 3`, thin LTO and one codegen unit;
dependencies are compiled at `opt-level = 2` even in the dev profile so that
`cargo test` and `cargo clippy` stay fast.

Test status in this environment (Windows, debug profile, at the time these docs
were written): `qvm-isa` 17 passed, `qvm-bytecode` 14 passed, `qvm-core` 77
passed, `qvm-cli` 18 passed, `qvm-tui` 32 passed. `qvm-assembler` reported 45
passed and 1 failed: `assembler::tests::aliases_and_constants_work` fails
because its fixture never writes `r0` before `JMP_IF RES, end` reads it, which
the linker now reports as `E0404`. That is a stale test fixture rather than a
documentation question, and it is tracked separately - see
[`CONTRIBUTING.md`](CONTRIBUTING.md#known-failing-test).

## Determinism and reproducibility

- Measurement outcomes are drawn from `rand_chacha::ChaCha20Rng`, seeded with
  `seed_from_u64(--seed)`. The same seed yields the same sequence of `f64`
  values in `[0, 1)` on every platform, so outcome counts are reproducible.
- Each shot resets the quantum machine to `|0...0>`, clears the classical
  registers and resets the program counter; only the aggregated counts and
  timing statistics carry over. Shots are therefore statistically independent.
- Without `--seed`, a seed is derived from the system clock, the process id and
  a stack address at start-up. The summary prints the seed that was used, so a
  run can be replayed.
- Bytecode encoding is deterministic: assembling the same source twice produces
  byte-identical output (no timestamps, no hash ordering).
- Wall-clock fields (`elapsed`, `throughput`, `elapsed_ms`,
  `shots_per_second`) naturally differ between runs.

## Known limitations (V0.1.0)

- **No dynamic qubit reuse.** `QFREE` releases the register *name*, not the
  physical qubit: qubits are appended to the state vector and never reclaimed
  until the shot ends. A program that performs more than 16 `QALLOC`s in one
  shot exhausts the qubit pool even if it frees registers along the way.
  (`QRESET` frees and re-allocates, so it also consumes a fresh qubit.)
- **At most 16 qubits.**
- **No OpenQASM import or export.**
- **No GPU acceleration** - execution is single-threaded on the CPU.
- **The TUI has no editor**; it visualises programs, it does not edit them.
- **Classical registers are single bits** - no arithmetic, no bitwise
  combination, no variable-width registers.
- **No interrupts or exceptions** - execution stops only by `HALT`, by running
  off the end of the program (an error), by the fuel budget or by a runtime
  error.

## License check

The dependency licences of QVM-Lite V0.1.0 were audited and are compatible with
this project's MIT licence:

| Dependency | Version (workspace) | Licence |
|---|---|---|
| `clap` | 4.6 | MIT OR Apache-2.0 |
| `ratatui` | 0.29 | MIT |
| `crossterm` | 0.28 | MIT |
| `rand` / `rand_chacha` | 0.9 | MIT OR Apache-2.0 |
| `thiserror` | 2 | MIT OR Apache-2.0 |

All of these are permissively licensed; distributing QVM-Lite under MIT is
therefore compatible with every direct dependency.

For the detailed, generated audit over the full transitive dependency tree, see
[`docs/VALIDATION.md`](docs/VALIDATION.md). That document is maintained
separately from this README.

## License

QVM-Lite is distributed under the terms of the MIT License. See
[`LICENSE`](LICENSE). Copyright  2026 QVM-Lite Contributors.
