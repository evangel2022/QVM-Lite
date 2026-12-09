//! Lexer for QVM-Lite assembly.
//!
//! One physical line is lexed into a [`LineTokens`]. The lexer handles:
//!
//! * `#`, `//` and `;` line comments,
//! * `/* ... */` block comments (may span lines),
//! * `.directive` keywords, mnemonics and `LABEL:` definitions,
//! * register tokens (`q12`, `r3`), identifiers, decimal integers, `+`/`-` signs,
//! * punctuation `, : =`,
//! * quoted strings for directives such as `.source "file.qvma"`.
//!
//! Lexing never panics and never aborts on the first error: an invalid
//! character becomes a [`TokenKind::Invalid`] token plus a diagnostic.

use crate::diagnostic::{Diagnostic, DiagnosticCode, Span};

/// A token kind.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum TokenKind {
    /// A mnemonic such as `H`, `CNOT`, `QALLOC` (always upper-case).
    Mnemonic(String),
    /// A directive such as `.equ`, `.source` (stored lower-case, without the dot).
    Directive(String),
    /// A label definition (`loop:`), stored without the colon.
    LabelDef(String),
    /// A bare identifier (may be a label reference or an alias name).
    Ident(String),
    /// A quantum register `qN`.
    QuantumReg(u32),
    /// A classical register `rN`.
    ClassicalReg(u32),
    /// A decimal integer literal.
    Integer(u64),
    /// A decimal integer literal that does not fit in `u64`.
    IntegerOverflow(String),
    /// A quoted string literal (without quotes, escapes resolved).
    Str(String),
    /// `,`
    Comma,
    /// `:`
    Colon,
    /// `=`
    Equals,
    /// `+`
    Plus,
    /// `-`
    Minus,
    /// A character sequence that cannot be lexed.
    Invalid(String),
}

impl TokenKind {
    /// Human readable name used in "expected X, found Y" messages.
    #[must_use]
    pub fn describe(&self) -> String {
        match self {
            Self::Mnemonic(s) => format!("instruction `{s}`"),
            Self::Directive(s) => format!("directive `.{s}`"),
            Self::LabelDef(s) => format!("label `{s}`"),
            Self::Ident(s) => format!("identifier `{s}`"),
            Self::QuantumReg(i) => format!("quantum register `q{i}`"),
            Self::ClassicalReg(i) => format!("classical register `r{i}`"),
            Self::Integer(i) => format!("integer `{i}`"),
            Self::IntegerOverflow(s) => format!("integer `{s}`"),
            Self::Str(s) => format!("string `\"{s}\"`"),
            Self::Comma => "`,`".into(),
            Self::Colon => "`:`".into(),
            Self::Equals => "`=`".into(),
            Self::Plus => "`+`".into(),
            Self::Minus => "`-`".into(),
            Self::Invalid(s) => format!("invalid token `{s}`"),
        }
    }
}

/// A token with its source span.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Token {
    /// The kind.
    pub kind: TokenKind,
    /// Where the token is in the file.
    pub span: Span,
}

/// All tokens of one physical source line.
#[derive(Debug, Clone, Default, PartialEq, Eq)]
pub struct LineTokens {
    /// 1-based line number.
    pub line: u32,
    /// Byte offset of the line start.
    pub offset: usize,
    /// The raw line text (without line terminator).
    pub text: String,
    /// Tokens on the line.
    pub tokens: Vec<Token>,
}

impl LineTokens {
    /// `true` when the line carries no tokens (blank / comment only).
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.tokens.is_empty()
    }
}

/// Result of lexing a file.
#[derive(Debug, Clone, Default)]
pub struct LexedFile {
    /// Every line, including blank and comment-only lines.
    pub lines: Vec<LineTokens>,
    /// Lexical diagnostics.
    pub diagnostics: Vec<Diagnostic>,
}

/// Check whether a word is an instruction mnemonic.
#[must_use]
pub fn is_mnemonic(word: &str) -> bool {
    qvm_isa::OpCode::from_mnemonic(word).is_some()
}

/// Lex an entire source file, line by line.
#[must_use]
pub fn lex(source: &str) -> LexedFile {
    let mut out = LexedFile::default();
    let mut in_block_comment = false;
    let mut block_start_line = 0u32;
    let mut line_no = 0u32;
    let mut offset = 0usize;
    for raw in source.split_inclusive('\n') {
        line_no += 1;
        let text = raw.trim_end_matches('\n').trim_end_matches('\r');
        let mut tokens = Vec::new();
        let mut diagnostics = Vec::new();
        lex_bytes(
            text,
            offset,
            line_no,
            &mut in_block_comment,
            &mut block_start_line,
            &mut tokens,
            &mut diagnostics,
        );
        out.diagnostics.append(&mut diagnostics);
        out.lines.push(LineTokens {
            line: line_no,
            offset,
            text: text.to_string(),
            tokens,
        });
        offset += raw.len();
    }
    if in_block_comment {
        out.diagnostics.push(
            Diagnostic::new(
                DiagnosticCode::UnterminatedBlockComment,
                Span::new(offset, offset, line_no.max(1), 1),
                format!("block comment opened on line {block_start_line} is never closed"),
            )
            .with_help("add `*/` to close the comment"),
        );
    }
    out
}

fn span_of(text: &str, base: usize, line: u32, start: usize, end: usize) -> Span {
    let column = 1 + text.get(..start).map_or(0, |s| s.chars().count());
    Span::new(
        base + start,
        base + end,
        line,
        u32::try_from(column).unwrap_or(u32::MAX),
    )
}

#[allow(clippy::too_many_arguments, clippy::too_many_lines)]
fn lex_bytes(
    text: &str,
    base: usize,
    line: u32,
    in_block_comment: &mut bool,
    block_start_line: &mut u32,
    tokens: &mut Vec<Token>,
    diagnostics: &mut Vec<Diagnostic>,
) {
    let bytes = text.as_bytes();
    let mut i = 0usize;
    while i < bytes.len() {
        if *in_block_comment {
            if bytes[i] == b'*' && i + 1 < bytes.len() && bytes[i + 1] == b'/' {
                *in_block_comment = false;
                i += 2;
            } else {
                i += 1;
            }
            continue;
        }
        let b = bytes[i];
        let ch = text[i..].chars().next().unwrap_or(' ');
        match b {
            b' ' | b'\t' | 0x0C => i += 1,
            b'#' | b';' => break,
            b'/' if i + 1 < bytes.len() && bytes[i + 1] == b'/' => break,
            b'/' if i + 1 < bytes.len() && bytes[i + 1] == b'*' => {
                *in_block_comment = true;
                *block_start_line = line;
                i += 2;
            }
            b',' | b':' | b'=' | b'+' | b'-' => {
                let kind = match b {
                    b',' => TokenKind::Comma,
                    b':' => TokenKind::Colon,
                    b'=' => TokenKind::Equals,
                    b'-' => TokenKind::Minus,
                    _ => TokenKind::Plus,
                };
                tokens.push(Token {
                    kind,
                    span: span_of(text, base, line, i, i + 1),
                });
                i += 1;
            }
            b'"' => {
                let start = i;
                i += 1;
                let mut value = String::new();
                let mut closed = false;
                let mut bad_escape = false;
                while i < bytes.len() {
                    let c = text[i..].chars().next().unwrap_or(' ');
                    if c == '"' {
                        closed = true;
                        i += 1;
                        break;
                    }
                    if c == '\\' {
                        i += 1;
                        match text.get(i..).and_then(|s| s.chars().next()) {
                            Some('n') => {
                                value.push('\n');
                                i += 1;
                            }
                            Some('t') => {
                                value.push('\t');
                                i += 1;
                            }
                            Some('\\') => {
                                value.push('\\');
                                i += 1;
                            }
                            Some('"') => {
                                value.push('"');
                                i += 1;
                            }
                            Some(other) => {
                                value.push('\\');
                                value.push(other);
                                i += other.len_utf8();
                                bad_escape = true;
                            }
                            None => break,
                        }
                        continue;
                    }
                    value.push(c);
                    i += c.len_utf8();
                }
                let span = span_of(text, base, line, start, i);
                if !closed {
                    diagnostics.push(Diagnostic::new(
                        DiagnosticCode::UnterminatedString,
                        span,
                        "unterminated string literal",
                    ));
                } else if bad_escape {
                    diagnostics.push(Diagnostic::new(
                        DiagnosticCode::InvalidEscape,
                        span,
                        "unknown escape sequence in string literal",
                    ));
                } else {
                    tokens.push(Token {
                        kind: TokenKind::Str(value),
                        span,
                    });
                }
            }
            b'.' => {
                let start = i;
                i += 1;
                let word_start = i;
                while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_') {
                    i += 1;
                }
                if word_start == i {
                    diagnostics.push(Diagnostic::new(
                        DiagnosticCode::UnknownDirective,
                        span_of(text, base, line, start, i),
                        "expected a directive name after `.`",
                    ));
                } else {
                    tokens.push(Token {
                        kind: TokenKind::Directive(text[word_start..i].to_ascii_lowercase()),
                        span: span_of(text, base, line, start, i),
                    });
                }
            }
            b'0'..=b'9' => {
                let start = i;
                while i < bytes.len() && bytes[i].is_ascii_digit() {
                    i += 1;
                }
                if i < bytes.len() && (bytes[i].is_ascii_alphabetic() || bytes[i] == b'_') {
                    while i < bytes.len() && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_')
                    {
                        i += 1;
                    }
                    let span = span_of(text, base, line, start, i);
                    diagnostics.push(
                        Diagnostic::new(
                            DiagnosticCode::BadInteger,
                            span,
                            format!("`{}` is not a valid number or register", &text[start..i]),
                        )
                        .with_help("registers are written `q0`..`q31` / `r0`..`r31`"),
                    );
                    tokens.push(Token {
                        kind: TokenKind::Invalid(text[start..i].to_string()),
                        span,
                    });
                    continue;
                }
                let digits = &text[start..i];
                let kind = match digits.parse::<u64>() {
                    Ok(v) => TokenKind::Integer(v),
                    Err(_) => TokenKind::IntegerOverflow(digits.to_string()),
                };
                tokens.push(Token {
                    kind,
                    span: span_of(text, base, line, start, i),
                });
            }
            b if b.is_ascii_alphabetic() || b == b'_' => {
                let start = i;
                while i < bytes.len()
                    && (bytes[i].is_ascii_alphanumeric() || bytes[i] == b'_' || bytes[i] == b'.')
                {
                    i += 1;
                }
                let word = &text[start..i];
                let span = span_of(text, base, line, start, i);
                // Mnemonics are matched first so that single-letter gates
                // (`I`, `X`, ...) are never mistaken for the register prefix `q`.
                if is_mnemonic(word) {
                    tokens.push(Token {
                        kind: TokenKind::Mnemonic(word.to_ascii_uppercase()),
                        span,
                    });
                    continue;
                }
                if i < bytes.len() && bytes[i] == b':' {
                    tokens.push(Token {
                        kind: TokenKind::LabelDef(word.to_string()),
                        span,
                    });
                    i += 1;
                    continue;
                }
                if let Some(reg) = parse_register(word, b'q') {
                    match reg {
                        Ok(v) => {
                            tokens.push(Token {
                                kind: TokenKind::QuantumReg(v),
                                span,
                            });
                            continue;
                        }
                        Err(overflow) => {
                            tokens.push(Token {
                                kind: TokenKind::IntegerOverflow(overflow),
                                span,
                            });
                            continue;
                        }
                    }
                }
                if let Some(reg) = parse_register(word, b'r') {
                    match reg {
                        Ok(v) => {
                            tokens.push(Token {
                                kind: TokenKind::ClassicalReg(v),
                                span,
                            });
                            continue;
                        }
                        Err(overflow) => {
                            tokens.push(Token {
                                kind: TokenKind::IntegerOverflow(overflow),
                                span,
                            });
                            continue;
                        }
                    }
                }
                // `q12x`, `r3x`, ... start like registers but are malformed.
                let first = word.as_bytes()[0];
                if first == b'q' || first == b'r' {
                    let kind_name = if first == b'q' {
                        "quantum"
                    } else {
                        "classical"
                    };
                    diagnostics.push(
                        Diagnostic::new(
                            DiagnosticCode::BadRegisterName,
                            span,
                            format!("`{word}` is not a valid {kind_name} register"),
                        )
                        .with_help(format!(
                            "{kind_name} registers are written with a letter and digits only"
                        )),
                    );
                    tokens.push(Token {
                        kind: TokenKind::Invalid(word.to_string()),
                        span,
                    });
                    continue;
                }
                tokens.push(Token {
                    kind: TokenKind::Ident(word.to_string()),
                    span,
                });
            }
            _ => {
                diagnostics.push(Diagnostic::new(
                    DiagnosticCode::UnknownMnemonic,
                    span_of(text, base, line, i, i + ch.len_utf8()),
                    format!("unexpected character `{ch}`"),
                ));
                tokens.push(Token {
                    kind: TokenKind::Invalid(ch.to_string()),
                    span: span_of(text, base, line, i, i + ch.len_utf8()),
                });
                i += ch.len_utf8();
            }
        }
    }
}

/// Parse `qNN` / `rNN` words. Returns `None` when `word` is not that register
/// class, `Some(Err(digits))` when the index overflows `u32`.
fn parse_register(word: &str, prefix: u8) -> Option<Result<u32, String>> {
    let bytes = word.as_bytes();
    if bytes.first() != Some(&prefix)
        && bytes
            .first()
            .is_none_or(|c| c.to_ascii_lowercase() != prefix)
    {
        return None;
    }
    let digits = &word[1..];
    if digits.is_empty() || !digits.bytes().all(|c| c.is_ascii_digit()) {
        return None;
    }
    Some(digits.parse::<u32>().map_err(|_| digits.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn kinds(src: &str) -> Vec<TokenKind> {
        lex(src)
            .lines
            .into_iter()
            .flat_map(|l| l.tokens)
            .map(|t| t.kind)
            .collect()
    }

    #[test]
    fn lexes_a_full_line() {
        let k = kinds("QALLOC q0   # comment");
        assert_eq!(
            k,
            vec![
                TokenKind::Mnemonic("QALLOC".into()),
                TokenKind::QuantumReg(0)
            ]
        );
    }

    #[test]
    fn lexes_labels_and_registers() {
        let k = kinds("loop: MEASURE q3, r1 // trailing");
        assert_eq!(
            k,
            vec![
                TokenKind::LabelDef("loop".into()),
                TokenKind::Mnemonic("MEASURE".into()),
                TokenKind::QuantumReg(3),
                TokenKind::Comma,
                TokenKind::ClassicalReg(1),
            ]
        );
    }

    #[test]
    fn block_comments_span_lines() {
        let k = kinds("H q0 /* start\n still comment\n end */ X q0");
        assert_eq!(
            k,
            vec![
                TokenKind::Mnemonic("H".into()),
                TokenKind::QuantumReg(0),
                TokenKind::Mnemonic("X".into()),
                TokenKind::QuantumReg(0)
            ]
        );
    }

    #[test]
    fn unterminated_block_comment_is_reported() {
        let lexed = lex("H q0\n/* oops\n");
        assert!(lexed
            .diagnostics
            .iter()
            .any(|d| d.code == DiagnosticCode::UnterminatedBlockComment));
    }

    #[test]
    fn directives_and_aliases() {
        let k = kinds(".equ N = 3\n.source \"a.qvma\"");
        assert_eq!(
            k,
            vec![
                TokenKind::Directive("equ".into()),
                TokenKind::Ident("N".into()),
                TokenKind::Equals,
                TokenKind::Integer(3),
                TokenKind::Directive("source".into()),
                TokenKind::Str("a.qvma".into()),
            ]
        );
    }

    #[test]
    fn spans_have_correct_columns() {
        let lexed = lex("CNOT q0, q1");
        let toks = &lexed.lines[0].tokens;
        assert_eq!(toks[0].span.column, 1);
        assert_eq!(toks[1].span.column, 6);
        assert_eq!(toks[2].span.column, 8);
        assert_eq!(toks[3].span.column, 10);
    }

    #[test]
    fn unicode_does_not_panic() {
        let lexed = lex("H q0 // 量子计算 ✓\nQALLOC q0");
        assert_eq!(lexed.lines.len(), 2);
    }

    #[test]
    fn bad_register_names_are_reported() {
        let lexed = lex("H qx");
        assert!(lexed
            .diagnostics
            .iter()
            .any(|d| d.code == DiagnosticCode::BadRegisterName));
        let lexed = lex("H q1x");
        assert!(lexed
            .diagnostics
            .iter()
            .any(|d| d.code == DiagnosticCode::BadRegisterName));
    }

    #[test]
    fn integer_overflow_is_kept_as_token() {
        let k = kinds("JMP 99999999999999999999999999");
        assert!(matches!(k[1], TokenKind::IntegerOverflow(_)));
    }

    #[test]
    fn plus_sign_is_lexed() {
        let k = kinds(".equ N = +3");
        assert_eq!(
            k,
            vec![
                TokenKind::Directive("equ".into()),
                TokenKind::Ident("N".into()),
                TokenKind::Equals,
                TokenKind::Plus,
                TokenKind::Integer(3),
            ]
        );
    }
}
