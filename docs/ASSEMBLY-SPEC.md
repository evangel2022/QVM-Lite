# QVM-Lite Assembly Specification

**Assembly language for `.qvma` files — normative.**

This document specifies the QVM-Lite assembly language accepted by the assembler
in `qvm-assembler` 0.1.0: the lexical grammar, the line grammar, directives,
labels, operands, jump targets, the semantic checks performed before linking,
and the complete diagnostic-code table.

The key words **MUST**, **MUST NOT**, **REQUIRED**, **SHALL**, **SHOULD**,
**SHOULD NOT**, **RECOMMENDED**, **MAY** and **OPTIONAL** are to be interpreted
as described in [RFC 2119](https://www.rfc-editor.org/rfc/rfc2119).

## Table of contents

- [1. Overview](#1-overview)
- [2. Source text](#2-source-text)
- [3. Lexical grammar](#3-lexical-grammar)
- [4. Line grammar](#4-line-grammar)
- [5. Instructions](#5-instructions)
- [6. Directives](#6-directives)
- [7. Labels, constants and aliases](#7-labels-constants-and-aliases)
- [8. Jump targets](#8-jump-targets)
- [9. Semantic checks](#9-semantic-checks)
- [10. Warnings](#10-warnings)
- [11. Diagnostic codes](#11-diagnostic-codes)
- [12. Diagnostic rendering](#12-diagnostic-rendering)
- [13. Output program](#13-output-program)
- [14. Known gaps in V0.1.0](#14-known-gaps-in-v010)
- [Appendix A: complete example](#appendix-a-complete-example)

---

## 1. Overview

QVM-Lite assembly is a **line-oriented** language. Each line holds at most one
instruction or directive, optionally preceded by any number of `label:`
definitions. There is no expression syntax, no macro system and no include
mechanism in V0.1.0.

The assembler pipeline is:

```text
source ──lex──▶ lines of tokens ──parse──▶ AST ──collect──▶ symbols
         │                       │                     │
         └──────── diagnostics ──┴─────────────────────┘
                               │
                          flow analysis, name resolution, style warnings
                               │
                           link ──▶ Program ──▶ bytecode round trip ──▶ verified Program
```

- Lexing, parsing and analysis **never abort** on the first error. As many
  diagnostics as possible are collected, so one run shows every mistake.
- If any **error**-severity diagnostic exists, no program is produced.
- The assembler **MUST** round-trip its output through the bytecode encoder and
  verifier; a program that fails that round trip is reported as `E0500`.

Tooling: `qvm assemble <file>.qvma [-o out.qbc] [--deny-warnings] [-v]`;
see `README.md` for the CLI reference.

## 2. Source text

- The file MUST be a readable text file. Bytes outside ASCII may appear only in
  comments and string literals.
- Lines are separated by `\n`. A trailing `\r` is stripped, so CRLF files work.
- There is no encoding declaration. A UTF-8 byte-order mark is **not**
  stripped: a BOM at the start of the file is reported as `E0209`
  (`unexpected character`) in this release — verified with a file whose first
  three bytes are `EF BB BF`.
- Line numbers are 1-based; columns are 1-based and counted in Unicode scalar
  values (characters), not bytes.

## 3. Lexical grammar

### 3.1 Whitespace

Spaces, tabs and form feeds separate tokens. Leading whitespace is conventional
for readability but carries no meaning.

### 3.2 Comments

| Form | Extent |
|---|---|
| `#` … | to end of line |
| `//` … | to end of line |
| `;` … | to end of line |
| `/* … */` | may span lines; MUST be closed |

An unterminated `/*` block comment is reported as `E0100` at end of file.

A comment character inside a string literal is **not** a comment.

### 3.3 Tokens

| Token | Syntax | Notes |
|---|---|---|
| Mnemonic | `[A-Za-z_][A-Za-z0-9_.]*`, case-insensitive match against an opcode mnemonic | Stored uppercase |
| Directive | `.` followed by `[A-Za-z0-9_]+` | Stored lowercase without the dot |
| Label definition | identifier immediately followed by `:` | Stored verbatim (case-sensitive) |
| Identifier | `[A-Za-z_][A-Za-z0-9_.]*` that is not a mnemonic or register | Label references and symbol names |
| Quantum register | `q` followed by decimal digits (`q0`, `q12`) | Prefix case-insensitive |
| Classical register | `r` followed by decimal digits (`r0`, `r63`) | Prefix case-insensitive |
| Integer | decimal digits only | Parsed as `u64`; no sign, no hex, no binary, no separators |
| String | `"…"` with escapes `\n`, `\t`, `\\`, `\"` | Other escapes are reported (`E0102`) |
| Punctuation | `,` `:` `=` `+` `-` | |

Notes:

- Identifiers may contain `.`; this makes dotted names such as `main.loop` legal.
- Mnemonics are matched **before** registers, so the single-letter gates `I`,
  `X`, `T`, `S` are never confused with the register prefixes.
- A word that starts with `q`/`r` but is not followed only by digits (`qx`,
  `q1x`) is reported as `E0303`.
- A digit run followed by letters (`12ab`) is reported as an invalid token
  (`E0206`).
- An integer that does not fit in `u64` is kept as a token and reported with
  `E0206` when used.

## 4. Line grammar

```text
line        := label* (instruction | directive)? comment?
label       := IDENT ":"
instruction := MNEMONIC (operand ("," operand)*)?
directive   := "." DIRECTIVE_NAME arguments
```

- A line with only labels and/or a comment is legal.
- Several labels may precede one instruction (`a: b:` …); they all name the
  address of that instruction.
- A label on its own line names the address of the *next* instruction. A label
  placed after the last instruction therefore names `instruction_count`, which is
  not a valid jump target (`E0406` or an equivalent error).
- Operands MUST be separated by `,`. Missing commas are reported (`E0200`) and
  the remainder of the operand list is skipped until the next comma.
- A trailing comma after the last operand is reported (`E0202`).

## 5. Instructions

### 5.1 Mnemonic set

The 32 mnemonics are those of ISA v1, matched case-insensitively:

`NOP`, `HALT`, `JMP`, `JMP_IF`, `JMP_IFZ`, `JMP_IFNZ`, `JMP_IF_EQ`,
`QALLOC`, `QFREE`, `QRESET`, `I`, `X`, `Y`, `Z`, `H`, `S`, `T`, `SX`, `SDG`,
`TDG`, `SXDG`, `CNOT`, `CZ`, `SWAP`, `CH`, `CCX`, `CSWAP`, `MEASURE`,
`MEASURE_Q`, `MEASURE_ALL`, `RESET`, `BARRIER`.

An unknown word in mnemonic position is reported as `E0209`, with a
nearest-match suggestion when the edit distance is ≤ 2 (`CNOTT` →
"did you mean `CNOT`?").

### 5.2 Operand kinds

| Kind | Accepted syntax |
|---|---|
| Quantum register | `qN`, an alias defined with `.alias`/`.def`, or an `.equ` constant `< 32` |
| Classical register | `rN`, an alias defined with `.alias`/`.def`, an `.equ` constant `< 64`, or a bare decimal integer `< 64` |
| Jump target | a label, a bare decimal integer (instruction index), an `.equ` constant, or `+N` / `-N` |

`MEASURE q0, 1` is accepted as a synonym for `MEASURE q0, r1`.

### 5.3 Operand signatures

| Mnemonic | Operands |
|---|---|
| `NOP`, `HALT`, `MEASURE_ALL`, `BARRIER` | none (see below) |
| `JMP` | `<target>` |
| `JMP_IF`, `JMP_IFZ`, `JMP_IFNZ` | `<classical>, <target>` |
| `JMP_IF_EQ` | `<classical>, <classical>, <target>` |
| `QALLOC`, `QFREE`, `QRESET`, `RESET`, `MEASURE_Q` | `<quantum>` |
| `MEASURE` | `<quantum>, <classical>` |
| all 1-qubit gates | `<quantum>` |
| `CNOT`, `CZ`, `SWAP`, `CH` | `<quantum>, <quantum>` |
| `CCX`, `CSWAP` | `<quantum>, <quantum>, <quantum>` |

Wrong operand counts produce `E0202` (too few) or `E0203` (too many); wrong
operand kinds produce `E0204`. The diagnostic includes a usage hint such as
``usage: `CNOT q0, q1` ``.

**`BARRIER` is variadic.** It accepts zero or more quantum registers, which are
documentation only: the encoded instruction has no operands and the executor
ignores them. Every listed register MUST still be allocated and live.

## 6. Directives

Directive names are case-insensitive (stored lowercase).

| Directive | Form | Effect |
|---|---|---|
| `.source` | `.source "name"` | Sets constant-pool entry 0 (the recorded source name) |
| `.equ` | `.equ NAME = <integer>` | Defines an integer constant |
| `.alias` | `.alias NAME = qN` or `.alias NAME = rN` | Defines a register alias |
| `.def` | `.def NAME = qN` or `.def NAME = rN` | Alias for `.alias` |
| `.qubits` | `.qubits <integer>` | Declares the maximum qubit count the program may allocate |
| `.cregs` | `.cregs <integer>` | Declares the number of classical registers |
| `.name` | `.name "text"` | Writes metadata `name=<text>` |
| `.desc` | `.desc "text"` | Writes metadata `description=<text>` |
| `.include` | *(not supported)* | Reports `E0208`: "`.include` is not supported by the QVM-Lite V0.1.0 assembler" |

Semantics in detail:

**`.source "file.qvma"`** — replaces constant-pool entry 0 with the given string.
Without it, entry 0 is the file name passed to the assembler. The argument MAY be
an identifier or integer token but a quoted string is RECOMMENDED.

**`.equ NAME = value`** — `value` MUST be a non-negative decimal integer or the
name of an **earlier** `.equ` constant. A value that is not an integer yields
`E0307`; the symbol is still defined (as `0`) so that later uses do not cascade.
`.equ` is *not* an expression evaluator: `1 + 2` is not supported.

**`.alias NAME = qN | rN`** — binds a name to a register. The alias inherits the
register class: `QuantumAlias` or `ClassicalAlias`. An alias MAY be defined from
an earlier alias (`QUAL` → `QALLOC QUAL`). Aliases do not create registers; they
are pure spellings. Aliases are case-sensitive.

**`.def`** — identical to `.alias`.

**`.qubits N`** — declares an upper bound on the peak number of live qubits.
If the program allocates more (even transiently) the assembler reports `E0408`.
The declared value must be ≤ 16; larger values report `E0408` at the directive.
Without `.qubits`, the assembler computes the peak itself.

**`.cregs N`** — declares how many classical registers the program uses,
which determines the width of the outcome bit string in run summaries. The
declared value must be ≤ 64; larger values report `E0403`.

**`.name "/"`.desc`** — free-form strings written into the bytecode `Metadata`
section as `name=` / `description=`. Newlines in the value are replaced by spaces
and `"` by `'` so the metadata stays one line per key.

Directives have no effect on the program counter: they never emit an
instruction.

## 7. Labels, constants and aliases

Name resolution uses a **two-pass** algorithm:

1. **Collection** — every label definition, `.equ` and `.alias`/`.def` is
   recorded with its kind and its source span. A second definition of the same
   name is reported as `E0302` (duplicate label) or `E0301` (duplicate symbol),
   with the earlier definition attached as a secondary span. The first
   definition wins.
2. **Resolution** — operands and jump targets are resolved against the collected
   table. Forward references therefore work: a jump may target a label defined
   later in the file.

| Name kind | May be used as |
|---|---|
| Label | jump target only |
| Constant | classical register index, quantum register index, jump target, alias source (as integer) |
| Quantum alias | quantum register operand |
| Classical alias | classical register operand |

Using a label where a register is expected is reported as `E0304`
("labels are addresses; use `.equ` for values").

Symbol names share one namespace: a label and a constant cannot have the same
name.

## 8. Jump targets

A jump target resolves to an **instruction index** (`u16`), not a byte offset.

| Form | Meaning |
|---|---|
| `label` | Index of the instruction that follows the label |
| `<integer>` | Literal instruction index |
| `.equ` constant | Literal instruction index |
| `+N` | `index_of_this_instruction + 1 + N` |
| `-N` | `index_of_this_instruction + 1 − N` |

Relative targets are measured from the address of the **next** instruction,
i.e. from the position where execution would continue if the jump were not
taken:

- `JMP +1` skips one instruction;
- `JMP -1` jumps back to itself (an infinite loop, stopped by the fuel limit);
- `JMP -2` jumps to the instruction before itself.

Examples (verified against the reference assembler):

```asm
        # instruction indices
QALLOC q0          # 0
loop:              # 1
        X q0       # 1
        JMP -2     # 2  → 2 + 1 - 2 = 1
        HALT       # 3
```

```asm
QALLOC q0          # 0
JMP +2             # 1  → 1 + 1 + 2 = 4
X q0               # 2
X q0               # 3
HALT               # 4
```

Real assembler output for the second program with `qvm assemble -v` (byte
offsets on the left, instruction index next):

```text
   0  0000  QALLOC q0
   1  0002  JMP 4
   2  0005  X q0
   3  0007  X q0
   4  0009  HALT
```

The listing shows the resolved absolute index (`4`), not the source spelling
`+2`.

and for

```asm
QALLOC q0
MEASURE q0, r0
JMP_IF r0, +2
X q0
X q0
HALT
```

the relative target `+2` resolves to instruction index 5:

```text
   0  0000  QALLOC q0
   1  0002  MEASURE q0, r0
   2  0005  JMP_IF r0, 5
   3  0009  X q0
   4  000B  X q0
   5  000D  HALT
```

A target is valid iff `0 ≤ target < instruction_count`. A negative index, an
index past the last instruction, or a relative back-jump beyond the start of the
program is reported as `E0406`. Jump targets are 16-bit. Because a program is
capped at 65 535 instructions, every instruction index is representable; the
`E0409` "program too large" code is reserved for formats that would need it and
is not emitted by the reference assembler in V0.1.0.

## 9. Semantic checks

These checks run after parsing, on the whole program, before linking. An
error-severity diagnostic prevents program output.

| Check | Code | Notes |
|---|---|---|
| Quantum register used before `QALLOC` | `E0400` | Includes use after `QFREE`; the secondary span points at the `QFREE` |
| `QALLOC` of a register that is already live | `E0402` | Secondary span points at the earlier `QALLOC` |
| `QFREE` of a register that is not live | `E0401` | Secondary span points at the earlier `QFREE` |
| Register index out of range | `E0205` (quantum) / `E0403` (classical) | `q0..q31`, `r0..r63` |
| Same register twice in one gate | `E0405` | `CNOT q0, q0` |
| Program without any `HALT` | `E0407` | Reported at line 1 |
| Peak allocation above 16 or above `.qubits` | `E0408` | |
| Jump target outside the program | `E0406` | |
| Undefined symbol | `E0300` | |
| Duplicate symbol / label | `E0301` / `E0302` | |
| Label used as a value | `E0304` | |
| Assembler output failed bytecode verification | `E0500` | Internal consistency guard |

**Liveness is analysed linearly**, in source order, not along control-flow
paths. A register allocated inside a conditional branch is therefore treated as
allocated for the remainder of the file; conversely a program that jumps over a
`QALLOC` and then uses the register is accepted by the assembler and fails at
runtime with a register-not-live error. Loops are checked for syntax and for
unreachability, not for termination; termination is enforced at run time by the
fuel limit.

## 10. Warnings

Warnings never prevent output unless `--deny-warnings` is given.

| Warning | Code | When |
|---|---|---|
| `W1100` unused qubit | | Register allocated but never used by a gate, measurement or reset |
| `W1101` unreachable code | | Instructions after an unconditional `HALT` |
| `W1102` redundant gate | | The same self-inverse 1-qubit gate (`H`, `X`, `Y`, `Z`, `I`) applied twice in a row to the same register |
| `W1103` NOP padding | | Every `NOP` |
| `W1104` free never reallocated | | Every `QFREE` (the physical qubit slot is returned, not reused) |
| `W1106` unobserved measurement | | A `MEASURE` whose destination is never read by a conditional jump |
| `W1107` unused alias | | An alias, `.def` or `.equ` that is never referenced |

`W1105` (unused classical register) is defined in the diagnostic vocabulary but
is not currently emitted by the reference assembler.

Note that `W1106` fires for every statistics-only program — including
`bell.qvma` and `ghz.qvma`. That is expected: use `--deny-warnings` only for
programs that route every measurement through a conditional jump.

## 11. Diagnostic codes

Codes are stable identifiers. Users may grep for them, tests assert on them, and
they MUST NOT be renumbered or repurposed within a release series.

| Code | Severity | Name | Meaning | Typical trigger |
|---|---|---|---|---|
| `E0100` | error | unterminated block comment | A `/*` block comment is never closed | `/* oops` without `*/` |
| `E0101` | error | unterminated string | A string literal is missing its closing quote | `.name "bell` |
| `E0102` | error | invalid escape | Unknown escape sequence in a string literal | `"\q"` |
| `E0103` | error | tab indentation | Tab characters used for indentation (ambiguous columns). *Defined; not emitted by the reference lexer in V0.1.0.* | — |
| `E0200` | error | expected token | The syntax does not match the assembly grammar (e.g. missing `,` between operands) | `CNOT q0 q1` |
| `E0201` | error | expected label | A symbol name was expected | `.equ = 3` |
| `E0202` | error | too few operands | The instruction needs more operands | `CNOT q0` |
| `E0203` | error | too many operands | The instruction takes no more operands | `HALT q0` |
| `E0204` | error | wrong operand kind | Operand is not of the expected kind | `H r0`, `MEASURE q0, q1` |
| `E0205` | error | bad register index | Quantum register index not in `q0..q31` | `QALLOC q32` |
| `E0206` | error | bad integer | Expected a non-negative decimal integer | `JMP 99999999999999999999` |
| `E0207` | error | bad alias | Alias/constant defined without the `NAME = VALUE` form | `.alias TARGET` |
| `E0208` | error | unknown directive | Unknown or unsupported assembler directive | `.foo 1`, `.include "x"` |
| `E0209` | error | unknown mnemonic | Unknown instruction word or stray character | `FOO q0`, `H q0 %`, a BOM |
| `E0300` | error | undefined symbol | Symbol used before definition or never defined | `JMP nowhere` |
| `E0301` | error | duplicate symbol | A constant or alias is defined twice | two `.equ N = …` |
| `E0302` | error | duplicate label | A label is defined twice | `a: … a:` |
| `E0303` | error | bad register name | Register name is malformed | `qx`, `q1x` |
| `E0304` | error | label as value | A label used where a register value is required | `H start:` |
| `E0305` | error | circular alias | Aliases form a cycle. *Defined; the reference assembler reports `E0300` for unresolvable alias chains instead.* | — |
| `E0306` | error | reassigned constant | An `.equ` constant is re-assigned. *Defined; re-assignment is currently reported as the more general `E0301`.* | two `.equ N = …` |
| `E0307` | error | constant must be integer | A `.equ` value is not an integer | `.equ N = "abc"` |
| `E0400` | error | unallocated register | Quantum register used while not allocated | `H q1` with no `QALLOC q1` |
| `E0401` | error | freed register | `QFREE` of a register that is not live | `QFREE q0` twice |
| `E0402` | error | register already allocated | `QALLOC` of a live register | `QALLOC q0` twice |
| `E0403` | error | bad classical register | Classical register index outside `r0..r63` | `MEASURE q0, r64`, `.cregs 65` |
| `E0404` | error | uninitialized classical register | A conditional jump tests a classical register that no `MEASURE` wrote. *Emitted with error severity although its message reads like a warning.* | `JMP_IF r2, end` with no `MEASURE …, r2` and no alias binding `r2` |
| `E0405` | error | duplicate operand | The same register appears twice in one gate | `CNOT q0, q0` |
| `E0406` | error | bad jump target | Jump target outside the program, or beyond the `u16` address space | `JMP nowhere` (beyond end), `JMP -99` |
| `E0407` | error | missing `HALT` | The program contains no `HALT` | program ending without `HALT` |
| `E0408` | error | too many qubits | The program allocates more than 16 qubits (or more than `.qubits` declares) | `.qubits 1` + two `QALLOC`s |
| `E0409` | error | program too large | Program exceeds the 16-bit address space. *Defined; not emitted by the reference assembler in V0.1.0 (the 65 535-instruction format limit is enforced by the bytecode layer).* | — |
| `E0410` | error | `MEASURE_ALL` overflow | `MEASURE_ALL` used when too many registers are live for the classical file | defensive; unreachable with ≤ 16 qubits |
| `E0500` | error | internal verification failure | Internal consistency check failed: the assembled program did not survive the bytecode round trip, or the input file cannot be read. *Also used by the library for I/O failures.* | unreadable file (library API) |
| `W1100` | warning | unused qubit | Register allocated but never operated on | `QALLOC q1` with no gate on `q1` |
| `W1101` | warning | unreachable code | Instruction can never be executed (after an unconditional `HALT`) | code after `HALT` |
| `W1102` | warning | redundant gate | Consecutive identical self-inverse 1-qubit gates | `H q0` / `H q0` |
| `W1103` | warning | `NOP` padding | `NOP` has no effect | any `NOP` |
| `W1104` | warning | free never reallocated | `QFREE` returns the slot to the allocator | every `QFREE` |
| `W1105` | warning | unused classical register | Classical register written but never read. *Defined; not currently emitted.* | — |
| `W1106` | warning | unobserved measurement | The measurement outcome is never used by a conditional jump | `MEASURE q0, r0` with no `JMP_IF r0, …` |
| `W1107` | warning | unused alias | Alias or constant defined but never used | `.equ ONE = 1` (unused) |

Rendering of a diagnostic (format only; the exact message text varies with the
program):

```text
bell.qvma:5:3: error[E0400]: H uses `q1` before it is allocated
  |
5 |         H q1
  |           ^^ error[E0400]
  = help: add `QALLOC q1` earlier in the program
```

`qvm assemble` exits with `1` when any error was reported and with `2` when the
input file cannot be read.

Worked example (real output of the reference assembler):

```text
bad.qvma:1:1: error[E0407]: the program contains no HALT instruction
  |
1 | QALLOC q0
  | ^ error[E0407]
  = help: execution would run off the end of the program, so add `HALT`
bad.qvma:2:1: warning[W1104]: `q0` is freed; its qubit slot is returned to the allocator
  |
2 | QFREE q0
  | ^^^^^^^^ warning[W1104]
bad.qvma:3:3: error[E0400]: H uses `q0` before it is allocated
  |
3 | H q0
  |   ^^ error[E0400]
freed here:
  |
2 | QFREE q0
  | ^^^^^^^^ note
  = help: add `QALLOC q0` earlier in the program
```

## 12. Diagnostic rendering

Each diagnostic has:

- a **stable code** (`E0400`),
- a **severity** (`error`, `warning`, `note`),
- a **message**,
- a primary **span** (line, column, byte range),
- an optional **secondary span** with a message ("freed here", "allocated here",
  "previously defined here"),
- an optional **help** line.

Rendering format:

```text
<file>:<line>:<column>: <severity>[<code>]: <message>
  <gutter> |
<line> | <source line>
  <gutter> | <padding>^^^^ <severity>[<code>]
<secondary message>:
  <gutter> |
<line> | <source line>
  <gutter> | <padding>^^^^ note
  = help: <help text>
```

Carets are placed under the first character of the span and span its width in
characters (at least one caret). Diagnostics are sorted by line, then column,
then severity, then numeric code.

## 13. Output program

When no error-level diagnostic remains, the assembler produces a
`qvm_bytecode::Program` with:

| Field | Value |
|---|---|
| `instructions` | One entry per instruction, in source order, addresses resolved |
| `qubit_count` | `.qubits` value if declared, else `max(peak live qubits, highest quantum register operand + 1)`; MUST be ≤ 16 |
| `classical_registers` | `.cregs` value if declared, else highest written classical register + 1; capped at 64 |
| `constants[0]` | `.source` value, else the file name given to the assembler |
| `constants[1..]` | One entry per distinct instruction text used by the source map |
| `source_map` | One record per instruction: index, source line, source column, text constant |
| `metadata` | `generator=qvm-assembler <version>`, plus `source-path`, `name`, `description` when available, sorted by key |

Encoding is byte-for-byte deterministic: the same source assembled twice yields
identical files.

## 14. Known gaps in V0.1.0

The following were expected but are **not** behaviour of the reference
assembler in 0.1.0. They are documented here so specifications and code can be
reconciled deliberately:

1. **`E0306` (re-assigned `.equ` constant) is never emitted.** A second
   `.equ NAME = …` is reported as `E0301` (duplicate symbol) by the symbol
   table, and the first definition wins.
2. **`E0305` (circular alias) is never emitted.** An alias built from an
   undefined name is reported as `E0300`.
3. **`E0103` (tab indentation) is never emitted.** Tabs are accepted as
   whitespace.
4. **`W1105` (unused classical register) is never emitted.**
5. **`E0404` is emitted with error severity, not warning severity.** Its
   message ("tested but never written") reads like a warning, and classical
   registers are legitimately zero before the first write. Because it is an
   error, a program fails to assemble when a conditional jump reads a classical
   register that no `MEASURE` statement wrote with an explicit `rN` operand.
   The reference test `assembler::tests::aliases_and_constants_work` currently
   fails for exactly this reason (see `CONTRIBUTING.md`).
6. **`BARRIER`'s operand list is not encoded.** `BARRIER q0, q1, q2` parses and
   assembles (the listing shows a bare `BARRIER`), because the opcode carries no
   operand bytes. The registers are documentation only.
7. **`.include` is parsed as a known directive name but always rejected with
   `E0208`.**
8. **Lexing is byte-oriented inside tokens.** Non-ASCII characters outside
   comments and strings are reported as `E0209`.
9. **No `.else`/`.if`/macro facilities** — control flow must be written with
   `JMP*`, and every register must be allocated explicitly.

## Appendix A: complete example

`examples/teleportation.qvma` (abridged) demonstrates labels, relative and
labelled jumps, aliases and classical feedback:

```asm
QALLOC q0
        X q0                 ; Alice's state to teleport: |1>
QALLOC q1
QALLOC q2
        H q1
        CNOT q1, q2          ; shared pair (|00> + |11>)/sqrt(2)

        CNOT q0, q1
        H q0
        MEASURE q0, r0
        MEASURE q1, r1

        JMP_IF_EQ r1, r0, fix_xz
        JMP_IF r1, fix_x
        JMP_IF r0, fix_z
        JMP verify
fix_xz:
        Z q2
        JMP apply_x
fix_z:
        Z q2
        JMP verify
fix_x:
apply_x:
        X q2

verify:
        H q2
        MEASURE q2, r2
HALT
```

This program assembles into 23 instructions (936 bytes of bytecode) with three
classical registers; `r2` is `0` in every shot.

For reference, `qvm assemble <file> -v` prints the instruction listing with byte
offsets, which is the quickest way to confirm how labels and `+N`/`-N` targets
resolved.
