//! Textual rendering of instructions (disassembly / listing).

use crate::instruction::Instruction;
use crate::opcode::{OpCode, OperandLayout};

/// Format a quantum register operand: `q0`, `q1`, ...
#[must_use]
pub fn qreg(reg: u8) -> String {
    format!("q{reg}")
}

/// Format a classical register operand: `r0`, `r1`, ...
#[must_use]
pub fn creg(reg: u8) -> String {
    format!("r{reg}")
}

/// Render an instruction as one line of QVM-Lite assembly.
#[must_use]
pub fn format_instruction(instr: &Instruction) -> String {
    let layout = instr.op.operand_layout();
    let mut parts: Vec<String> = Vec::with_capacity(4);
    for &r in instr.quantum_operands() {
        parts.push(qreg(r));
    }
    for &r in instr.classical_operands() {
        parts.push(creg(r));
    }
    if layout.address {
        parts.push(format!("{}", instr.addr));
    }
    let mnemonic = instr.op.mnemonic();
    if parts.is_empty() {
        mnemonic.to_string()
    } else {
        format!("{mnemonic} {}", parts.join(", "))
    }
}

/// Render an instruction body as a numbered listing.
///
/// Each line is `NNNN  ADDR  TEXT` where `NNNN` is the index, `ADDR` the byte
/// offset inside the body. Used by `qvm inspect`.
#[must_use]
pub fn format_listing(body: &[u8]) -> String {
    use std::fmt::Write as _;
    let mut out = String::new();
    let mut offset = 0usize;
    let mut index = 0usize;
    while offset < body.len() {
        let Ok((instr, len)) = Instruction::decode(&body[offset..]) else {
            // Render the remainder as raw bytes.
            let _ = writeln!(out, "{index:4}  {offset:04X}  <invalid>");
            break;
        };
        let _ = writeln!(
            out,
            "{index:4}  {offset:04X}  {}",
            format_instruction(&instr)
        );
        offset += len;
        index += 1;
    }
    out
}

/// Describe the operand layout in human-readable form, e.g. `q, q`.
#[must_use]
pub fn layout_description(op: OpCode) -> String {
    let OperandLayout {
        quantum,
        classical,
        address,
    } = op.operand_layout();
    let mut parts: Vec<&str> = Vec::new();
    parts.extend(std::iter::repeat_n("q", usize::from(quantum)));
    parts.extend(std::iter::repeat_n("r", usize::from(classical)));
    if address {
        parts.push("addr");
    }
    if parts.is_empty() {
        "-".to_string()
    } else {
        parts.join(", ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn formats_operands_like_the_assembly_language() {
        assert_eq!(
            format_instruction(&Instruction::q2(OpCode::CNot, 0, 1)),
            "CNOT q0, q1"
        );
        assert_eq!(
            format_instruction(&Instruction::new(OpCode::JmpIf, &[], &[2], 10)),
            "JMP_IF r2, 10"
        );
        assert_eq!(
            format_instruction(&Instruction::new(OpCode::JmpIfEq, &[], &[1, 2], 10)),
            "JMP_IF_EQ r1, r2, 10"
        );
        assert_eq!(
            format_instruction(&Instruction::measure(3, 0)),
            "MEASURE q3, r0"
        );
    }

    #[test]
    fn layout_description_is_human_readable() {
        assert_eq!(layout_description(OpCode::Halt), "-");
        assert_eq!(layout_description(OpCode::CCX), "q, q, q");
        assert_eq!(layout_description(OpCode::JmpIfEq), "r, r, addr");
    }

    #[test]
    fn listing_numbers_instructions() {
        let mut body = Vec::new();
        Instruction::q1(OpCode::H, 0)
            .encode_into(&mut body)
            .unwrap();
        Instruction::none(OpCode::Halt)
            .encode_into(&mut body)
            .unwrap();
        let listing = format_listing(&body);
        assert!(listing.contains("H q0"));
        assert!(listing.contains("0002"));
    }
}
