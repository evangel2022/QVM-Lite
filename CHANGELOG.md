# Changelog

All notable changes to QVM-Lite are documented in this file.

The format is based on [Keep a Changelog](https://keepachangelog.com/en/1.1.0/),
and this project adheres to [Semantic Versioning](https://semver.org/spec/v2.0.0.html).
The ISA major version (`qvm-isa/1`) and the bytecode format major version
(`QVMB/1`) are versioned separately from the crate version; see
[`docs/ISA-SPEC.md`](docs/ISA-SPEC.md) and
[`docs/BYTECODE-SPEC.md`](docs/BYTECODE-SPEC.md).

## [Unreleased]

_Nothing yet._

## [0.1.0] - 2026-12-06

First public release. QVM-Lite is a **classical state-vector simulator** of
quantum programs: it assembles QVM assembly (`.qvma`), stores verified programs
as QVM bytecode (`.qbc`), and executes them with a seeded RNG. It does not run
on physical quantum hardware and makes no claim of QPU execution.

### Added

- **`qvm-isa`** - the instruction set architecture: 32 opcodes across seven
  instruction classes, operand layouts, architectural limits (16 qubits, 32
  quantum registers, 64 classical registers, `u16` jump addresses) and
  instruction encoding/decoding with lossless round-tripping.
- **`qvm-bytecode`** - the `QVMB` container: a 36-byte header (32 header bytes
  plus a CRC-32), a 12-byte-per-entry section table, and the `Code`,
  `SourceMap`, `Constants` and `Metadata` sections. `Program::from_bytes`
  parses *and* fully verifies a file before returning it.
- **`qvm-assembler`** - a line-oriented assembler for `.qvma` with `#`, `//`,
  `;` and `/* ... */` comments, labels, `+N`/`-N` relative jump targets,
  `.source`, `.equ`, `.alias`, `.def`, `.qubits`, `.cregs`, `.name` and `.desc`
  directives, and a stable diagnostic vocabulary (`E01xx`-`E05xx`, `W11xx`)
  with caret snippets and fix-it hints.
- **`qvm-core`** - the execution core: little-endian state vector (`q0` is the
  least significant bit of the basis-state index), exact gate kernels for the
  1-, 2- and 3-qubit gates, Born-rule measurement with a seeded ChaCha20 PRNG,
  `RESET`/`QRESET` semantics, the `Ready`/`Halted`/`Failed` VM state machine,
  per-shot fuel and a state-vector memory budget, and a bounded trace ring
  buffer.
- **`qvm-cli`** - the `qvm` binary with the `assemble`, `run`, `exec`,
  `inspect`, `tui` and `examples` subcommands; text histograms, execution
  summaries, optional execution traces, final-state dumps and `--json` output;
  exit codes `0` (success), `1` (failure) and `2` (usage error).
- **`qvm-tui`** - an interactive terminal interface built on Ratatui 0.29 and
  Crossterm 0.28: header, assembly, quantum-state, measurement, execution-trace
  and footer panels with four layout tiers (Full >= 100x30, Compact >= 70x20,
  Minimal >= 40x12, Tiny) and guaranteed terminal restoration on exit, error
  and panic.
- **Examples** - `superposition.qvma`, `bell.qvma`, `ghz.qvma` and
  `teleportation.qvma`, all also embedded in the TUI.
- **Documentation** - this changelog, [`README.md`](README.md) and
  [`README.zh-CN.md`](README.zh-CN.md), plus the specifications
  [`docs/ARCHITECTURE.md`](docs/ARCHITECTURE.md),
  [`docs/ISA-SPEC.md`](docs/ISA-SPEC.md),
  [`docs/BYTECODE-SPEC.md`](docs/BYTECODE-SPEC.md),
  [`docs/ASSEMBLY-SPEC.md`](docs/ASSEMBLY-SPEC.md) and
  [`docs/TUI-DESIGN.md`](docs/TUI-DESIGN.md).

### Fixed (found during validation)

- **Minimal layout tier rendered an empty header box.** At 50x15 (and at the
  40x12 minimum) the tier split the area with percentages, giving the header
  only 1-2 rows; `draw_header` needs 4, so nothing legible was drawn and a stray
  empty frame appeared above the content panel. The tier now reserves a fixed
  3 rows for a dedicated one-line header (`ui::draw_header_compact`). Found by
  the real-terminal window-resize acceptance run and covered by
  `crates/qvm-tui/tests/minimal_layout_acceptance.rs`.
- **TUI cursor marker was a wide glyph.** `▶` occupies two terminal cells
  while Ratatui laid it out as one, so every instruction row shifted by one
  column whenever the cursor moved. Replaced with the ASCII `>` marker.
- **Ambiguous-width glyphs left residue on screen.** `—` and `→` are
  measured as one cell by Ratatui but advanced as two by Windows conhost and
  Windows Terminal. Replacing `no measurements yet — press R to run` with the
  shorter `  1 shots   1 outcome(s)` left a stray character behind. Panel
  strings and trace markers are now ASCII (`. > M # ! ->`); box drawing, the
  `█` histogram bar, `|a|^2` and `⟩` are kept as they are single-width.
  Covered by `crates/qvm-tui/tests/rendering_acceptance.rs`.

- The controlled-Hadamard kernel discarded the imaginary part of its
  inputs and was therefore not unitary; it now mixes full complex
  amplitudes (`tests/quantum/unitarity.rs`).
- The teleportation example applied the correction for the wrong
  Bell-basis outcome; it now selects the correction from the measured
  bit that determines it, and the verification measurement reads 1 in
  every shot.
- Outcome bit strings are documented and tested as "highest classical
  register first" (r0 is the rightmost character).
- `Amplitude` multiplication uses explicit complex products instead of
  `mul_add`, whose rounding for exactly-cancelling products was hard to
  reason about.

### Known limitations

- No dynamic reuse of freed qubits within a shot: `QFREE` releases only the
  register *name*; the physical qubit is appended and never reclaimed until the
  shot ends. A program that allocates more than 16 times in one shot therefore
  exhausts the qubit pool even if registers are freed.
- At most 16 qubits (65 536 amplitudes). 32 quantum register slots exist, but
  only 16 can be live at once.
- No OpenQASM import/export.
- No GPU acceleration; execution is single-threaded CPU.
- The TUI has no editor - it visualises programs, it does not edit them.
- Classical registers are single bits: there is no arithmetic, no bitwise
  combination and no variable-width classical register file.
- No interrupts and no exception handling.

[Unreleased]: https://github.com/qvm-lite/qvm-lite/compare/v0.1.0...HEAD
[0.1.0]: https://github.com/qvm-lite/qvm-lite/releases/tag/v0.1.0
