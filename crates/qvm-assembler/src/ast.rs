//! Abstract syntax tree of parsed QVM-Lite assembly.
//!
//! The AST is intentionally shallow: a program is a list of [`Item`]s, each
//! tagged with the source span it came from so later stages can produce precise
//! diagnostics.

use crate::diagnostic::Span;
use crate::lexer::TokenKind;

/// A whole parsed file.
#[derive(Debug, Clone, Default)]
pub struct Ast {
    /// Items in source order.
    pub items: Vec<Item>,
}

/// The kind of operand a mnemonic expects at a given position.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum OperandKind {
    /// A quantum register (`qN`, alias, or symbolic name).
    Quantum,
    /// A classical register (`rN`, alias, or symbolic name).
    Classical,
    /// A jump address (label reference, integer, or `+N`/`-N` relative to the PC
    /// of the *next* instruction).
    Address,
}

/// Expected operand signature of an instruction in the assembly language.
///
/// `MEASURE` is special: its first operand is quantum and its second classical.
/// `BARRIER` accepts *any* number of quantum registers (including zero).
#[must_use]
pub fn operand_signature(mnemonic: &str) -> Option<OperandSignature> {
    let op = qvm_isa::OpCode::from_mnemonic(mnemonic)?;
    let layout = op.operand_layout();
    let mut kinds = Vec::new();
    for _ in 0..layout.quantum {
        kinds.push(OperandKind::Quantum);
    }
    for _ in 0..layout.classical {
        kinds.push(OperandKind::Classical);
    }
    if layout.address {
        kinds.push(OperandKind::Address);
    }
    let variadic = matches!(op, qvm_isa::OpCode::Barrier);
    Some(OperandSignature {
        op,
        kinds,
        variadic,
    })
}

/// Signature of an instruction's operands.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct OperandSignature {
    /// The opcode.
    pub op: qvm_isa::OpCode,
    /// Fixed operand kinds, in order.
    pub kinds: Vec<OperandKind>,
    /// `true` when any number of quantum operands is accepted (`BARRIER`).
    pub variadic: bool,
}

/// One item in the AST.
#[derive(Debug, Clone)]
pub enum Item {
    /// A label definition (`loop:`).
    Label {
        /// Label name (as written).
        name: String,
        /// Span of the whole definition.
        span: Span,
        /// Span of the name itself.
        name_span: Span,
    },
    /// An instruction occurrence.
    Instruction(InstructionItem),
    /// A directive (may carry an optional name, as `alias NAME = reg` does).
    Directive(DirectiveItem),
}

/// An instruction with its unresolved operands.
#[derive(Debug, Clone)]
pub struct InstructionItem {
    /// Mnemonic, upper-case.
    pub mnemonic: String,
    /// The opcode.
    pub op: qvm_isa::OpCode,
    /// Operands.
    pub operands: Vec<Expr>,
    /// Span of the whole instruction.
    pub span: Span,
}

/// A directive with its arguments.
#[derive(Debug, Clone)]
pub struct DirectiveItem {
    /// Directive name (lower-case, without the dot).
    pub name: String,
    /// Optional symbolic name (for `alias`, `def`).
    pub symbol: Option<(String, Span)>,
    /// Arguments / value expression.
    pub args: Vec<Expr>,
    /// Span of the whole directive.
    pub span: Span,
}

/// An operand expression.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Expr {
    /// The expression kind.
    pub kind: ExprKind,
    /// Source span.
    pub span: Span,
    /// Span of the first character that carries source text (used for carets).
    pub text_span: Span,
}

/// Kinds of operand expressions.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ExprKind {
    /// A quantum register literal `q3`.
    QuantumReg(u32),
    /// A classical register literal `r3`.
    ClassicalReg(u32),
    /// An integer literal.
    Integer(u64),
    /// A bare identifier: alias, label reference or symbolic register.
    Ident(String),
    /// `+N` relative to the address of the next instruction.
    RelativeForward(u64),
    /// `-N` relative to the address of the next instruction.
    RelativeBackward(u64),
    /// A string literal (directive arguments only).
    Str(String),
}

impl Expr {
    /// `true` when the expression is a relative jump expression.
    #[must_use]
    pub fn is_relative(&self) -> bool {
        matches!(
            self.kind,
            ExprKind::RelativeForward(_) | ExprKind::RelativeBackward(_)
        )
    }
}

/// Convert a single token into an expression, if possible.
#[must_use]
pub fn expr_from_token(kind: &TokenKind, span: Span) -> Option<Expr> {
    let ek = match kind {
        TokenKind::QuantumReg(v) => ExprKind::QuantumReg(*v),
        TokenKind::ClassicalReg(v) => ExprKind::ClassicalReg(*v),
        TokenKind::Integer(v) => ExprKind::Integer(*v),
        TokenKind::Ident(name) => ExprKind::Ident(name.clone()),
        TokenKind::Str(s) => ExprKind::Str(s.clone()),
        _ => return None,
    };
    Some(Expr {
        kind: ek,
        span,
        text_span: span,
    })
}

impl OperandKind {
    /// Human readable name for diagnostics.
    #[must_use]
    pub fn describe(self) -> &'static str {
        match self {
            Self::Quantum => "quantum register",
            Self::Classical => "classical register",
            Self::Address => "jump target",
        }
    }
}
