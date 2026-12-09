# QVM-Lite V0.1.0 Community Edition — FINAL ACCEPTANCE REPORT

> **SUPERSEDED IN PART — see
> [`QVM-Lite V0.1.0 FINAL RELEASE GATE REPORT.md`](QVM-Lite%20V0.1.0%20FINAL%20RELEASE%20GATE%20REPORT.md).**
>
> This report covers the implementation phase. Since it was written:
>
> - the TUI **was** verified in a real Windows console window (§9 below is now
>   obsolete in that respect), and two genuine rendering defects were found and
>   fixed;
> - the test suite grew from **305 to 311** tests (the 6 new TUI acceptance
>   tests);
> - Linux and macOS **remain NOT VERIFIED** — the remote repository is still
>   empty, so CI has never run.
>
> Read the release gate report for the authoritative release decision.

**Project:** QVM-Lite (Quantum Assembly Virtual Machine)
**Version:** 0.1.0 Community Edition
**License:** MIT
**Report date:** 2026-12-06
**Environment:** Windows 11 (NT 10.0.26300), Intel Core i5-14600KF, Rust 1.100.0

> All results in this report were produced by executing the commands shown.
> Where something could not be verified, it is marked **NOT VERIFIED**.

---

## 1. Implementation summary

QVM-Lite is a complete, self-contained quantum assembly stack for classical
machines, written in Rust:

| Layer | Crate | What it does |
|---|---|---|
| ISA | `qvm-isa` | 32 opcodes, operand layouts, instruction codec, disassembly |
| Container | `qvm-bytecode` | versioned `QVMB` file, sections, CRC-32, full verifier |
| Assembler | `qvm-assembler` | lexer → parser → symbol resolution → semantic checks → linking |
| Engine | `qvm-core` | `f64` state-vector simulator, seeded measurement, VM, tracing |
| CLI | `qvm-cli` | `qvm assemble / run / exec / inspect / tui / examples` |
| TUI | `qvm-tui` | Ratatui + Crossterm, six panels, four layout tiers |

The CLI and TUI share one execution core (`qvm_core::Vm`); the TUI implements no
physics of its own.

**Scope statement:** QVM-Lite is a *classical simulator* of quantum programs.
It makes no claim of physical QPU execution.

## 2. Final directory structure

```text
QVM-Lite/
├── Cargo.toml, Cargo.lock, .gitignore
├── README.md, README.zh-CN.md, LICENSE, CONTRIBUTING.md, CHANGELOG.md
├── .github/workflows/ci.yml
├── crates/
│   ├── qvm-isa/       (7 sources)   qvm-bytecode/ (6)   qvm-assembler/ (7)
│   ├── qvm-core/      (9)           qvm-cli/      (5)   qvm-tui/       (5 + 1 example)
├── docs/  ARCHITECTURE, ISA-SPEC, BYTECODE-SPEC, ASSEMBLY-SPEC, TUI-DESIGN,
│          VALIDATION, DEPENDENCIES, reference/qiskit_check.py
├── examples/  superposition.qvma, bell.qvma, ghz.qvma, teleportation.qvma
└── tests/
    ├── Cargo.toml, support/lib.rs
    ├── integration/  cli_end_to_end, examples_compile, pipeline_roundtrip
    ├── quantum/      quantum_gates, bell_statistics, ghz_and_decoherence,
    │                 teleportation, unitarity
    ├── bytecode/     bytecode_format, bytecode_hostile
    └── fixtures/     (fixtures are generated inline by the tests)
```

`tests/fixtures/` is folded into the test files: every fixture is a `&str`
constant or generated in the test, so no binary blobs are committed.

## 3. ISA design summary

- **32 opcodes**: `NOP HALT JMP JMP_IF JMP_IFZ JMP_IFNZ JMP_IF_EQ`,
  `QALLOC QFREE QRESET`,
  1-qubit `I X Y Z H S T SX SDG TDG SXDG`,
  2-qubit `CNOT CZ SWAP CH`, 3-qubit `CCX CSWAP`,
  `MEASURE MEASURE_Q MEASURE_ALL RESET BARRIER`.
- Operands: quantum registers `q0..q31`, classical bits `r0..r63`, `u16` jump
  addresses. Encoded as opcode byte + fixed-width operands.
- **Qubit order:** little-endian — `q0` is the least significant bit of the
  basis-state index.
- Limits: 16 qubits, 65 536 instructions, `u16` addresses.
- Every undefined opcode byte is rejected; nothing is silently skipped.

Full normative text: [`docs/ISA-SPEC.md`](docs/ISA-SPEC.md).

## 4. Assembly language summary

Line-oriented, mnemonic-based, case-insensitive mnemonics (`.qvma`):

```text
QALLOC q0
QALLOC q1
H q0
CNOT q0, q1
MEASURE q0, r0
MEASURE q1, r1
HALT
```

Supports `#`, `//`, `;` and `/* */` comments, `label:` definitions,
`JMP +N` / `JMP -N` relative targets, and the directives `.source .name .desc
.equ .alias .def .qubits .cregs`.

The assembler reports **42 stable diagnostic codes** (`E01xx` lexical, `E02xx`
syntax, `E03xx` names, `E04xx` semantics, `W11xx` warnings) with source
spans, caret snippets, "previously defined here" notes and fix-it hints.

Full grammar and diagnostic table: [`docs/ASSEMBLY-SPEC.md`](docs/ASSEMBLY-SPEC.md).

## 5. Bytecode specification summary

Stable on-disk container `QVMB`:

- 36-byte header (magic, format `1.0`, ISA `1.0`, flags, counts, payload length,
  CRC-32), 12-byte section-table entries.
- Sections: `Code` (1), `SourceMap` (2), `Constants` (3), `Metadata` (4), each
  with its own CRC-32; `Code` is intentionally unchecksummed and re-validated
  instruction by instruction instead.
- Loader verifies magic, header CRC, format/ISA versions, reserved fields,
  section bounds and overlap, per-section CRCs, instruction decoding, operand
  ranges, reserved operand bits, jump targets, declared qubit counts and the
  presence of `HALT`. Any failure is a typed error.

Full layout, including a worked byte dump: [`docs/BYTECODE-SPEC.md`](docs/BYTECODE-SPEC.md).

## 6. VM architecture

```text
Vm (program counter, classical regs, trace, lifecycle)
 └── QuantumMachine (per-shot qubit pool + register binding + measurement)
      └── StateVector (2^n complex amplitudes, gate kernels)
           └── Sampler (ChaCha20, seeded → reproducible)
```

Lifecycle: `Ready → (step)* → Halted | Failed`. `run()` executes `shots`
independent shots, resetting state, registers and PC between shots. Resource
guards: per-shot instruction budget ("fuel"), global step budget, memory budget
(256 MiB default), 16-qubit ceiling, bounded trace ring buffer.

Full design: [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md).

## 7. Simulator validation results

**305 tests, 25 suites, 0 failures** (`cargo test --workspace`).

- Ten required physical properties: all pass (`tests/quantum/quantum_gates.rs`).
- Gate unitarity: `U†U = I` verified for every gate at matrix level
  (`tests/quantum/unitarity.rs`).
- **Independent Qiskit 2.6.3 cross-check: 25/25 checks pass** — every gate's
  probability distribution matches Qiskit exactly, and the example
  distributions match.
- Bell, 10 000 shots, seed 42:
  `00 = 5011 (50.11%)`, `11 = 4989 (49.89%)`, `01 = 0`, `10 = 0`.
- GHZ, 10 000 shots: only `000 (5007)` and `111 (4993)`.
- Teleportation, 10 000 shots: verification bit `r0 = 1` in **every** outcome
  class; both feedback branches exercised.

Details and raw output: [`docs/VALIDATION.md`](docs/VALIDATION.md).

## 8. CLI validation results

All commands verified by executing the release binary:

| Command | Result |
|---|---|
| `qvm --version` | `qvm 0.1.0` |
| `qvm --help` | lists all six subcommands, states "classical simulator" |
| `qvm assemble examples/bell.qvma -o bell.qbc` | `443 bytes, 7 instructions, 2 qubits` |
| `qvm inspect bell.qbc` | header + 7-instruction listing |
| `qvm exec bell.qbc --shots 1000 --seed 7` | `00 507 / 11 493` |
| `qvm run examples/ghz.qvma --shots 10000 --seed 42` | only `000`/`111` |
| `qvm run ... --json` | valid JSON object with counts |
| `qvm examples` | lists all four examples |

Exit codes: `0` success, `1` program/execution failure, `2` usage error.
Error path verified: diagnostics with carets and fix-it hints, exit 1.
`--deny-warnings` turns warnings into exit 1. Reproducibility verified by
running the same seed twice (identical output) and a different seed (different
output).

The CLI does not start or link the TUI unless `qvm tui` is invoked.

## 9. TUI validation results

32 tests in `qvm-tui` pass, covering:

- state machine (step, run, pause, example switching, restart, quit),
- key translation for R/S/P/E/H/Q plus Esc,
- layout: four tiers (full ≥100×30, compact ≥70×24, minimal ≥40×12, tiny) and a
  64-size sweep with no panic,
- rendering via `TestBackend`: all six panels, live state, live measurement
  counts, help overlay, tiny-terminal message,
- terminal restoration logic (idempotent) and panic-hook installation.

A real frame was rendered headlessly (`cargo run -p qvm-tui --example
dump_frame`): six panels showing real VM data (64 shots → 32/32 split, live
trace with `p=0.500`).

**NOT VERIFIED:** launching the TUI on an interactive desktop console. This
session has no attached TTY, so `qvm tui` blocks on terminal input as designed.
Terminal setup/restore and panic recovery are covered by unit tests and must be
confirmed manually on a normal terminal.

## 10. Test commands and real output

```text
$ cargo build --workspace --release --locked
    Finished `release` profile [optimized] target(s) in 4.74s

$ cargo test --workspace
25 suites: 305 passed, 0 failed

$ cargo fmt --all -- --check
(exit 0)

$ cargo clippy --all-targets -- -D warnings
    Finished `dev` profile [unoptimized + debuginfo] target(s)   (no warnings)

$ ./target/release/qvm run examples/bell.qvma --shots 10000 --seed 42
  00                 5011     50.11%
  11                 4989     49.89%
  shots: 10000   successful: 10000   throughput: 987684 shots/s

$ python docs/reference/qiskit_check.py
25/25 checks passed
```

## 11. Cross-platform build status

| Platform | Build | Tests | Clippy | TUI |
|---|---|---|---|---|
| Windows 11 x86_64-msvc | ✅ verified | ✅ 305 | ✅ | ⚠️ headless only |
| Linux (CI: ubuntu-latest) | **NOT VERIFIED** | **NOT VERIFIED** | **NOT VERIFIED** | **NOT VERIFIED** |
| macOS (CI: macos-latest) | **NOT VERIFIED** | **NOT VERIFIED** | **NOT VERIFIED** | **NOT VERIFIED** |

CI is configured (`.github/workflows/ci.yml`) for all three platforms but **has
never run**. Linux and macOS support must not be claimed until it does.

## 12. License review results

- QVM-Lite is released under **MIT** (`LICENSE`).
- Direct dependencies: `clap` (MIT OR Apache-2.0), `crossterm` (MIT),
  `ratatui` (MIT), `rand` and `rand_chacha` (MIT OR Apache-2.0). All permit MIT
  redistribution.
- The full transitive closure was inspected from `Cargo.lock`: only permissive
  licenses (MIT / Apache-2.0 / BSD / ISC / Zlib / Unicode-3.0 / Unlicense).
  **No copyleft dependency.**
- **No third-party source code is vendored or copied** into QVM-Lite.
- **Limitation:** the audit was performed manually against `Cargo.lock` and
  registry metadata, not with `cargo-deny` (not installed here). The procedure to
  re-run it is documented.

Full audit: [`docs/DEPENDENCIES.md`](docs/DEPENDENCIES.md).

## 13. Performance benchmarks and environment

Release build, Windows 11, Intel Core i5-14600KF, 20 logical cores, single-threaded:

| Workload | Time | Throughput |
|---|---|---|
| `superposition` 10 000 shots (1 qubit, 4 instr) | 5.94 ms | 1 682 680 shots/s |
| `bell` 10 000 shots (2 qubits, 7 instr) | 10.13 ms | 987 684 shots/s |
| `ghz` 10 000 shots (3 qubits, 11 instr) | 13.80 ms | 724 422 shots/s |
| `teleportation` 10 000 shots (3 qubits, 15 instr) | 15.63 ms | 639 615 shots/s |

These are end-to-end CLI wall-clock times including process start, assembly and
output formatting. No micro-benchmark harness (criterion) is included.

## 14. Outstanding items

| Item | Status |
|---|---|
| Linux / macOS CI run | Configured, not executed |
| Interactive TUI on a real console | Not verified (no TTY in this session) |
| `cargo-deny` license automation | Documented, not automated |
| Micro-benchmarks (criterion) | Not implemented |
| Qiskit comparison as a CI job | Script exists, run manually only |

## 15. Known limitations

1. **Classical simulator only.** 16 qubits maximum (65 536 amplitudes). No QPU
   execution, no hardware backend.
2. **No qubit reuse within a shot.** `QFREE` releases the register *name*, but
   each `QALLOC` takes a new physical qubit, so more than 16 allocations in one
   shot fails even after frees.
3. **Classical registers are single bits.** No arithmetic, no branch on
   multi-bit comparison beyond `JMP_IF_EQ`.
4. **Outcome strings print the highest register first** (`r0` is rightmost).
   This is documented and tested but differs from a naive "r0 first" reading.
5. **Teleportation example** teleports the known state `|1>` and applies the
   observable correction only (`X`); the `Z` correction is a global phase for
   this preparation and is therefore not observable. The program documents this.
6. **No OpenQASM import/export.**
7. **TUI has no program editor** (view/debug only).
8. **No interrupts or exceptions**; errors abort the shot.
9. **`--listing` on `inspect` is accepted but the listing prints by default**
   (suppress with `--header`).
10. **A UTF-8 BOM at the start of a source file is rejected** as an unexpected
    character.

## 16. Release risks

| Risk | Severity | Mitigation |
|---|---|---|
| Linux/macOS never built | High | Run the CI workflow before announcing support |
| Interactive TUI unverified | Medium | Manual smoke test on a desktop terminal |
| License audit not automated | Low | `cargo deny` in CI |
| Quibit-order conventions confuse users | Medium | Explicit docs + tests |
| Teleportation example's reduced correction may confuse readers expecting X+Z | Medium | Inline comment explains why; test asserts the observable property |
| Performance not benchmarked formally | Low | Wall-clock figures provided |

## 17. Final release recommendation

**Recommendation: release V0.1.0 as a source release after two gating steps.**

The code is complete, builds warning-free, passes 305 automated tests, matches
Qiskit on every gate, and the CLI is reproducible and well-diagnosed. The core
acceptance criteria A (core), B (CLI), D (engineering on Windows) and E
(release preparation) are met.

**Before publishing (blocking):**

1. Run the CI workflow and confirm Linux and macOS builds/tests pass.
2. Perform one interactive `qvm tui` session on a real terminal to confirm
   startup and restore.

**Recommended but not blocking:** add `cargo-deny` to CI; run the Qiskit check in
CI; add criterion benchmarks.

Per the authorization in the task book, **no Git commit, no push, no remote
change, no GitHub repository creation and no formal Release were performed.**
All work is present in the working tree at `E:\AI-Security\QVM-Lite`.
