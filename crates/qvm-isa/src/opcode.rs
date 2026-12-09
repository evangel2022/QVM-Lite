//! Opcode definitions for the QVM-Lite Quantum ISA.
//!
//! # Opcode map (ISA v1.0)
//!
//! | Range    | Class      | Opcodes |
//! |----------|------------|---------|
//! | `0x00`   | control    | `NOP`, `HALT`, `JMP`, `JMP_IF` |
//! | `0x01-0x03` | control | `JMP_IFZ`, `JMP_IFNZ`, `JMP_IF_EQ` |
//! | `0x10-0x12` | allocation | `QALLOC`, `QFREE`, `QRESET` |
//! | `0x20-0x2A` | quantum gate (1q) | `I X Y Z H S T SX SDG TDG` |
//! | `0x30-0x33` | quantum gate (2q) | `CNOT CZ SWAP CH` |
//! | `0x40-0x41` | quantum gate (3q) | `CCX CSWAP` |
//! | `0x50-0x53` | measurement | `MEASURE`, `MEASURE_Q`, `MEASURE_ALL`, `RESET` |
//! | `0x60`   | barrier    | `BARRIER` |
//!
//! Every other byte value is an unknown opcode: it must be rejected by the
//! verifier and never executed by the VM.
//!
//! # Semantics summary
//!
//! * Allocation opcodes manage the *dynamic qubit pool*. A `QALLOC` binds a
//!   fresh physical qubit (id = current pool size) to a quantum register 0..15
//!   for the duration of one shot. The pool grows or shrinks only at the end of
//!   a shot: if registers are freed mid-shot their qubits stay reserved (in the
//!   `|0>` state they collapsed to is *not* implied — see `ISA-SPEC.md`) so the
//!   qubit→register mapping never changes while the program runs.
//! * Gate opcodes are unitary operators applied to their operand registers.
//! * Measurement opcodes implement the Born rule and collapse.
//! * Control opcodes implement the program counter.
//! * `BARRIER` is a scheduling fence. In the V0.1.0 state-vector machine it is
//!   an execution marker (zero effect on state), but it is still executed,
//!   traced and validated.
//!
//! The full, normative description lives in `docs/ISA-SPEC.md`.

/// A QVM-Lite instruction class.
///
/// The class determines which validation rules apply to an instruction.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum InstructionClass {
    /// Allocation / deallocation of a quantum register.
    Alloc,
    /// A quantum gate acting on one register.
    Gate1,
    /// A quantum gate acting on two registers.
    Gate2,
    /// A quantum gate acting on three registers.
    Gate3,
    /// A measurement, which collapses state and writes a destination.
    Measure,
    /// A reset of a register back to `|0>`.
    Reset,
    /// A synchronisation fence.
    Barrier,
    /// A change of control flow or termination.
    Control,
}

impl InstructionClass {
    /// `true` when the opcode mutates or consumes the quantum state vector.
    #[must_use]
    pub const fn touches_quantum_state(self) -> bool {
        !matches!(self, Self::Control)
    }

    /// `true` when the opcode performs a measurement (writes a classical register).
    #[must_use]
    pub const fn is_measurement(self) -> bool {
        matches!(self, Self::Measure)
    }

    /// Stable lowercase name, used by specs and diagnostics.
    #[must_use]
    pub const fn name(self) -> &'static str {
        match self {
            Self::Alloc => "alloc",
            Self::Gate1 => "gate1",
            Self::Gate2 => "gate2",
            Self::Gate3 => "gate3",
            Self::Measure => "measure",
            Self::Reset => "reset",
            Self::Barrier => "barrier",
            Self::Control => "control",
        }
    }
}

/// The complete QVM-Lite V0.1.0 opcode set.
///
/// The discriminants are the on-disk bytecode values and are part of the
/// stable ISA contract: they MUST NOT be renumbered within ISA major version 1.
#[repr(u8)]
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, PartialOrd, Ord)]
pub enum OpCode {
    /// Do nothing. Used for alignment, patching and debugging.
    Nop = 0x00,
    /// Terminate the shot successfully.
    Halt = 0x01,
    /// Unconditional jump: `JMP <addr>`.
    Jmp = 0x02,
    /// Jump if `rA != 0`: `JMP_IF rA, <addr>`.
    JmpIf = 0x03,
    /// Jump if `rA == 0`: `JMP_IFZ rA, <addr>`.
    JmpIfZero = 0x04,
    /// Jump if `rA != 0`: `JMP_IFNZ rA, <addr>`.
    JmpIfNonZero = 0x05,
    /// Jump if `rA == rB`: `JMP_IF_EQ rA, rB, <addr>`.
    JmpIfEq = 0x06,

    /// Allocate a new qubit and bind it to quantum register `rA`.
    QAlloc = 0x10,
    /// Release quantum register `rA` back to the allocator.
    QFree = 0x11,
    /// Release quantum register `rA` and immediately allocate a fresh one for it.
    QReset = 0x12,

    /// Identity gate.
    I = 0x20,
    /// Pauli X (bit flip).
    X = 0x21,
    /// Pauli Y.
    Y = 0x22,
    /// Pauli Z (phase flip).
    Z = 0x23,
    /// Hadamard.
    H = 0x24,
    /// Phase gate `diag(1, i)`.
    S = 0x25,
    /// Pi/8 gate `diag(1, e^{i*pi/4})`.
    T = 0x26,
    /// Square-root-of-X gate `(1/2)[[1+i,1-i],[1-i,1+i]]`.
    SX = 0x27,
    /// Inverse phase gate `diag(1, -i)`.
    SDG = 0x28,
    /// Inverse pi/8 gate `diag(1, e^{-i*pi/4})`.
    TDG = 0x29,
    /// Square-root-of-X dagger.
    SXDG = 0x2A,

    /// Controlled-NOT: control `rA`, target `rB`.
    CNot = 0x30,
    /// Controlled-Z: control `rA`, target `rB`.
    CZ = 0x31,
    /// SWAP.
    Swap = 0x32,
    /// Controlled-Hadamard.
    CH = 0x33,

    /// Toffoli (CCX). Operands: control1 `rA`, control2 `rB`, target `rC`.
    CCX = 0x40,
    /// Fredkin (controlled-SWAP). Operands: control `rA`, targets `rB`, `rC`.
    CSwap = 0x41,

    /// Measure register `rA` into classical register `rB`, collapsing the state.
    Measure = 0x50,
    /// Measure register `rA` without storing the outcome.
    MeasureQ = 0x51,
    /// Measure every live register into the correspondingly-numbered classical
    /// register (register `k` writes classical register `k`).
    MeasureAll = 0x52,
    /// Project register `rA` to `|0>` (unitary-safe reset: measure then X if 1).
    Reset = 0x53,

    /// Synchronisation fence.
    Barrier = 0x60,
}

/// `JMP` carries an address; `NOP`, `HALT` and `BARRIER` do not.
const fn layout_address(op: OpCode) -> bool {
    matches!(op, OpCode::Jmp)
}

impl OpCode {
    /// All defined opcodes, in numeric order.
    pub const ALL: [OpCode; 32] = [
        Self::Nop,
        Self::Halt,
        Self::Jmp,
        Self::JmpIf,
        Self::JmpIfZero,
        Self::JmpIfNonZero,
        Self::JmpIfEq,
        Self::QAlloc,
        Self::QFree,
        Self::QReset,
        Self::I,
        Self::X,
        Self::Y,
        Self::Z,
        Self::H,
        Self::S,
        Self::T,
        Self::SX,
        Self::SDG,
        Self::TDG,
        Self::SXDG,
        Self::CNot,
        Self::CZ,
        Self::Swap,
        Self::CH,
        Self::CCX,
        Self::CSwap,
        Self::Measure,
        Self::MeasureQ,
        Self::MeasureAll,
        Self::Reset,
        Self::Barrier,
    ];

    /// Convert a raw opcode byte into an [`OpCode`], rejecting unknown values.
    ///
    /// # Errors
    ///
    /// Returns [`DecodeError::UnknownOpcode`](crate::DecodeError::UnknownOpcode)
    /// when `byte` is not a defined opcode in ISA v1.
    pub const fn from_u8(byte: u8) -> Result<Self, crate::DecodeError> {
        match byte {
            0x00 => Ok(Self::Nop),
            0x01 => Ok(Self::Halt),
            0x02 => Ok(Self::Jmp),
            0x03 => Ok(Self::JmpIf),
            0x04 => Ok(Self::JmpIfZero),
            0x05 => Ok(Self::JmpIfNonZero),
            0x06 => Ok(Self::JmpIfEq),
            0x10 => Ok(Self::QAlloc),
            0x11 => Ok(Self::QFree),
            0x12 => Ok(Self::QReset),
            0x20 => Ok(Self::I),
            0x21 => Ok(Self::X),
            0x22 => Ok(Self::Y),
            0x23 => Ok(Self::Z),
            0x24 => Ok(Self::H),
            0x25 => Ok(Self::S),
            0x26 => Ok(Self::T),
            0x27 => Ok(Self::SX),
            0x28 => Ok(Self::SDG),
            0x29 => Ok(Self::TDG),
            0x2A => Ok(Self::SXDG),
            0x30 => Ok(Self::CNot),
            0x31 => Ok(Self::CZ),
            0x32 => Ok(Self::Swap),
            0x33 => Ok(Self::CH),
            0x40 => Ok(Self::CCX),
            0x41 => Ok(Self::CSwap),
            0x50 => Ok(Self::Measure),
            0x51 => Ok(Self::MeasureQ),
            0x52 => Ok(Self::MeasureAll),
            0x53 => Ok(Self::Reset),
            0x60 => Ok(Self::Barrier),
            other => Err(crate::DecodeError::UnknownOpcode(other)),
        }
    }

    /// The raw opcode byte.
    #[must_use]
    pub const fn as_u8(self) -> u8 {
        self as u8
    }

    /// Instruction class, which decides the applicable validation rules.
    #[must_use]
    pub const fn class(self) -> InstructionClass {
        match self {
            Self::Nop
            | Self::Halt
            | Self::Jmp
            | Self::JmpIf
            | Self::JmpIfZero
            | Self::JmpIfNonZero
            | Self::JmpIfEq => InstructionClass::Control,
            Self::QAlloc | Self::QFree => InstructionClass::Alloc,
            Self::QReset | Self::Reset => InstructionClass::Reset,
            Self::I
            | Self::X
            | Self::Y
            | Self::Z
            | Self::H
            | Self::S
            | Self::T
            | Self::SX
            | Self::SDG
            | Self::TDG
            | Self::SXDG => InstructionClass::Gate1,
            Self::CNot | Self::CZ | Self::Swap | Self::CH => InstructionClass::Gate2,
            Self::CCX | Self::CSwap => InstructionClass::Gate3,
            Self::Measure | Self::MeasureQ | Self::MeasureAll => InstructionClass::Measure,
            Self::Barrier => InstructionClass::Barrier,
        }
    }

    /// Canonical mnemonic used by the assembler, disassembler and traces.
    #[must_use]
    pub const fn mnemonic(self) -> &'static str {
        match self {
            Self::Nop => "NOP",
            Self::Halt => "HALT",
            Self::Jmp => "JMP",
            Self::JmpIf => "JMP_IF",
            Self::JmpIfZero => "JMP_IFZ",
            Self::JmpIfNonZero => "JMP_IFNZ",
            Self::JmpIfEq => "JMP_IF_EQ",
            Self::QAlloc => "QALLOC",
            Self::QFree => "QFREE",
            Self::QReset => "QRESET",
            Self::I => "I",
            Self::X => "X",
            Self::Y => "Y",
            Self::Z => "Z",
            Self::H => "H",
            Self::S => "S",
            Self::T => "T",
            Self::SX => "SX",
            Self::SDG => "SDG",
            Self::TDG => "TDG",
            Self::SXDG => "SXDG",
            Self::CNot => "CNOT",
            Self::CZ => "CZ",
            Self::Swap => "SWAP",
            Self::CH => "CH",
            Self::CCX => "CCX",
            Self::CSwap => "CSWAP",
            Self::Measure => "MEASURE",
            Self::MeasureQ => "MEASURE_Q",
            Self::MeasureAll => "MEASURE_ALL",
            Self::Reset => "RESET",
            Self::Barrier => "BARRIER",
        }
    }

    /// Look up an opcode by mnemonic (case-insensitive).
    #[must_use]
    pub fn from_mnemonic(name: &str) -> Option<Self> {
        let upper = name.to_ascii_uppercase();
        Self::ALL
            .iter()
            .copied()
            .find(|op| op.mnemonic() == upper.as_str())
    }

    /// Operand layout of this opcode.
    ///
    /// * `quantum`: number of quantum-register operands,
    /// * `classical`: number of classical-register operands,
    /// * `address`: `true` when the instruction carries a absolute jump address.
    ///
    /// The operand byte width is `quantum + classical + 2 * address`. Addresses
    /// are `u16` little-endian; register operands are single bytes.
    #[must_use]
    pub const fn operand_layout(self) -> OperandLayout {
        match self {
            Self::Nop | Self::Halt | Self::Barrier | Self::Jmp => {
                OperandLayout::new(0, 0, layout_address(self))
            }
            Self::JmpIf | Self::JmpIfZero | Self::JmpIfNonZero => OperandLayout::new(0, 1, true),
            Self::JmpIfEq => OperandLayout::new(0, 2, true),
            Self::QAlloc | Self::QFree | Self::QReset | Self::Reset | Self::MeasureQ => {
                OperandLayout::new(1, 0, false)
            }
            Self::Measure => OperandLayout::new(1, 1, false),
            Self::MeasureAll => OperandLayout::new(0, 0, false),
            Self::I
            | Self::X
            | Self::Y
            | Self::Z
            | Self::H
            | Self::S
            | Self::T
            | Self::SX
            | Self::SDG
            | Self::TDG
            | Self::SXDG => OperandLayout::new(1, 0, false),
            Self::CNot | Self::CZ | Self::Swap | Self::CH => OperandLayout::new(2, 0, false),
            Self::CCX | Self::CSwap => OperandLayout::new(3, 0, false),
        }
    }

    /// Total encoded length in bytes (opcode byte + operand bytes).
    #[must_use]
    pub const fn encoded_len(self) -> usize {
        1 + self.operand_layout().byte_len()
    }

    /// `true` when the opcode is a unitary quantum gate.
    #[must_use]
    pub const fn is_gate(self) -> bool {
        matches!(
            self.class(),
            InstructionClass::Gate1 | InstructionClass::Gate2 | InstructionClass::Gate3
        )
    }

    /// `true` when the opcode can terminate a shot (`HALT` or `RET`-like end of program).
    #[must_use]
    pub const fn is_terminator(self) -> bool {
        matches!(self, Self::Halt)
    }

    /// `true` when the opcode is a branch (conditional or unconditional jump).
    #[must_use]
    pub const fn is_branch(self) -> bool {
        matches!(self, Self::Jmp)
            || matches!(
                self,
                Self::JmpIf | Self::JmpIfZero | Self::JmpIfNonZero | Self::JmpIfEq
            )
    }

    /// `true` when the opcode is a *conditional* branch that reads a classical
    /// register (`JMP_IF`, `JMP_IFZ`, `JMP_IFNZ`, `JMP_IF_EQ`).
    #[must_use]
    pub const fn is_conditional_branch(self) -> bool {
        matches!(
            self,
            Self::JmpIf | Self::JmpIfZero | Self::JmpIfNonZero | Self::JmpIfEq
        )
    }
}

/// Byte layout of an instruction's operands.
///
/// Operands are stored in the order: quantum registers, then classical
/// registers, then the jump address (if any).
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Default)]
pub struct OperandLayout {
    /// Number of quantum-register operand bytes.
    pub quantum: u8,
    /// Number of classical-register operand bytes.
    pub classical: u8,
    /// Whether a trailing `u16` address is present.
    pub address: bool,
}

impl OperandLayout {
    /// Construct a layout.
    #[must_use]
    pub const fn new(quantum: u8, classical: u8, address: bool) -> Self {
        Self {
            quantum,
            classical,
            address,
        }
    }

    /// Total number of operand bytes.
    #[must_use]
    pub const fn byte_len(self) -> usize {
        self.quantum as usize + self.classical as usize + if self.address { 2 } else { 0 }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn opcode_roundtrip_through_u8() {
        for op in OpCode::ALL {
            assert_eq!(OpCode::from_u8(op.as_u8()), Ok(op), "{}", op.mnemonic());
        }
    }

    #[test]
    fn all_opcodes_are_unique() {
        let mut bytes = std::collections::BTreeSet::new();
        let mut names = std::collections::BTreeSet::new();
        for op in OpCode::ALL {
            assert!(
                bytes.insert(op.as_u8()),
                "duplicate opcode byte {:#04X} for {}",
                op.as_u8(),
                op.mnemonic()
            );
            assert!(
                names.insert(op.mnemonic()),
                "duplicate mnemonic {}",
                op.mnemonic()
            );
        }
        assert_eq!(bytes.len(), OpCode::ALL.len());
    }

    #[test]
    fn unknown_opcodes_are_rejected() {
        for byte in 0u8..=255 {
            let known = OpCode::ALL.iter().any(|o| o.as_u8() == byte);
            assert_eq!(OpCode::from_u8(byte).is_ok(), known, "byte {byte:#04x}");
        }
    }

    #[test]
    fn mnemonic_roundtrip_is_case_insensitive() {
        for op in OpCode::ALL {
            assert_eq!(OpCode::from_mnemonic(op.mnemonic()), Some(op));
            assert_eq!(
                OpCode::from_mnemonic(&op.mnemonic().to_ascii_lowercase()),
                Some(op)
            );
        }
        assert_eq!(OpCode::from_mnemonic("NOT_AN_OP"), None);
    }

    #[test]
    fn instruction_lengths_match_layout() {
        assert_eq!(OpCode::Halt.encoded_len(), 1);
        assert_eq!(OpCode::H.encoded_len(), 2);
        assert_eq!(OpCode::CNot.encoded_len(), 3);
        assert_eq!(OpCode::CCX.encoded_len(), 4);
        assert_eq!(OpCode::Measure.encoded_len(), 3);
        assert_eq!(OpCode::Jmp.encoded_len(), 3);
        assert_eq!(OpCode::JmpIf.encoded_len(), 4);
        assert_eq!(OpCode::JmpIfEq.encoded_len(), 5);
    }
}
