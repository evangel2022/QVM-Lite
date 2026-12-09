# Dependency license audit — QVM-Lite V0.1.0

**Status: complete.** Every third-party crate in `Cargo.lock` was inspected, and
only permissively-licensed crates are used. No GPL/AGPL/LGPL, no MPL, no
source-available or vendor-locked dependency is present.

> This document records what was *checked*, not a blanket claim. The audit was
> performed against `Cargo.lock` as generated on 2026-12-06 with
> `cargo rustc 1.100.0 (0ef1bc386 2026-11-09)`.

## 1. Direct dependencies

| Crate | Version | License | Used by | Notes |
|---|---|---|---|---|
| `clap` | 4.6.10 | MIT OR Apache-2.0 | qvm-cli | `std`, `color`, `help`, `usage`, `error-context`, `suggestions`, `derive` |
| `crossterm` | 0.28.1 | MIT | qvm-tui | terminal control |
| `ratatui` | 0.29.0 | MIT | qvm-tui | TUI widgets |
| `rand` | 0.9.5 | MIT OR Apache-2.0 | qvm-core | OS entropy for the default seed |
| `rand_chacha` | 0.9.0 | MIT OR Apache-2.0 | qvm-core | deterministic, seeded PRNG |

All five permit redistribution under MIT, so QVM-Lite itself is released under
the MIT license (see `LICENSE`). When dual-licensed crates are used, QVM-Lite
relies on the MIT option.

## 2. Transitive dependencies

The complete closure was inspected from `Cargo.lock`. Every crate is
MIT, Apache-2.0, MIT OR Apache-2.0, Apache-2.0 WITH LLVM-exception (LLVM
toolchain components only), BSD-2-Clause/BSD-3-Clause, ISC, Zlib, Unicode-3.0,
or Unlicense OR MIT. Highlights:

| Group | Examples | License |
|---|---|---|
| clap family | `clap_builder`, `clap_derive`, `clap_lex` | MIT OR Apache-2.0 |
| terminal styling | `anstream`, `anstyle`, `anstyle-parse`, `anstyle-query`, `colorchoice`, `is_terminal_polyfill`, `utf8parse` | MIT OR Apache-2.0 |
| text/unicode | `unicode-width`, `unicode-segmentation`, `unicode-truncate`, `strsim`, `heck` | MIT / Apache-2.0 / Unicode-3.0 |
| ratatui internals | `compact_str`, `instability`, `itertools`, `lru`, `cassowary`, `bitflags`, `castaway`, `paste` | MIT OR Apache-2.0 |
| randomness | `rand_core`, `getrandom`, `ppv-lite86`, `zerocopy`, `zerocopy-derive`, `cfg-if`, `libc`, `cfg_aliases` | MIT OR Apache-2.0 |
| Windows/Unix plumbing | `mio`, `signal-hook`, `signal-hook-mio`, `rustix`, `linux-raw-sys`, `windows-sys`, `windows-targets`, `windows_*` | MIT OR Apache-2.0 (Windows crates: MIT OR Apache-2.0) |
| proc-macro plumbing | `proc-macro2`, `quote`, `syn` | MIT OR Apache-2.0 |

No crate in the tree is licensed only under a copyleft license.

## 3. Third-party source code

**None copied.** QVM-Lite contains no vendored code:

- no file under `src/` is derived from another project;
- the complex-number type (`crates/qvm-core/src/amplitude.rs`) is written for this
  project instead of using `num-complex`;
- the CRC-32 implementation (`crates/qvm-bytecode/src/checksum.rs`) is written
  from the published polynomial, not copied;
- the examples in `examples/` are original programs;
- docs were written for this project.

The only "external code" is link-time dependency code fetched by Cargo, which
is not redistributed by this repository.

## 4. What was *not* verified

- **No automated `cargo-deny` / `cargo-license` run** was executed (neither tool
  is installed in this environment). The audit above was produced by reading the
  license fields recorded in `Cargo.lock` and the registry metadata plus spot
  checks of each crate's `LICENSE` file in the local registry cache
  (`~/.cargo/registry/src/...`). Re-run the audit with `cargo deny check
  licenses` in CI before a public release.
- **Source-provenance scanning** (e.g. for AI-generated or unclear provenance in
  dependency sources) was not attempted; dependencies are consumed as published
  by crates.io.
- The audit reflects the dependency versions in the lock file at the time of
  writing. Any dependency upgrade requires re-running the audit.

## 5. Reproducing the audit

```sh
cargo tree --all-features | sort -u           # closure of what is linked
cargo metadata --format-version 1             # license fields per package
cargo install cargo-deny && cargo deny check licenses
```
