# Contributing to QVM-Lite

Thank you for considering a contribution. QVM-Lite is a small, self-contained
Rust workspace, and this guide explains how to build it, how it is tested, and
what a change is expected to include.

## Table of contents

- [Code of conduct](#code-of-conduct)
- [Getting started](#getting-started)
- [Project layout](#project-layout)
- [Build, test and lint](#build-test-and-lint)
- [Known failing test](#known-failing-test)
- [Toolchain and dependency policy](#toolchain-and-dependency-policy)
- [Code style](#code-style)
- [Where to make a change](#where-to-make-a-change)
- [Specifications are normative](#specifications-are-normative)
- [Changing the ISA or the bytecode format](#changing-the-isa-or-the-bytecode-format)
- [Diagnostics](#diagnostics)
- [Tests](#tests)
- [Documentation](#documentation)
- [Commit messages](#commit-messages)
- [Pull request checklist](#pull-request-checklist)
- [Reporting bugs](#reporting-bugs)
- [License of contributions](#license-of-contributions)

## Code of conduct

Be respectful and technical. Critique code and ideas, not people. Assume good
faith; if a review comment is unclear, ask for clarification rather than
guessing at intent. Harassment of any kind is not acceptable and will lead to
exclusion from the project.

## Getting started

Requirements:

- Rust **1.86** or newer (the workspace sets `rust-version = "1.86"` and
  `edition = "2021"`).
- Git.
- A terminal. The interactive UI additionally needs a terminal that supports
  ANSI escape sequences; on Windows, Windows Terminal or any modern console
  works, but the TUI is not tested on `conhost` in this environment.

```console
$ git clone https://github.com/qvm-lite/qvm-lite
$ cd qvm-lite
$ cargo build -p qvm-cli
$ cargo run -p qvm-cli -- run examples/bell.qvma --shots 1000 --seed 42
```

On Windows use `cargo run -p qvm-cli -- ...` or invoke
`.\target\debug\qvm.exe` directly.

## Project layout

```
crates/
  qvm-isa/        opcode table, operand layouts, limits, instruction encode/decode
  qvm-bytecode/   the QVMB container: header, sections, checksums, verification
  qvm-assembler/  lexer, parser, symbols, semantic checks, diagnostics
  qvm-core/       state vector, gates, machine, RNG, VM, trace, run config
  qvm-cli/        the `qvm` binary and output formatting
  qvm-tui/        Ratatui/Crossterm interface: app, layout, ui, terminal
docs/             normative specifications
examples/         the four example programs (.qvma)
```

Dependencies point in one direction only:

```
qvm-isa ──▶ qvm-bytecode ──▶ qvm-assembler ──▶ qvm-core ──▶ qvm-cli
                                    │              │           │
                                    └──────────────┴─────▶ qvm-tui
```

Do not introduce a dependency in the reverse direction. In particular,
`qvm-isa` must stay dependency-free, and neither `qvm-core` nor any lower crate
may depend on `qvm-cli` or `qvm-tui`.

## Build, test and lint

```console
$ cargo build --all-targets
$ cargo test
$ cargo clippy --all-targets
$ cargo fmt --check
$ cargo doc --no-deps --document-private-items
```

Every crate carries `#![forbid(unsafe_code)]`, `#![deny(missing_docs)]` and
`#![warn(clippy::pedantic)]`. `unsafe` code will not be accepted. Clippy
pedantic warnings are expected to be resolved or explicitly `allow`ed with a
justification in the crate's lint block.

Release builds:

```console
$ cargo build --release -p qvm-cli
```

## Known failing test

At the time of writing, `cargo test -p qvm-assembler` reports one failure:

```
assembler::tests::aliases_and_constants_work
```

The fixture never measures into `r0` before `JMP_IF RES, end` reads it, and the
linker now reports that as `E0404` ("`r0` is tested but never written by a
MEASURE"). Fixing it means either writing `r0` in the fixture or expecting the
diagnostic; it is not a change to the assembler itself. Do **not** silence it
by weakening the `E0404` check. If your pull request fixes it, mention it
explicitly.

## Toolchain and dependency policy

- New external dependencies must be justified, small, and licensed under MIT or
  Apache-2.0 (or both). QVM-Lite is distributed under MIT, so a copyleft
  dependency is a breaking change to the licence situation and will not be
  accepted.
- Add a dependency to `[workspace.dependencies]` in the root `Cargo.toml` and
  reference it with `workspace = true` from the crate that needs it.
- `Cargo.lock` is committed and must be updated together with any dependency
  change.
- The `qvm-isa` crate is deliberately dependency-free. `qvm-assembler` and
  `qvm-bytecode` should not pull in `rand`/`serde`; the format and the language
  are described by hand-written codecs.

## Code style

- `cargo fmt` is the formatting authority; do not hand-format around it.
- Public items need documentation comments (enforced by `deny(missing_docs)`).
- Errors are typed enums (`BytecodeError`, `VmError`, `StateError`,
  `MachineError`, `DecodeError`, …); library code does not panic on invalid
  input and does not abort the process.
- Keep simulation logic in `qvm-core`. The CLI and the TUI are presentation
  layers and must not re-implement gates, measurement or the shot loop.
- Prefer explicit constants from `qvm_isa::limits` and `qvm_core::config` over
  magic numbers; a new limit belongs in one of those modules.
- Tests are inline `#[cfg(test)] mod tests` modules next to the code they test.

## Where to make a change

| Change | Crate / file |
|---|---|
| New opcode, operand layout, limit | `crates/qvm-isa/src/opcode.rs`, `limits.rs` |
| Gate matrix / kernel | `crates/qvm-core/src/state.rs` (kernel), `gates.rs` (register dispatch) |
| Measurement, qubit pool, register binding | `crates/qvm-core/src/machine.rs` |
| Instruction loop, PC, shots, fuel | `crates/qvm-core/src/vm.rs` |
| Run limits and defaults | `crates/qvm-core/src/config.rs` |
| Container layout, verification order | `crates/qvm-bytecode/src/file.rs` |
| Lexing / grammar syntax | `crates/qvm-assembler/src/lexer.rs`, `parser.rs` |
| Semantic checks, linking | `crates/qvm-assembler/src/assembler.rs` |
| Diagnostic codes and messages | `crates/qvm-assembler/src/diagnostic.rs` |
| CLI flags | `crates/qvm-cli/src/cli.rs` |
| CLI behaviour and output | `crates/qvm-cli/src/commands.rs`, `output.rs` |
| Key handling and simulation driving | `crates/qvm-tui/src/app.rs` |
| Panel layout tiers | `crates/qvm-tui/src/layout.rs` |
| Widgets and palette | `crates/qvm-tui/src/ui.rs` |
| Terminal lifecycle | `crates/qvm-tui/src/terminal.rs` |

## Specifications are normative

`docs/ISA-SPEC.md`, `docs/BYTECODE-SPEC.md`, `docs/ASSEMBLY-SPEC.md` and
`docs/ARCHITECTURE.md` use **MUST / SHOULD / MAY** in the RFC 2119 sense. If
code and specification disagree, the specification is the intent and one of the
two is a bug — please report the discrepancy instead of quietly changing only
one side.

A change to observable behaviour must update the affected specification in the
same pull request.

## Changing the ISA or the bytecode format

The ISA version (`qvm-isa/1.0`) and the container format version (`QVMB/1.0`)
are part of the public interface.

- **Adding an opcode** is an *additive* change: bump `ISA_MINOR`, keep
  `ISA_MAJOR`, add the opcode to `OpCode::ALL`, give it a `class()`,
  `mnemonic()`, `operand_layout()`, execution semantics in
  `qvm_core::vm::Vm::execute`, a gate kernel if it is a gate, and tests for the
  encoder, decoder, verifier and VM.
- **Changing operand layouts, renumbering opcodes, or changing the meaning of an
  existing opcode** bumps `ISA_MAJOR`. Old bytecode must then be rejected by
  the loader rather than misinterpreted.
- **Section layout changes** bump `FORMAT_MAJOR`/`FORMAT_MINOR` in
  `qvm-bytecode/src/lib.rs` in the same way.
- Never reuse a removed opcode byte for a different meaning within
  `ISA_MAJOR = 1`.

## Diagnostics

- Every new diagnostic gets a new `DiagnosticCode` variant, a stable string
  (`E04xx`, `W11xx`, …), an `explanation()`, and an entry in the table in
  `docs/ASSEMBLY-SPEC.md`.
- Existing codes must not be renumbered or repurposed; users grep for them and
  tests assert on them.
- Attach a source span and, where possible, a fix-it hint. A diagnostic without
  a span is only acceptable for whole-file conditions (for example a missing
  `HALT`).

## Tests

- Add a unit test next to the code for every behavioural change.
- Quantum semantics should be tested against known states (Bell, GHZ, `SX² = X`,
  `SWAP`, Toffoli) rather than by comparing to hand-computed floating-point
  literals with brittle tolerances.
- Anything numerical should be reproducible: pass an explicit seed rather than
  relying on entropy.
- The TUI is tested headlessly with `ratatui::backend::TestBackend`; do not add
  tests that require an interactive terminal.
- Bytecode tests should cover both acceptance and rejection, including
  truncation and single-bit flips.

## Documentation

- User-facing changes go into [`CHANGELOG.md`](CHANGELOG.md) under
  `## [Unreleased]` using the Keep a Changelog headings (`Added`, `Changed`,
  `Deprecated`, `Removed`, `Fixed`, `Security`).
- The English [`README.md`](README.md) is the primary README; keep
  [`README.zh-CN.md`](README.zh-CN.md) in sync with the same section structure.
  Code blocks and command output are identical in both files.
- Do not claim behaviour that is not implemented. If something was not verified
  in your environment, say so.

## Commit messages

Use a short imperative subject line, optionally with a scope:

```
assembler: reject re-assignment of .equ constants (E0306)
core: fix little-endian ordering in CSWAP kernel
docs: document the Compact layout tier
bytecode: verify metadata keys before sorting
```

Keep the subject under 72 characters. Explain *why* in the body when the change
is not obvious, and reference the diagnostic code, opcode or specification
section involved.

## Pull request checklist

- [ ] `cargo build --all-targets` succeeds.
- [ ] `cargo test` passes (or the only failure is the known `qvm-assembler`
      fixture described above, and your change does not touch it).
- [ ] `cargo clippy --all-targets` is clean.
- [ ] `cargo fmt --check` is clean.
- [ ] New public items are documented.
- [ ] Behaviour changes are reflected in the affected `docs/*.md` specification.
- [ ] `CHANGELOG.md` has an entry under `[Unreleased]`.
- [ ] `README.md` and `README.zh-CN.md` still describe the same behaviour.
- [ ] No `unsafe` code, no new mandatory runtime dependency without discussion.

## Reporting bugs

Please include:

1. The `qvm --version` output.
2. The exact command line, and the program that triggered the problem (or a
   minimal version of it).
3. The seed, if the problem involves measurement results (`--seed`), plus your
   platform and Rust version.
4. The diagnostic code (for example `E0400`) if the assembler reported one.
5. Expected versus actual behaviour.

For bytecode problems, `qvm inspect <file> --json` output is very helpful.

## License of contributions

By submitting a contribution you agree that it is licensed under the MIT
License, the same terms as the project (see [`LICENSE`](LICENSE)), and that you
have the right to license it that way.
