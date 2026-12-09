//! Diagnostics: severity, stable codes, source spans and rendering.
//!
//! Every diagnostic has a *stable code* (`E0101` style) so documentation and
//! tests can refer to it, plus a human message, an optional note with a fix-it
//! hint and a source span that `render` turns into a caret snippet:
//!
//! ```text
//! bell.qvma:5:3: error[E0301]: register r2 is already allocated
//!   5 | QALLOC q0
//!     |   ^^
//!     = note: quantum registers can be allocated once per program; free it with QFREE first
//! ```

use std::fmt;
use std::fmt::Write as _;

/// Span of source text, in bytes, into the original source file.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Default, PartialOrd, Ord, Hash)]
pub struct Span {
    /// Byte offset of the first character.
    pub start: usize,
    /// Byte offset one past the last character.
    pub end: usize,
    /// 1-based line number of `start`.
    pub line: u32,
    /// 1-based column (in characters) of `start`.
    pub column: u32,
}

impl Span {
    /// A span covering nothing, used for whole-file diagnostics.
    #[must_use]
    pub const fn empty() -> Self {
        Self {
            start: 0,
            end: 0,
            line: 1,
            column: 1,
        }
    }

    /// A span from byte offsets and 1-based position information.
    #[must_use]
    pub const fn new(start: usize, end: usize, line: u32, column: u32) -> Self {
        Self {
            start,
            end,
            line,
            column,
        }
    }

    /// Number of bytes covered.
    #[must_use]
    pub const fn len(&self) -> usize {
        self.end.saturating_sub(self.start)
    }

    /// `true` when the span covers no bytes.
    #[must_use]
    pub const fn is_empty(&self) -> bool {
        self.len() == 0
    }

    /// Merge two spans into one covering both.
    #[must_use]
    pub fn join(self, other: Self) -> Self {
        if self.is_empty() {
            return other;
        }
        if other.is_empty() {
            return self;
        }
        Self {
            start: self.start.min(other.start),
            end: self.end.max(other.end),
            line: if self.start <= other.start {
                self.line
            } else {
                other.line
            },
            column: if self.start <= other.start {
                self.column
            } else {
                other.column
            },
        }
    }
}

/// Severity of a diagnostic.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
pub enum Severity {
    /// The assembly failed; no program was produced.
    Error,
    /// Suspicious but legal assembly (e.g. `QFREE` of a register that is never
    /// used, dead code, redundant gate).
    Warning,
    /// Informational note attached to the report (never produced by parsing).
    Note,
}

impl Severity {
    /// Lower-case name used in rendered output.
    #[must_use]
    pub const fn as_str(self) -> &'static str {
        match self {
            Self::Error => "error",
            Self::Warning => "warning",
            Self::Note => "note",
        }
    }
}

impl fmt::Display for Severity {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// Stable diagnostic codes.
///
/// The numeric value is part of the public interface: tests, docs and CI assert
/// on it, and users may grep for it.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Hash)]
#[repr(u16)]
pub enum DiagnosticCode {
    // --- lexical (E01xx) -------------------------------------------------
    /// Character that cannot start any token.
    UnterminatedBlockComment = 100,
    /// A string literal was auto-formed but not closed (directive arguments).
    UnterminatedString = 101,
    /// Invalid escape sequence in a string literal.
    InvalidEscape = 102,
    /// Tab character used for indentation (ambiguous column reporting).
    TabIndentation = 103,

    // --- syntactic (E02xx) ----------------------------------------------
    /// The parser expected a specific token.
    ExpectedToken = 200,
    /// A label was expected but something else was found.
    ExpectedLabel = 201,
    /// Instruction has too few operands.
    TooFewOperands = 202,
    /// Instruction has too many operands.
    TooManyOperands = 203,
    /// Operand has the wrong kind (e.g. register where an address is expected).
    WrongOperandKind = 204,
    /// Register index is not a valid integer or is negative.
    BadRegisterIndex = 205,
    /// Immediate/address value is not a valid integer.
    BadInteger = 206,
    /// Alias definition without `=`.
    BadAlias = 207,
    /// Unknown directive.
    UnknownDirective = 208,
    /// A line that did not start with a known mnemonic or directive.
    UnknownMnemonic = 209,

    // --- name resolution (E03xx) ----------------------------------------
    /// Symbol used before definition or never defined.
    UndefinedSymbol = 300,
    /// Symbol defined twice.
    DuplicateSymbol = 301,
    /// Duplicate label.
    DuplicateLabel = 302,
    /// Register name is malformed (` q ` without digits, ` q32 ` out of range, ...).
    BadRegisterName = 303,
    /// A bare label used where an instruction is required (labels are not
    /// redefinable aliases; use `.equ`).
    LabelAsValue = 304,
    /// Circular alias definition.
    CircularAlias = 305,
    /// Symbol defined with `EQU` is re-assigned.
    ReassignedConstant = 306,

    // --- semantic (E04xx) ------------------------------------------------
    /// Use of a quantum register that is not allocated.
    UnallocatedRegister = 400,
    /// Use of a quantum register after `QFREE`.
    FreedRegister = 401,
    /// `QALLOC` of a register that is still live.
    RegisterAlreadyAllocated = 402,
    /// Use of a classical register outside the supported file.
    BadClassicalRegister = 403,
    /// A conditional jump tests a classical register that no `MEASURE` has
    /// written yet (it reads as 0). Warning: legal, but usually a bug.
    UninitializedClassicalRegister = 1108,
    /// Same register used twice in one gate's operand list.
    DuplicateOperand = 405,
    /// Jump target label resolves to an address that violates the ISA.
    BadJumpTarget = 406,
    /// Program never terminates (no reachable `HALT`).
    MissingHalt = 407,
    /// Too many qubits allocated for the current configuration.
    TooManyQubits = 408,
    /// Jump target out of the 16-bit address space / program too large.
    ProgramTooLarge = 409,
    /// `MEASURE_ALL` used when more than 16 qubits are live (only the first 16
    /// classical registers exist).
    MeasureAllOverflow = 410,

    // --- bytecode hand-off (E05xx) --------------------------------------
    /// An `.equ` value is not an integer.
    ConstantMustBeInteger = 307,
    /// The bytecode verifier rejected the lowered program (should be unreachable).
    InternalVerificationFailed = 500,

    // --- warnings (W01xx) ------------------------------------------------
    /// A register allocated but never used by any gate or measurement.
    UnusedQubit = 1100,
    /// Instructions that can never execute.
    UnreachableCode = 1101,
    /// Two identical single-qubit gates in a row (e.g. `H q0; H q0`).
    RedundantGate = 1102,
    /// An unconditional `NOP` chain that does nothing.
    NopPadding = 1103,
    /// `QFREE` followed by no further allocation.
    FreeNeverReallocated = 1104,
    /// Classical register written but never read.
    UnusedClassicalRegister = 1105,
    /// `MEASURE` with no observable effect on control flow (the outcome is never
    /// read by a conditional jump). Informational; useful for statistics-only
    /// programs.
    UnobservedMeasurement = 1106,
    /// Alias defined but never used.
    UnusedAlias = 1107,
}

impl DiagnosticCode {
    /// The stable code string, e.g. `E0100` or `W1100`.
    #[must_use]
    pub fn as_str(self) -> &'static str {
        match self {
            Self::UnusedQubit => "W1100",
            Self::UnreachableCode => "W1101",
            Self::RedundantGate => "W1102",
            Self::NopPadding => "W1103",
            Self::FreeNeverReallocated => "W1104",
            Self::UnusedClassicalRegister => "W1105",
            Self::UnobservedMeasurement => "W1106",
            Self::UnusedAlias => "W1107",
            Self::UnterminatedBlockComment => "E0100",
            Self::UnterminatedString => "E0101",
            Self::InvalidEscape => "E0102",
            Self::TabIndentation => "E0103",
            Self::ExpectedToken => "E0200",
            Self::ExpectedLabel => "E0201",
            Self::TooFewOperands => "E0202",
            Self::TooManyOperands => "E0203",
            Self::WrongOperandKind => "E0204",
            Self::BadRegisterIndex => "E0205",
            Self::BadInteger => "E0206",
            Self::BadAlias => "E0207",
            Self::UnknownDirective => "E0208",
            Self::UnknownMnemonic => "E0209",
            Self::UndefinedSymbol => "E0300",
            Self::DuplicateSymbol => "E0301",
            Self::DuplicateLabel => "E0302",
            Self::BadRegisterName => "E0303",
            Self::LabelAsValue => "E0304",
            Self::CircularAlias => "E0305",
            Self::ReassignedConstant => "E0306",
            Self::UnallocatedRegister => "E0400",
            Self::FreedRegister => "E0401",
            Self::RegisterAlreadyAllocated => "E0402",
            Self::BadClassicalRegister => "E0403",
            Self::UninitializedClassicalRegister => "W1108",
            Self::DuplicateOperand => "E0405",
            Self::BadJumpTarget => "E0406",
            Self::MissingHalt => "E0407",
            Self::TooManyQubits => "E0408",
            Self::ProgramTooLarge => "E0409",
            Self::MeasureAllOverflow => "E0410",
            Self::InternalVerificationFailed => "E0500",
            Self::ConstantMustBeInteger => "E0307",
        }
    }

    /// Default severity for the code.
    #[must_use]
    pub const fn severity(self) -> Severity {
        let raw = self as u16;
        if raw >= 1100 && raw < 1200 {
            Severity::Warning
        } else {
            Severity::Error
        }
    }

    /// One-line explanation, used by the documentation generator and tests.
    #[must_use]
    pub const fn explanation(self) -> &'static str {
        match self {
            Self::UnterminatedBlockComment => "a /* block comment is missing its */",
            Self::UnterminatedString => "a string literal is missing its closing quote",
            Self::InvalidEscape => "unknown escape sequence in a string literal",
            Self::TabIndentation => "tab characters are not allowed for indentation",
            Self::ExpectedToken => "the syntax does not match the assembly grammar",
            Self::ExpectedLabel => "a label name was expected here",
            Self::TooFewOperands => "the instruction needs more operands",
            Self::TooManyOperands => "the instruction takes no more operands",
            Self::WrongOperandKind => "the operand is not of the expected kind",
            Self::BadRegisterIndex => "register indices must be integers in range",
            Self::BadInteger => "expected a non-negative decimal integer",
            Self::BadAlias => "alias definitions use the form NAME = VALUE",
            Self::UnknownDirective => "unknown assembler directive",
            Self::UnknownMnemonic => "unknown instruction mnemonic",
            Self::UndefinedSymbol => "the symbol is not defined anywhere in the program",
            Self::DuplicateSymbol => "the symbol was already defined",
            Self::DuplicateLabel => "the label was already defined",
            Self::BadRegisterName => "register names are q0..q31 or r0..r31",
            Self::LabelAsValue => "labels are addresses; use .equ for values",
            Self::CircularAlias => "aliases must not form a cycle",
            Self::ReassignedConstant => "an .equ constant can only be defined once",
            Self::UnallocatedRegister => "the register must be allocated with QALLOC first",
            Self::FreedRegister => "the register was released with QFREE",
            Self::RegisterAlreadyAllocated => "the register is still live",
            Self::BadClassicalRegister => "classical registers are r0..r31",
            Self::UninitializedClassicalRegister => {
                "the classical register may be read before it is written"
            }
            Self::DuplicateOperand => "each operand of a gate must be a distinct register",
            Self::BadJumpTarget => "the jump target is outside the program",
            Self::MissingHalt => "every program must contain a HALT",
            Self::TooManyQubits => "the program allocates more qubits than allowed",
            Self::ProgramTooLarge => "the program is larger than the format allows",
            Self::MeasureAllOverflow => "MEASURE_ALL only covers the first 16 qubits",
            Self::InternalVerificationFailed => "internal consistency check failed",
            Self::ConstantMustBeInteger => ".equ values must be integers",
            Self::UnusedQubit => "the qubit is allocated but never operated on",
            Self::UnreachableCode => "the instruction can never be executed",
            Self::RedundantGate => "consecutive identical gates cancel or are redundant",
            Self::NopPadding => "NOP instructions have no effect",
            Self::FreeNeverReallocated => "QFREE returns the register slot to the pool",
            Self::UnusedClassicalRegister => "the classical register is written but never read",
            Self::UnobservedMeasurement => "the measurement result is fed to a jump later",
            Self::UnusedAlias => "the alias is defined but never used",
        }
    }
}

impl fmt::Display for DiagnosticCode {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(self.as_str())
    }
}

/// A single diagnostic.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Diagnostic {
    /// Stable code.
    pub code: DiagnosticCode,
    /// Severity (usually the code's default).
    pub severity: Severity,
    /// Human readable message.
    pub message: String,
    /// Primary source location.
    pub span: Span,
    /// Optional secondary location ("originally defined here").
    pub secondary: Option<(Span, String)>,
    /// Optional fix-it hint.
    pub help: Option<String>,
}

impl Diagnostic {
    /// Create an error with the code's default severity.
    #[must_use]
    pub fn new(code: DiagnosticCode, span: Span, message: impl Into<String>) -> Self {
        Self {
            code,
            severity: code.severity(),
            message: message.into(),
            span,
            secondary: None,
            help: None,
        }
    }

    /// Attach a help message.
    #[must_use]
    pub fn with_help(mut self, help: impl Into<String>) -> Self {
        self.help = Some(help.into());
        self
    }

    /// Attach a secondary span with a message.
    #[must_use]
    pub fn with_secondary(mut self, span: Span, message: impl Into<String>) -> Self {
        self.secondary = Some((span, message.into()));
        self
    }

    /// Render as a one-line header (`file:line:col: error[Ecode]: message`).
    #[must_use]
    pub fn header(&self, file: &str) -> String {
        format!(
            "{file}:{}:{}: {}[{}]: {}",
            self.span.line.max(1),
            self.span.column.max(1),
            self.severity,
            self.code,
            self.message
        )
    }

    /// Render a caret snippet against the original source.
    #[must_use]
    pub fn render(&self, file: &str, source: &str) -> String {
        let mut out = self.header(file);
        out.push('\n');
        out.push_str(&render_snippet(
            source,
            self.span,
            Some((self.severity, self.code)),
        ));
        if let Some((span, message)) = &self.secondary {
            let _ = writeln!(out, "{message}:");
            out.push_str(&render_snippet(source, *span, None));
        }
        if let Some(help) = &self.help {
            for line in help.lines() {
                out.push_str("  = help: ");
                out.push_str(line);
                out.push('\n');
            }
        }
        out
    }
}

impl fmt::Display for Diagnostic {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "{}:{}: {}[{}]: {}",
            self.span.line.max(1),
            self.span.column.max(1),
            self.severity,
            self.code,
            self.message
        )
    }
}

/// Render the source line containing `span` with a caret underline.
///
/// The marker length is the byte length of the span clamped to the line, or at
/// least one caret when the span is empty.
#[must_use]
pub fn render_snippet(
    source: &str,
    span: Span,
    label: Option<(Severity, DiagnosticCode)>,
) -> String {
    let mut out = String::new();
    let line_no = span.line.max(1) as usize;
    let line = source.lines().nth(line_no - 1).unwrap_or("");
    let width = line_no.to_string().len();
    let gutter = " ".repeat(width);
    let _ = writeln!(out, "{gutter} |");
    let _ = writeln!(out, "{line_no} | {line}");
    let chars_before = line
        .char_indices()
        .take_while(|(i, _)| *i < span.start.saturating_sub(line_start(source, line_no)))
        .count();
    let line_start_idx = line_start(source, line_no);
    let span_in_line_end = span.end.saturating_sub(line_start_idx).min(line.len());
    let start_in_line = span.start.saturating_sub(line_start_idx).min(line.len());
    let covered = line
        .get(start_in_line..span_in_line_end)
        .map_or(0, |s| s.chars().count());
    let carets = covered.max(1);
    let padding = " ".repeat(chars_before);
    let underline = "^".repeat(carets);
    let suffix = match label {
        Some((severity, code)) => format!(" {severity}[{code}]"),
        None => " note".to_string(),
    };
    let _ = writeln!(out, "{gutter} | {padding}{underline}{suffix}");
    out
}

fn line_start(source: &str, line_no: usize) -> usize {
    if line_no <= 1 {
        return 0;
    }
    let mut seen = 1usize;
    for (i, b) in source.bytes().enumerate() {
        if b == b'\n' {
            seen += 1;
            if seen == line_no {
                return i + 1;
            }
        }
    }
    source.len()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn codes_are_stable() {
        assert_eq!(DiagnosticCode::UnallocatedRegister.as_str(), "E0400");
        assert_eq!(DiagnosticCode::UnusedQubit.as_str(), "W1100");
        assert_eq!(
            DiagnosticCode::UnallocatedRegister.severity(),
            Severity::Error
        );
        assert_eq!(DiagnosticCode::UnusedQubit.severity(), Severity::Warning);
    }

    #[test]
    fn snippet_points_at_the_span() {
        let src = "QALLOC q0\nH q1\nHALT\n";
        let span = Span::new(11, 13, 2, 3);
        let rendered = render_snippet(
            src,
            span,
            Some((Severity::Error, DiagnosticCode::UnallocatedRegister)),
        );
        let lines: Vec<&str> = rendered.lines().collect();
        assert_eq!(lines[1], "2 | H q1");
        assert!(lines[2].contains("^^"), "{rendered}");
        assert!(lines[2].contains("E0400"), "{rendered}");
        assert!(lines[2].find("^^").unwrap() > lines[2].find('|').unwrap());
    }

    #[test]
    fn span_join_and_len() {
        let a = Span::new(5, 7, 1, 6);
        let b = Span::new(9, 12, 1, 10);
        let j = a.join(b);
        assert_eq!(j.start, 5);
        assert_eq!(j.end, 12);
        assert_eq!(j.len(), 7);
        assert!(Span::empty().is_empty());
    }

    #[test]
    fn header_format() {
        let d = Diagnostic::new(
            DiagnosticCode::MissingHalt,
            Span::new(0, 0, 3, 1),
            "no HALT",
        );
        assert_eq!(d.header("a.qvma"), "a.qvma:3:1: error[E0407]: no HALT");
    }
}
