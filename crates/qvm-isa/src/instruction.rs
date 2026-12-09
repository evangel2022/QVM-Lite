//! Decoded instruction records.
//!
//! [`Instruction`] is a *flat* record: the opcode plus three register bytes and
//! one optional address. Keeping it flat (rather than modelling one enum
//! variant per opcode) makes the bytecode codec trivially lossless and keeps
//! the VM's decode loop branch-predictable. The cost is that callers must use
//! the accessors or the [`Instruction::new`] constructor, which validate the
//! payload against [`OpCode::operand_layout`].

use std::fmt;

use crate::error::{DecodeError, EncodeError};
use crate::opcode::{OpCode, OperandLayout};

/// Operand slots of an [`Instruction`].
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub enum Operand {
    /// Quantum register slot `index` (0, 1 or 2).
    Quantum(usize),
    /// Classical register slot `index` (0 or 1).
    Classical(usize),
    /// The jump address operand.
    Address,
}

impl fmt::Display for Operand {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        match self {
            Self::Quantum(i) => write!(f, "q-arg {}", i + 1),
            Self::Classical(i) => write!(f, "c-arg {}", i + 1),
            Self::Address => f.write_str("address"),
        }
    }
}

/// A decoded QVM-Lite instruction.
///
/// The unused register slots are always `0` for well-formed instructions; the
/// codec and the verifier rely on [`Instruction::new`] to keep that invariant.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub struct Instruction {
    /// The opcode.
    pub op: OpCode,
    /// Quantum register operands (first `q_count` entries are meaningful).
    pub q: [u8; 3],
    /// Classical register operands (first `c_count` entries are meaningful).
    pub c: [u8; 2],
    /// Jump target, for branch instructions.
    pub addr: u16,
}

impl Instruction {
    /// Build an instruction, zero-filling unused operand slots.
    ///
    /// The number of meaningful `q` / `c` slots and the presence of an address
    /// are taken from [`OpCode::operand_layout`]; extra values passed in are
    /// ignored.
    #[must_use]
    pub fn new(op: OpCode, q: &[u8], c: &[u8], addr: u16) -> Self {
        let layout = op.operand_layout();
        let mut qa = [0u8; 3];
        for (dst, src) in qa.iter_mut().zip(q.iter().take(layout.quantum as usize)) {
            *dst = *src;
        }
        let mut ca = [0u8; 2];
        for (dst, src) in ca.iter_mut().zip(c.iter().take(layout.classical as usize)) {
            *dst = *src;
        }
        Self {
            op,
            q: qa,
            c: ca,
            addr: if layout.address { addr } else { 0 },
        }
    }

    /// An instruction with a single quantum-register operand.
    #[must_use]
    pub fn q1(op: OpCode, reg: u8) -> Self {
        Self::new(op, &[reg], &[], 0)
    }

    /// An instruction with two quantum-register operands.
    #[must_use]
    pub fn q2(op: OpCode, a: u8, b: u8) -> Self {
        Self::new(op, &[a, b], &[], 0)
    }

    /// An instruction with three quantum-register operands.
    #[must_use]
    pub fn q3(op: OpCode, a: u8, b: u8, c: u8) -> Self {
        Self::new(op, &[a, b, c], &[], 0)
    }

    /// An instruction with no operands.
    #[must_use]
    pub fn none(op: OpCode) -> Self {
        Self::new(op, &[], &[], 0)
    }

    /// `MEASURE qA, rB`.
    #[must_use]
    pub fn measure(q: u8, c: u8) -> Self {
        Self::new(OpCode::Measure, &[q], &[c], 0)
    }

    /// Operand layout of this instruction's opcode.
    #[must_use]
    pub fn layout(&self) -> OperandLayout {
        self.op.operand_layout()
    }

    /// Quantum register operands that are meaningful for this opcode.
    #[must_use]
    pub fn quantum_operands(&self) -> &[u8] {
        &self.q[..self.op.operand_layout().quantum as usize]
    }

    /// Classical register operands that are meaningful for this opcode.
    #[must_use]
    pub fn classical_operands(&self) -> &[u8] {
        &self.c[..self.op.operand_layout().classical as usize]
    }

    /// `true` when the operand slots hold non-zero data that the opcode does not use.
    ///
    /// The verifier rejects such instructions: reserved operand bytes MUST be
    /// zero so that a program has exactly one valid encoding.
    #[must_use]
    pub fn has_reserved_bits_set(&self) -> bool {
        let layout = self.op.operand_layout();
        let q_extra = self.q[layout.quantum as usize..].iter().any(|&b| b != 0);
        let c_extra = self.c[layout.classical as usize..].iter().any(|&b| b != 0);
        let addr_set = !layout.address && self.addr != 0;
        q_extra || c_extra || addr_set
    }

    /// Encoded length in bytes.
    #[must_use]
    pub fn encoded_len(&self) -> usize {
        self.op.encoded_len()
    }

    /// Encode this instruction (opcode byte + operands) into `out`.
    ///
    /// # Errors
    ///
    /// Returns [`EncodeError`] if any operand does not fit in its byte width
    /// (quantum register > 31, classical register > 31).
    pub fn encode_into(&self, out: &mut Vec<u8>) -> Result<(), EncodeError> {
        let layout = self.op.operand_layout();
        out.push(self.op.as_u8());
        for &r in self.operand_slice_q(layout.quantum as usize) {
            out.push(check_register(self.op, r)?);
        }
        for &r in self.operand_slice_c(layout.classical as usize) {
            out.push(check_register(self.op, r)?);
        }
        if layout.address {
            out.extend_from_slice(&self.addr.to_le_bytes());
        }
        Ok(())
    }

    /// Encode this instruction into a fresh vector.
    ///
    /// # Errors
    ///
    /// See [`Instruction::encode_into`].
    pub fn encode(&self) -> Result<Vec<u8>, EncodeError> {
        let mut out = Vec::with_capacity(self.encoded_len());
        self.encode_into(&mut out)?;
        Ok(out)
    }

    /// Encode a whole instruction stream that is already known to be valid.
    ///
    /// Invalid encodings are skipped (they can only come from hand-built
    /// instructions with out-of-range registers); the bytecode verifier rejects
    /// such programs before they reach this function.
    #[must_use]
    pub fn encode_all(instructions: &[Instruction]) -> Vec<u8> {
        let mut out = Vec::with_capacity(instructions.len() * 3);
        for instr in instructions {
            let _ = instr.encode_into(&mut out);
        }
        out
    }

    fn operand_slice_q(&self, n: usize) -> &[u8] {
        &self.q[..n]
    }

    fn operand_slice_c(&self, n: usize) -> &[u8] {
        &self.c[..n]
    }

    /// Decode one instruction starting at `body[0]`.
    ///
    /// Returns `(instruction, encoded_len)`.
    ///
    /// # Errors
    ///
    /// * [`DecodeError::UnexpectedEnd`] when the body ends before the
    ///   instruction's operand bytes are complete.
    /// * [`DecodeError::UnknownOpcode`] for undefined opcode bytes.
    pub fn decode(body: &[u8]) -> Result<(Self, usize), DecodeError> {
        let Some(&byte) = body.first() else {
            return Err(DecodeError::UnexpectedEnd {
                offset: 0,
                needed: 1,
                available: 0,
            });
        };
        let op = OpCode::from_u8(byte)?;
        let layout = op.operand_layout();
        let need = op.encoded_len();
        if body.len() < need {
            return Err(DecodeError::UnexpectedEnd {
                offset: 0,
                needed: need,
                available: body.len(),
            });
        }
        let mut cursor = 1;
        let mut q = [0u8; 3];
        for slot in q.iter_mut().take(layout.quantum as usize) {
            *slot = body[cursor];
            cursor += 1;
        }
        let mut c = [0u8; 2];
        for slot in c.iter_mut().take(layout.classical as usize) {
            *slot = body[cursor];
            cursor += 1;
        }
        let addr = if layout.address {
            let lo = body[cursor];
            let hi = body[cursor + 1];
            u16::from_le_bytes([lo, hi])
        } else {
            0
        };
        Ok((Self { op, q, c, addr }, need))
    }
}

fn check_register(op: OpCode, r: u8) -> Result<u8, EncodeError> {
    let limit = crate::limits::MAX_QUANTUM_REGISTERS.max(crate::limits::MAX_CLASSICAL_REGISTERS);
    if u16::from(r) >= limit {
        return Err(EncodeError::RegisterOutOfRange {
            op: op.mnemonic(),
            register: r,
        });
    }
    Ok(r)
}

/// `Display` renders the instruction as assembly text (without indentation).
impl fmt::Display for Instruction {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&crate::dis::format_instruction(self))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_zero_fills_reserved_slots() {
        let i = Instruction::new(OpCode::H, &[3, 99, 98], &[5], 77);
        assert_eq!(i.q, [3, 0, 0]);
        assert_eq!(i.c, [0, 0]);
        assert_eq!(i.addr, 0);
        assert!(!i.has_reserved_bits_set());
    }

    #[test]
    fn constructor_of_each_arity() {
        assert_eq!(Instruction::q1(OpCode::X, 1).quantum_operands(), &[1]);
        assert_eq!(
            Instruction::q2(OpCode::CNot, 1, 2).quantum_operands(),
            &[1, 2]
        );
        assert_eq!(
            Instruction::q3(OpCode::CCX, 1, 2, 3).quantum_operands(),
            &[1, 2, 3]
        );
        assert_eq!(Instruction::none(OpCode::Halt).quantum_operands(), []);
        assert_eq!(Instruction::measure(0, 1).classical_operands(), &[1]);
    }

    #[test]
    fn encode_decode_roundtrip() {
        let items = [
            Instruction::none(OpCode::Halt),
            Instruction::q1(OpCode::H, 0),
            Instruction::q2(OpCode::CNot, 3, 7),
            Instruction::q3(OpCode::CCX, 1, 2, 3),
            Instruction::measure(4, 2),
            Instruction::new(OpCode::Jmp, &[], &[], 0xBEEF),
            Instruction::new(OpCode::JmpIf, &[], &[1], 42),
            Instruction::new(OpCode::JmpIfEq, &[], &[1, 2], 7),
        ];
        for item in items {
            let bytes = item.encode().expect("encode");
            assert_eq!(bytes.len(), item.encoded_len());
            let (decoded, len) = Instruction::decode(&bytes).expect("decode");
            assert_eq!(decoded, item);
            assert_eq!(len, bytes.len());
        }
    }

    #[test]
    fn decode_of_truncated_instruction_fails() {
        let bytes = Instruction::q2(OpCode::CNot, 1, 2).encode().unwrap();
        for cut in 0..bytes.len() {
            let err = Instruction::decode(&bytes[..cut]);
            assert!(err.is_err(), "cut={cut}");
        }
    }

    #[test]
    fn reserved_bits_are_detected() {
        let mut i = Instruction::none(OpCode::Halt);
        i.q[0] = 1;
        assert!(i.has_reserved_bits_set());

        let mut j = Instruction::q1(OpCode::H, 1);
        j.addr = 9;
        assert!(j.has_reserved_bits_set());
    }

    #[test]
    fn display_matches_mnemonic() {
        assert_eq!(
            Instruction::q2(OpCode::CNot, 0, 1).to_string(),
            "CNOT q0, q1"
        );
        assert_eq!(Instruction::measure(0, 1).to_string(), "MEASURE q0, r1");
        assert_eq!(Instruction::none(OpCode::Halt).to_string(), "HALT");
    }
}
