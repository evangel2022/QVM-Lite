# QVM-Lite ISA Specification

**ISA version `qvm-isa/1.0`** — normative.

This document specifies the QVM-Lite Quantum Instruction Set Architecture: the
opcode table, instruction classes, operand encoding, architectural limits and
the execution semantics of every instruction. It is the normative reference for
the `qvm-isa` and `qvm-core` crates and for the bytecode and assembly
specifications.

The key words **MUST**, **MUST NOT**, **REQUIRED**, **SHALL**, **SHOULD**,
**SHOULD NOT**, **RECOMMENDED**, **MAY** and **OPTIONAL** are to be interpreted
as described in [RFC 2119](https://www.rfc-editor.org/rfc/rfc2119).

## Table of contents

- [1. Scope and conformance](#1-scope-and-conformance)
- [2. Versioning](#2-versioning)
- [3. Architectural model](#3-architectural-model)
- [4. Architectural limits](#4-architectural-limits)
- [5. Instruction classes](#5-instruction-classes)
- [6. Opcode table](#6-opcode-table)
- [7. Instruction encoding](#7-instruction-encoding)
- [8. Semantics: control](#8-semantics-control)
- [9. Semantics: allocation and reset](#9-semantics-allocation-and-reset)
- [10. Semantics: single-qubit gates](#10-semantics-single-qubit-gates)
- [11. Semantics: two- and three-qubit gates](#11-semantics-two--and-three-qubit-gates)
- [12. Semantics: measurement](#12-semantics-measurement)
- [13. Semantics: `BARRIER`](#13-semantics-barrier)
- [14. Qubit ordering](#14-qubit-ordering)
- [15. Numerical contract](#15-numerical-contract)
- [16. Validation rules](#16-validation-rules)
- [17. Conformance](#17-conformance)
- [Appendix A: gate matrices](#appendix-a-gate-matrices)
- [Appendix B: full opcode matrix](#appendix-b-full-opcode-matrix)

---

## 1. Scope and conformance

This specification covers **ISA v1**, as implemented by `qvm-isa` 0.1.0.

Three kinds of implementer are recognised:

| Role | Must satisfy |
|---|---|
| **Encoder** | §7 encoding, §4 limits, §16 validation rules that can be checked statically |
| **Verifier** | Every rule in §16, plus rejection of the byte values in §6.1 |
| **Executor** | §8–§15 semantics |

The reference implementation is:

- opcode table and layouts: `crates/qvm-isa/src/opcode.rs`
- instruction record and codec: `crates/qvm-isa/src/instruction.rs`
- execution: `crates/qvm-core/src/vm.rs`, `machine.rs`, `state.rs`, `gates.rs`

QVM-Lite **is a classical state-vector simulator**. No part of this
specification describes execution on physical quantum hardware, and none is
claimed.

## 2. Versioning

| Constant | Value | Meaning |
|---|---|---|
| `ISA_MAJOR` | `1` | Major version; encoding every bytecode file header MUST record it |
| `ISA_MINOR` | `0` | Minor version |
| Version string | `qvm-isa/1.0` | `format!("qvm-isa/{ISA_MAJOR}.{ISA_MINOR}")` |

- A loader with major version *N* **MUST** reject bytecode whose major version
  differs from *N*.
- Additive changes (new opcodes that older executors reject as unknown) keep
  `ISA_MAJOR` and increment `ISA_MINOR`. A loader **SHOULD** accept a file whose
  minor version is *not greater* than its own, and **MUST** reject a file whose
  minor version is greater than its own (it may contain unknown opcodes).
- Semantic or layout changes **MUST** increment `ISA_MAJOR`.
- Opcode byte values **MUST NOT** be renumbered within a major version.

## 3. Architectural model

An ISA-v1 machine consists of:

| Component | Size | Description |
|---|---|---|
| Quantum register file | 32 registers, `q0`..`q31` | Named handles to physical qubits |
| Classical register file | 64 registers, `r0`..`r63` | Each holds one bit |
| Physical qubit pool | ≤ 16 qubits | Backing store for live registers |
| Program counter | `u32` instruction index | Not a byte offset; see §7.3 |
| State vector | 2ⁿ complex amplitudes | n = size of the qubit pool |

**Register model.** A quantum register is a *name*, not storage. `QALLOC q7`
binds the name `q7` to a freshly created physical qubit for the remainder of the
current shot. Until it is allocated, and after it is freed, any instruction that
uses `q7` as a quantum operand is invalid (see §16).

**Classical registers.** Classical registers hold a single bit each and are
backed by one 64-bit word. They are cleared to `0` at the start of every shot.
Reading a classical register that was never written is legal and yields `0`, but
the assembler SHOULD warn about it (`E0404`).

**Shots.** A *shot* is one complete execution of the program from instruction
`0`. Every shot starts from a fresh machine:

- the state vector is |0…0⟩ over one qubit, grown on demand;
- every quantum register is unbound;
- the classical register file is zero;
- the program counter is `0`;
- the measurement log is empty.

Only aggregated outcome counts survive between shots. Shots therefore
**MUST** be statistically independent.

## 4. Architectural limits

| Constant | Value | Meaning |
|---|---|---|
| `MAX_QUBITS` | 16 | Maximum physical qubits a single shot may allocate (65 536 amplitudes) |
| `MAX_QUANTUM_REGISTERS` | 32 | Quantum register operands are `0..=31` |
| `MAX_CLASSICAL_REGISTERS` | 64 | Classical register operands are `0..=63` |
| `CLASSICAL_RESULT_BITS` | 16 | Number of classical registers (`r0`..`r15`) that appear in the run summary bit string |
| `CLASSICAL_REGISTER_WORDS` | 1 | 64-bit words backing the classical register file |
| `MAX_INSTRUCTIONS` | 65 536 | Maximum instructions in a program |
| `ADDRESS_MAX` | 65 535 | Largest jump address (`u16::MAX`) |

> `CLASSICAL_RESULT_BITS` does **not** reduce the number of usable classical
> registers: all 64 are addressable and executable. It only limits how many
> appear in the human-readable summary string produced by the VM.

Runtime-configurable limits (shot count, fuel, memory budget) are **not** part of
the ISA; see `qvm_core::config::RunConfig` and `docs/ARCHITECTURE.md`.

## 5. Instruction classes

Every opcode belongs to exactly one class. The class determines which validation
and execution rules apply.

| Class | Name in `InstructionClass::name()` | Members | `touches_quantum_state()` | `is_measurement()` |
|---|---|---|---|---|
| `Control` | `control` | `NOP`, `HALT`, `JMP`, `JMP_IF`, `JMP_IFZ`, `JMP_IFNZ`, `JMP_IF_EQ` | no | no |
| `Alloc` | `alloc` | `QALLOC`, `QFREE` | yes | no |
| `Reset` | `reset` | `QRESET`, `RESET` | yes | no |
| `Gate1` | `gate1` | `I`, `X`, `Y`, `Z`, `H`, `S`, `T`, `SX`, `SDG`, `TDG`, `SXDG` | yes | no |
| `Gate2` | `gate2` | `CNOT`, `CZ`, `SWAP`, `CH` | yes | no |
| `Gate3` | `gate3` | `CCX`, `CSWAP` | yes | no |
| `Measure` | `measure` | `MEASURE`, `MEASURE_Q`, `MEASURE_ALL` | yes | yes |
| `Barrier` | `barrier` | `BARRIER` | yes | no |

Derived predicates used by the verifier and the assembler:

- `is_gate(op)` — class is `Gate1`, `Gate2` or `Gate3`.
- `is_terminator(op)` — `HALT` only.
- `is_branch(op)` — `JMP` or any of the four conditional jumps.
- `is_conditional_branch(op)` — `JMP_IF`, `JMP_IFZ`, `JMP_IFNZ`, `JMP_IF_EQ`.
  An executor **MUST** treat only these four as readers of classical registers;
  `MEASURE`'s classical operand is a **destination**, and `JMP` reads only the
  program counter.

## 6. Opcode table

### 6.1 Defined opcodes

Opcodes are grouped by numeric range. **Every other byte value (0x00–0xFF not
listed below) is an unknown opcode** and **MUST** be rejected during
verification; an executor **MUST NOT** execute it.

| Byte | Mnemonic | Class | Operands (assembly form) | Encoded length |
|---|---|---|---|---|
| `0x00` | `NOP` | Control | — | 1 |
| `0x01` | `HALT` | Control | — | 1 |
| `0x02` | `JMP` | Control | `<addr>` | 3 |
| `0x03` | `JMP_IF` | Control | `rA, <addr>` | 4 |
| `0x04` | `JMP_IFZ` | Control | `rA, <addr>` | 4 |
| `0x05` | `JMP_IFNZ` | Control | `rA, <addr>` | 4 |
| `0x06` | `JMP_IF_EQ` | Control | `rA, rB, <addr>` | 5 |
| `0x10` | `QALLOC` | Alloc | `qA` | 2 |
| `0x11` | `QFREE` | Alloc | `qA` | 2 |
| `0x12` | `QRESET` | Reset | `qA` | 2 |
| `0x20` | `I` | Gate1 | `qA` | 2 |
| `0x21` | `X` | Gate1 | `qA` | 2 |
| `0x22` | `Y` | Gate1 | `qA` | 2 |
| `0x23` | `Z` | Gate1 | `qA` | 2 |
| `0x24` | `H` | Gate1 | `qA` | 2 |
| `0x25` | `S` | Gate1 | `qA` | 2 |
| `0x26` | `T` | Gate1 | `qA` | 2 |
| `0x27` | `SX` | Gate1 | `qA` | 2 |
| `0x28` | `SDG` | Gate1 | `qA` | 2 |
| `0x29` | `TDG` | Gate1 | `qA` | 2 |
| `0x2A` | `SXDG` | Gate1 | `qA` | 2 |
| `0x30` | `CNOT` | Gate2 | `qA, qB` | 3 |
| `0x31` | `CZ` | Gate2 | `qA, qB` | 3 |
| `0x32` | `SWAP` | Gate2 | `qA, qB` | 3 |
| `0x33` | `CH` | Gate2 | `qA, qB` | 3 |
| `0x40` | `CCX` | Gate3 | `qA, qB, qC` | 4 |
| `0x41` | `CSWAP` | Gate3 | `qA, qB, qC` | 4 |
| `0x50` | `MEASURE` | Measure | `qA, rB` | 3 |
| `0x51` | `MEASURE_Q` | Measure | `qA` | 2 |
| `0x52` | `MEASURE_ALL` | Measure | — | 1 |
| `0x53` | `RESET` | Reset | `qA` | 2 |
| `0x60` | `BARRIER` | Barrier | — | 1 |

There are exactly **32** defined opcodes (`OpCode::ALL`).

### 6.2 Numeric ranges

| Range | Class group |
|---|---|
| `0x00`–`0x0F` | Control |
| `0x10`–`0x1F` | Allocation / reset |
| `0x20`–`0x2F` | 1-qubit gates |
| `0x30`–`0x3F` | 2-qubit gates |
| `0x40`–`0x4F` | 3-qubit gates |
| `0x50`–`0x5F` | Measurement |
| `0x60`–`0x6F` | Scheduling |
| `0x70`–`0xFF` | Undefined — reserved |

Implementations **MUST NOT** assign meaning to bytes in a reserved range within
`ISA_MAJOR = 1`.

### 6.3 Mnemonic lookup

`OpCode::from_mnemonic` compares ASCII-case-insensitively against the canonical
uppercase mnemonic. The disassembler and all diagnostics **MUST** emit the
canonical uppercase form (`CNOT`, `JMP_IF_EQ`, `SXDG`).

## 7. Instruction encoding

### 7.1 Operand layout

Each opcode has a fixed operand layout described by
`(quantum, classical, address)`:

- `quantum` — number of quantum-register operand bytes (0–3),
- `classical` — number of classical-register operand bytes (0–2),
- `address` — whether a trailing `u16` jump address is present.

The encoded instruction is:

```text
+--------+-------------------+---------------------+---------------------------+
| opcode | quantum operands  | classical operands  | jump address (if present) |
| 1 byte | quantum × 1 byte  | classical × 1 byte  | 2 bytes, little-endian    |
+--------+-------------------+---------------------+---------------------------+
```

Total encoded length = `1 + quantum + classical + (2 if address else 0)`.

| Opcode(s) | quantum | classical | address |
|---|---|---|---|
| `NOP`, `HALT`, `BARRIER`, `MEASURE_ALL` | 0 | 0 | no |
| `JMP` | 0 | 0 | yes |
| `JMP_IF`, `JMP_IFZ`, `JMP_IFNZ` | 0 | 1 | yes |
| `JMP_IF_EQ` | 0 | 2 | yes |
| `QALLOC`, `QFREE`, `QRESET`, `RESET`, `MEASURE_Q`, all 1-qubit gates | 1 | 0 | no |
| `MEASURE` | 1 | 1 | no |
| `CNOT`, `CZ`, `SWAP`, `CH` | 2 | 0 | no |
| `CCX`, `CSWAP` | 3 | 0 | no |

Operand order is **quantum registers first, then classical registers, then the
address**. `MEASURE q3, r0` therefore encodes `0x50 0x03 0x00`.

### 7.2 Reserved operand bytes

An instruction record has three quantum slots and two classical slots. Slots
not used by the opcode, and the address field when the opcode has no address
operand, **MUST** be zero. A verifier **MUST** reject an instruction whose
unused slots are non-zero. This guarantees a one-to-one mapping between an
instruction's meaning and its bytes.

### 7.3 Addresses are instruction indices

A jump address is a `u16` **instruction index**, not a byte offset. The program
counter is likewise an instruction index. Byte offsets appear only in listings
produced by the disassembler (`format_listing`) and in bytecode diagnostics.

Valid targets are `0..instruction_count - 1`. A verifier **MUST** reject a branch
whose target is `>= instruction_count`. Jumping to the instruction *after* the
last one is not expressible; a program that wants to stop MUST use `HALT`.

### 7.4 Register operand ranges

Quantum register bytes **MUST** be `< 32`; classical register bytes **MUST** be
`< 64`. The encoder rejects registers `>= 32` uniformly (the shared byte-width
check uses `max(32, 64)`); the verifier applies the per-class ranges above and
in §16.

## 8. Semantics: control

Let `pc` denote the program counter before executing the instruction and
`n` the number of instructions in the program.

| Opcode | Semantics |
|---|---|
| `NOP` | No effect. `pc ← pc + 1`. |
| `HALT` | Ends the shot successfully. The classical registers are sampled into the shot's outcome bit string. No further instruction in the shot executes. |
| `JMP <addr>` | `pc ← addr`. |
| `JMP_IF rA, <addr>` | If `rA = 1`, `pc ← addr`; otherwise `pc ← pc + 1`. |
| `JMP_IFZ rA, <addr>` | If `rA = 0`, `pc ← addr`; otherwise `pc ← pc + 1`. |
| `JMP_IFNZ rA, <addr>` | Identical to `JMP_IF` (`rA ≠ 0` ⇔ `rA = 1`): `pc ← addr` when `rA = 1`. |
| `JMP_IF_EQ rA, rB, <addr>` | If `rA = rB` (both 0 or both 1), `pc ← addr`; otherwise `pc ← pc + 1`. |

**Falling off the end.** If an instruction other than `HALT` computes a next
`pc` that is `>= n`, execution fails with `ProgramCounterOutOfRange`. This is a
runtime error, never a silent halt. A verifier **MUST** additionally require that
at least one `HALT` exists anywhere in the program, but this does not guarantee
reachability — a program may still run off the end.

`JMP_IFNZ` exists for symmetry with `JMP_IFZ` and has exactly the same effect as
`JMP_IF`.

## 9. Semantics: allocation and reset

### 9.1 The qubit pool

A shot owns a pool of physical qubits, indexed `0, 1, 2, …`, created on demand.
`pool_len` is the number of qubits handed out so far. Each live register is bound
to exactly one pool index, and a binding **MUST NOT** change while the register is
live.

The state vector is grown by appending a qubit in state |0⟩: with the
little-endian convention of §14, `kron(state, |0⟩)` keeps the old amplitudes in
the lower half of the vector and zeroes the upper half.

### 9.2 `QALLOC qA`

1. `qA` **MUST NOT** currently be live, and `A` **MUST** be `< 32`.
2. A **new** physical qubit is appended to the pool; its index is
   `pool_len` before the operation.
3. `qA` is bound to that qubit. The new qubit is in state |0⟩ and, because the
   state is extended by `kron(state, |0⟩)`, existing amplitudes are unchanged.
4. The allocation **MUST** fail if it would make `pool_len > 16`.

**Consequence (normative):** allocation never reuses a physical qubit that was
freed earlier in the same shot. A shot that performs 17 `QALLOC` operations
fails even if it frees registers in between. See §9.5.

### 9.3 `QFREE qA`

1. `qA` **MUST** be live.
2. The binding is removed; `qA` may be allocated again later in the shot.
3. The physical qubit **MUST** be retained, with its amplitude intact, until the
   end of the shot. Its index is never reused, so every binding stays valid.
4. Freeing **MUST NOT** collapse, reset or otherwise modify the entangled state.

After `QFREE qA`, using `qA` in any quantum-operand position is invalid until it
is allocated again.

### 9.4 `RESET qA` and `QRESET qA`

Both require `qA` to be live.

| Opcode | Semantics |
|---|---|
| `RESET qA` | Force the *current* physical qubit of `qA` to ket-0 deterministically, **without** disturbing other qubits beyond what the projection requires. |
| `QRESET qA` | Free `qA` and immediately allocate a **fresh** ket-0 physical qubit to it (allocating a new pool index). |

`RESET` is implemented as: if the marginal probability of |1⟩ is greater than a
numerical epsilon, project the qubit onto |1⟩ and then apply `X`; the projector
branch is chosen deterministically so `RESET` consumes no randomness and always
leaves the qubit in |0⟩ with probability 1. If the qubit is already |0⟩ the
operation is a no-op. Because this uses a deterministic projection rather than a
sampled measurement, `RESET` is a *state-preparation* operation, not a
measurement, and it does NOT write a classical register.

`QRESET` consumes a fresh pool index exactly like `QALLOC`, so repeated
`QRESET`s in one shot can exhaust the qubit pool (§9.5).

### 9.5 Pool exhaustion (normative limitation)

Because qubits are append-only within a shot, the effective capacity of a shot is
16 physical qubits in total, counting every `QALLOC` and `QRESET`. A program
whose peak number of `QALLOC` + `QRESET` operations exceeds 16 **MUST** fail at
runtime with a qubit-budget error. Implementations SHOULD detect the static
peak where possible (the assembler reports `E0408` when it can).

The `QFREE`-then-`QALLOC` sequence is otherwise well formed: the register name
is reusable, only the physical qubit is not.

## 10. Semantics: single-qubit gates

All single-qubit gates are exact unitary operators on one physical qubit and
modify no other qubit's marginal amplitudes beyond the algebraic consequence of
the operator. Matrices are in the computational basis `(|0⟩, |1⟩)`, with global
phase conventions fixed as listed in Appendix A.

| Opcode | Operator |
|---|---|
| `I` | Identity |
| `X` | Pauli X — bit flip |
| `Y` | Pauli Y — maps ket-0 to `i`·ket-1 and ket-1 to `−i`·ket-0 |
| `Z` | Pauli Z — phase flip |
| `H` | Hadamard — `(1/√2)·[[1, 1], [1, −1]]` |
| `S` | Phase gate — `diag(1, i)` |
| `T` | π/8 gate — `diag(1, e^{iπ/4})` |
| `SX` | √X — `½·[[1+i, 1−i], [1−i, 1+i]]` |
| `SDG` | `S†` — `diag(1, −i)` |
| `TDG` | `T†` — `diag(1, e^{−iπ/4})` |
| `SXDG` | `SX†` — `½·[[1−i, 1+i], [1+i, 1−i]]` |

Guaranteed identities (normative, and tested):

- `SX · SX = X`
- `SDG · S = I`, `TDG · T = I`
- `H · H = I`, `X · X = Y · Y = Z · Z = I`
- `I` is a no-op but **MUST** still be executed, traced and validated

## 11. Semantics: two- and three-qubit gates

Operand order is significant. All operands **MUST** refer to distinct live
registers; an executor **MUST** reject an instruction that names the same
register twice (and the assembler **MUST** reject it with `E0405`).

| Opcode | Operands | Semantics |
|---|---|---|
| `CNOT` | `qA` control, `qB` target | Flip `qB` iff `qA` = 1 |
| `CZ` | `qA`, `qB` | Phase −1 on the ket-11 component of the pair |
| `SWAP` | `qA`, `qB` | Exchange the two qubits |
| `CH` | `qA` control, `qB` target | Apply `H` to `qB` in the `qA = 1` subspace |
| `CCX` | `qA`, `qB` controls, `qC` target | Flip `qC` iff both controls are 1 |
| `CSWAP` | `qA` control, `qB`, `qC` targets | Swap `qB` and `qC` iff `qA` = 1 |

`CZ` is symmetric in its two operands. `CNOT`, `CH`, `SWAP` and `CSWAP` are not
symmetric in the sense that control and target positions matter (for `SWAP` the
operation is symmetric; the operand order is only a matter of notation).

## 12. Semantics: measurement

### 12.1 Born rule and collapse

To measure a physical qubit `b` whose marginal probability of |1⟩ is
`p₁ = Σ_{i : bit b of i = 1} |aᵢ|²`:

1. Draw `u` uniformly from `[0, 1)` from the shot's seeded PRNG.
2. The outcome is `o = 1` if `u < p₁`, otherwise `o = 0`.
3. Project the state onto `o` and renormalise by `1/√p_o`. Every amplitude with
   the other eigenvalue becomes exactly zero.

Because the PRNG is seeded (ChaCha20), measurements are reproducible: the same
seed and the same program **MUST** produce the same outcome sequence.

A measurement whose outcome probability is zero (`p_o = 0`) is a numerical
error, not a silent outcome. Implementations MUST NOT sample an impossible
outcome; a measurement with `p₁ ∈ {0, 1}` deterministically yields that value.

### 12.2 `MEASURE qA, rB`

1. `qA` **MUST** be live and `B` **MUST** be `< 64`.
2. Sample and collapse as in §12.1.
3. Store the outcome bit in `rB`, overwriting any previous value.
4. Record a measurement record (register, physical qubit, classical register,
   outcome, probability before collapse).

`MEASURE` writes exactly one classical bit; it never clears other registers.

### 12.3 `MEASURE_Q qA`

`MEASURE_Q` samples and collapses exactly like `MEASURE`, but writes no classical
register. The outcome is recorded in the measurement log (tagged with an invalid
classical-register marker) and is available to the tracer, but it is not
observable by the program itself. `rB` is left untouched.

### 12.4 `MEASURE_ALL`

Measures **every live register** in ascending register order, writing register
`k`'s outcome into classical register `k`. Non-live registers are not measured.
The shot's outcome bit string therefore contains the bits of as many registers as
are live at that moment.

Because `MEASURE_ALL` writes register `k` into classical register `k`, and only
64 classical registers exist, implementations **MUST** reject `MEASURE_ALL` when
more than 64 registers are live. In ISA v1 at most 16 qubits can be live, so this
can never trigger with a legal program; the assembler nevertheless reports
`E0410` defensively.

### 12.5 Outcome bit string

After the shot ends (normally at `HALT` or abnormally on an error), the
classical register file is rendered as a bit string with the **highest
register first** (`r0` is the rightmost bit):

- the string has `max(1, declared_classical_registers)` characters;
- character `k` is `'1'` or `'0'` according to `rk`;
- human-readable summaries additionally restrict the display to the first 16
  registers (`CLASSICAL_RESULT_BITS`), while the full 64-bit content remains
  available through the library API.

## 13. Semantics: `BARRIER`

`BARRIER` is a scheduling fence. It has **no effect on the state vector**:
`BARRIER` followed by anything is observationally identical to executing
nothing. It **MUST** nevertheless be:

- verified like any other instruction (reserved bytes zero, operands in range);
- executed (the program counter advances past it);
- recorded in the execution trace with status `ok`.

In the assembly language, `BARRIER` **MAY** be written with zero or more quantum
registers (`BARRIER`, `BARRIER q0, q1, q2`). The registers are documentation
only: the instruction still encodes no operands and the executor still ignores
them. They MUST be valid live registers at the assembler level.

## 14. Qubit ordering

The state vector is stored in **little-endian** order:

> `amps[i]` is the amplitude of the computational basis state whose qubit `q_b`
> has value `bit b of i`. **`q0` is the least significant bit.**

Equivalently, for basis state `|b_{n−1} … b₁ b₀⟩` the index is `Σ b_k · 2^k`.

Consequences (normative):

- `X q0` on a two-qubit |00⟩ produces index `1`, not `2`.
- `X q1` produces index `2`.
- Basis states are **displayed** most-significant-first (`format_basis`), so
  `q_{n−1}` is the leftmost digit. With `n = 2`, `|q1 q0⟩ = |11⟩` is displayed as
  `11`, `X q0` displays as `01`.
- The outcome bit string of §12.5 is ordered by *classical register index*
  (numerical), which is a separate ordering from the basis-state display order.

Implementations **MUST NOT** use big-endian storage; doing so silently permutes
every multi-qubit result.

## 15. Numerical contract

- Amplitudes are IEEE-754 binary64 pairs `(re, im)`. There is no extended
  precision path.
- Gate kernels are exact permutations plus exact phases where mathematically
  possible. `X`, `CNOT`, `SWAP`, `CCX` and `CSWAP` are implemented as pure index
  permutations and `Z` as an exact negation; `Y`, `H`, `S`, `T`, `SX` and their
  inverses are implemented with the standard `cos`/`sin`/`sqrt` expressions and
  carry the usual single-rounding error of binary64 arithmetic.
- After every gate the state's total probability is checked. If it deviates from
  1 by more than `NORM_TOLERANCE = 1e-9`, the state is renormalised.
- A NaN or infinite amplitude is a hard error (`NumericalFailure`); it is never
  tolerated or hidden.
- Measurement projection renormalises exactly in the mathematical sense; the
  implementation divides by `√p` in binary64.

## 16. Validation rules

A verifier **MUST** enforce all of the following before a program may execute.
The reference loader applies them in this order and rejects the file at the first
violation:

1. File size ≤ 4 MiB.
2. Magic is `QVMB`; header is at least 36 bytes.
3. Header CRC-32 matches bytes `0..32`.
4. Container format version is supported; ISA major matches and ISA minor is not
   greater than the loader's.
5. Reserved header fields are zero.
6. Instruction count, qubit count and section count are within limits.
7. Declared payload length equals the actual payload length.
8. Section table entries: reserved bytes zero, known section ids, no duplicates,
   no overlaps, all within the payload.
9. Per-section checksums for every section except `Code` (§`BYTECODE-SPEC`).
10. The `Code` section exists and decodes into whole instructions with known
    opcodes.
11. The decoded instruction count equals the declared instruction count.
12. Per instruction: unused operand slots are zero; quantum register operands
    are `< 32`; classical register operands are `< 64`; branch targets are
    `< instruction_count`.
13. At least one `HALT` exists.
14. The declared qubit count is `≤ 16` and is at least
    `max(peak QALLOC−QFREE balance, highest quantum register operand + 1)`.

The *assembler* performs a superset of these checks at the source level
(liveness, duplicate operands, name resolution, style warnings). See
`docs/ASSEMBLY-SPEC.md`.

Runtime checks (performed by the executor) that a static verifier cannot make:

- a quantum operand refers to an unbound register → `RegisterNotLive`;
- a branch or fall-through leaves the program → `ProgramCounterOutOfRange`;
- pool growth beyond 16 → qubit-budget error;
- the fuel limit is exceeded → `FuelExhausted`;
- a numerical error occurs → `NumericalFailure`.

## 17. Conformance

An implementation is **ISA-1 conformant** when:

- it accepts every program accepted by the reference verifier and rejects every
  program it rejects, with the same first-violation classification;
- for every program and every seed, it produces the same outcome counts as the
  reference implementation;
- it reproduces the identities of §10 and the state conventions of §14.

The reference test suite for conformance is the inline `#[cfg(test)]` modules of
`qvm-isa`, `qvm-bytecode` and `qvm-core` (see `cargo test`). Cross-platform
conformance of floating-point output was **not verified in this environment**;
the reproducibility claims of §12.1 are structural (same PRNG, same integer
seeding) rather than measured on multiple targets.

---

## Appendix A: gate matrices

All matrices act on `(|0⟩, |1⟩)` and are applied as `a' = M a`.

| Gate | Matrix |
|---|---|
| `I` | `[[1, 0], [0, 1]]` |
| `X` | `[[0, 1], [1, 0]]` |
| `Y` | `[[0, −i], [i, 0]]` |
| `Z` | `[[1, 0], [0, −1]]` |
| `H` | `1/√2 · [[1, 1], [1, −1]]` |
| `S` | `[[1, 0], [0, i]]` |
| `S†` (`SDG`) | `[[1, 0], [0, −i]]` |
| `T` | `[[1, 0], [0, e^{iπ/4}]]` |
| `T†` (`TDG`) | `[[1, 0], [0, e^{−iπ/4}]]` |
| `SX` | `½ · [[1+i, 1−i], [1−i, 1+i]]` |
| `SX†` (`SXDG`) | `½ · [[1−i, 1+i], [1+i, 1−i]]` |

Two-qubit and three-qubit gates are defined by their action on basis states
(§11) rather than by a full matrix, which is unambiguous and avoids phase
conventions.

## Appendix B: full opcode matrix

| Byte | Opcode | Class | q operands | c operands | address | Length |
|---|---|---|---|---|---|---|
| `0x00` | `NOP` | Control | 0 | 0 | no | 1 |
| `0x01` | `HALT` | Control | 0 | 0 | no | 1 |
| `0x02` | `JMP` | Control | 0 | 0 | yes | 3 |
| `0x03` | `JMP_IF` | Control | 0 | 1 | yes | 4 |
| `0x04` | `JMP_IFZ` | Control | 0 | 1 | yes | 4 |
| `0x05` | `JMP_IFNZ` | Control | 0 | 1 | yes | 4 |
| `0x06` | `JMP_IF_EQ` | Control | 0 | 2 | yes | 5 |
| `0x10` | `QALLOC` | Alloc | 1 | 0 | no | 2 |
| `0x11` | `QFREE` | Alloc | 1 | 0 | no | 2 |
| `0x12` | `QRESET` | Reset | 1 | 0 | no | 2 |
| `0x20` | `I` | Gate1 | 1 | 0 | no | 2 |
| `0x21` | `X` | Gate1 | 1 | 0 | no | 2 |
| `0x22` | `Y` | Gate1 | 1 | 0 | no | 2 |
| `0x23` | `Z` | Gate1 | 1 | 0 | no | 2 |
| `0x24` | `H` | Gate1 | 1 | 0 | no | 2 |
| `0x25` | `S` | Gate1 | 1 | 0 | no | 2 |
| `0x26` | `T` | Gate1 | 1 | 0 | no | 2 |
| `0x27` | `SX` | Gate1 | 1 | 0 | no | 2 |
| `0x28` | `SDG` | Gate1 | 1 | 0 | no | 2 |
| `0x29` | `TDG` | Gate1 | 1 | 0 | no | 2 |
| `0x2A` | `SXDG` | Gate1 | 1 | 0 | no | 2 |
| `0x30` | `CNOT` | Gate2 | 2 | 0 | no | 3 |
| `0x31` | `CZ` | Gate2 | 2 | 0 | no | 3 |
| `0x32` | `SWAP` | Gate2 | 2 | 0 | no | 3 |
| `0x33` | `CH` | Gate2 | 2 | 0 | no | 3 |
| `0x40` | `CCX` | Gate3 | 3 | 0 | no | 4 |
| `0x41` | `CSWAP` | Gate3 | 3 | 0 | no | 4 |
| `0x50` | `MEASURE` | Measure | 1 | 1 | no | 3 |
| `0x51` | `MEASURE_Q` | Measure | 1 | 0 | no | 2 |
| `0x52` | `MEASURE_ALL` | Measure | 0 | 0 | no | 1 |
| `0x53` | `RESET` | Reset | 1 | 0 | no | 2 |
| `0x60` | `BARRIER` | Barrier | 0 | 0 | no | 1 |
