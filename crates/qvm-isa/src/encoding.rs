//! Streaming decode helpers.

use crate::error::DecodeError;
use crate::instruction::Instruction;

/// One decoded instruction together with its position in the instruction body.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct DecodeStep {
    /// Byte offset of the opcode inside the instruction body.
    pub offset: usize,
    /// The decoded instruction.
    pub instruction: Instruction,
}

/// Decode a complete instruction body into a vector of instructions.
///
/// # Errors
///
/// Fails on unknown opcodes, truncated instructions and trailing bytes.
pub fn decode_body(body: &[u8]) -> Result<Vec<Instruction>, DecodeError> {
    let mut out = Vec::with_capacity(body.len() / 2);
    let mut offset = 0usize;
    while offset < body.len() {
        let (instruction, len) = Instruction::decode(&body[offset..]).map_err(|e| match e {
            DecodeError::UnexpectedEnd {
                needed, available, ..
            } => DecodeError::UnexpectedEnd {
                offset,
                needed,
                available,
            },
            other => other,
        })?;
        out.push(instruction);
        offset += len;
    }
    Ok(out)
}

/// Decode instructions one at a time, yielding `(offset, instruction)` pairs.
///
/// The returned offsets are absolute positions inside `body`, which lets
/// disassemblers and trace views correlate instructions with file offsets.
///
/// # Errors
///
/// Propagates decoding failures with absolute offsets.
pub fn decode_stream(body: &[u8]) -> Result<Vec<DecodeStep>, DecodeError> {
    let mut out = Vec::new();
    let mut offset = 0usize;
    while offset < body.len() {
        let (instruction, len) = Instruction::decode(&body[offset..]).map_err(|e| match e {
            DecodeError::UnexpectedEnd {
                needed, available, ..
            } => DecodeError::UnexpectedEnd {
                offset,
                needed,
                available,
            },
            other => other,
        })?;
        out.push(DecodeStep {
            offset,
            instruction,
        });
        offset += len;
    }
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::instruction::Instruction;
    use crate::opcode::OpCode;

    #[test]
    fn decode_body_multiple() {
        let mut body = Vec::new();
        Instruction::q1(OpCode::QAlloc, 0)
            .encode_into(&mut body)
            .unwrap();
        Instruction::q1(OpCode::H, 0)
            .encode_into(&mut body)
            .unwrap();
        Instruction::none(OpCode::Halt)
            .encode_into(&mut body)
            .unwrap();
        let decoded = decode_body(&body).unwrap();
        assert_eq!(decoded.len(), 3);
        assert_eq!(decoded[1].op, OpCode::H);
        let steps = decode_stream(&body).unwrap();
        assert_eq!(steps[0].offset, 0);
        assert_eq!(steps[1].offset, 2);
        assert_eq!(steps[2].offset, 4);
    }

    #[test]
    fn decode_body_rejects_unknown_opcode() {
        let err = decode_body(&[0xFF]).unwrap_err();
        assert_eq!(err, DecodeError::UnknownOpcode(0xFF));
    }

    #[test]
    fn decode_body_reports_absolute_offset() {
        // `HALT` (1 byte) followed by a truncated `H` (opcode only).
        let err = decode_body(&[OpCode::Halt.as_u8(), OpCode::H.as_u8()]).unwrap_err();
        match err {
            DecodeError::UnexpectedEnd {
                offset,
                needed,
                available,
            } => {
                assert_eq!(offset, 1);
                assert_eq!(needed, 2);
                assert_eq!(available, 1);
            }
            other => panic!("unexpected error {other}"),
        }
    }
}
