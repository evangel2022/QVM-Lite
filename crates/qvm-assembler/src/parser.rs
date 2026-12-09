//! Parser: turns lexed lines into an [`Ast`].
//!
//! The grammar is line oriented (one instruction or directive per line, with
//! any number of leading `LABEL:` definitions). See `docs/ASSEMBLY-SPEC.md`.
//!
//! Parsing is error tolerant: a malformed line produces a diagnostic and is
//! skipped, so the remaining lines are still analysed.

use std::collections::BTreeSet;

use qvm_isa::OpCode;

use crate::ast::{
    expr_from_token, operand_signature, Ast, DirectiveItem, Expr, ExprKind, InstructionItem, Item,
    OperandKind,
};
use crate::diagnostic::{Diagnostic, DiagnosticCode, Severity, Span};
use crate::lexer::{LexedFile, LineTokens, Token, TokenKind};

/// Directives understood by the assembler.
pub const DIRECTIVES: &[&str] = &[
    "source", "equ", "alias", "def", "qubits", "cregs", "name", "desc", "include",
];

/// Parse an already lexed file.
#[must_use]
pub fn parse(lexed: &LexedFile) -> (Ast, Vec<Diagnostic>) {
    let mut ast = Ast::default();
    let mut diagnostics = Vec::new();
    for line in &lexed.lines {
        parse_line(line, &mut ast, &mut diagnostics);
    }
    (ast, diagnostics)
}

fn parse_line(line: &LineTokens, ast: &mut Ast, diagnostics: &mut Vec<Diagnostic>) {
    let mut idx = 0usize;
    let toks = &line.tokens;
    if toks.is_empty() {
        return;
    }

    // Leading label definitions.
    while matches!(toks[idx].kind, TokenKind::LabelDef(_)) {
        let t = &toks[idx];
        if let TokenKind::LabelDef(name) = &t.kind {
            ast.items.push(Item::Label {
                name: name.clone(),
                span: t.span,
                name_span: t.span,
            });
        }
        idx += 1;
        if idx >= toks.len() {
            return;
        }
    }

    let head = &toks[idx];
    match &head.kind {
        TokenKind::Mnemonic(m) => parse_instruction(&toks[idx..], m, diagnostics, ast),
        TokenKind::Directive(d) => parse_directive(&toks[idx..], d, diagnostics, ast),
        TokenKind::Ident(name)
            if idx + 1 < toks.len() && toks[idx + 1].kind == TokenKind::Equals =>
        {
            // Tolerate `NAME = 3` with a helpful hint.
            diagnostics.push(
                Diagnostic::new(
                    DiagnosticCode::BadAlias,
                    head.span,
                    format!("`{name}` is followed by `=` but not by a directive"),
                )
                .with_help("use `.equ NAME = VALUE` for constants or `alias NAME = q0` for register aliases"),
            );
        }
        other => {
            let message = match other {
                TokenKind::Ident(word) => format!("unknown instruction `{word}`"),
                _ => format!(
                    "expected an instruction or directive, found {}",
                    other.describe()
                ),
            };
            diagnostics.push(
                Diagnostic::new(DiagnosticCode::UnknownMnemonic, head.span, message).with_help(
                    "instructions are upper-case, e.g. `H q0`; directives start with `.`",
                ),
            );
        }
    }
}

#[allow(clippy::too_many_lines)]
fn parse_instruction(
    toks: &[Token],
    mnemonic: &str,
    diagnostics: &mut Vec<Diagnostic>,
    ast: &mut Ast,
) {
    let head = &toks[0];
    let Some(op) = OpCode::from_mnemonic(mnemonic) else {
        diagnostics.push(Diagnostic::new(
            DiagnosticCode::UnknownMnemonic,
            head.span,
            format!("unknown instruction `{mnemonic}`"),
        ));
        return;
    };
    let rest = &toks[1..];
    let mut operands: Vec<Expr> = Vec::new();
    let mut i = 0usize;
    let mut bad = false;
    while i < rest.len() {
        let mut sign: Option<(bool, Span)> = None; // (is_minus, span)
        let mut t = &rest[i];
        if t.kind == TokenKind::Plus || t.kind == TokenKind::Minus {
            sign = Some((t.kind == TokenKind::Minus, t.span));
            i += 1;
            if i >= rest.len() {
                diagnostics.push(Diagnostic::new(
                    DiagnosticCode::BadInteger,
                    t.span,
                    "expected a number after the sign",
                ));
                bad = true;
                break;
            }
            t = &rest[i];
        }
        let expr = match (&t.kind, sign) {
            (TokenKind::Integer(v), Some((true, _))) => Expr {
                kind: ExprKind::RelativeBackward(*v),
                span: head.span.join(t.span),
                text_span: t.span,
            },
            (TokenKind::Integer(v), Some((false, _))) => Expr {
                kind: ExprKind::RelativeForward(*v),
                span: head.span.join(t.span),
                text_span: t.span,
            },
            (TokenKind::Integer(v), None) => Expr {
                kind: ExprKind::Integer(*v),
                span: t.span,
                text_span: t.span,
            },
            (TokenKind::IntegerOverflow(s), _) => {
                diagnostics.push(Diagnostic::new(
                    DiagnosticCode::BadInteger,
                    t.span,
                    format!("integer `{s}` is too large"),
                ));
                bad = true;
                i += 1;
                continue;
            }
            (TokenKind::QuantumReg(v), _) => Expr {
                kind: ExprKind::QuantumReg(*v),
                span: t.span,
                text_span: t.span,
            },
            (TokenKind::ClassicalReg(v), _) => Expr {
                kind: ExprKind::ClassicalReg(*v),
                span: t.span,
                text_span: t.span,
            },
            (TokenKind::Ident(name), None) => Expr {
                kind: ExprKind::Ident(name.clone()),
                span: t.span,
                text_span: t.span,
            },
            (kind, _) => {
                diagnostics.push(Diagnostic::new(
                    DiagnosticCode::WrongOperandKind,
                    t.span,
                    format!(
                        "expected a register, label or number, found {}",
                        kind.describe()
                    ),
                ));
                bad = true;
                i += 1;
                continue;
            }
        };
        operands.push(expr);
        i += 1;
        if i < rest.len() {
            if rest[i].kind == TokenKind::Comma {
                i += 1;
                if i >= rest.len() {
                    diagnostics.push(
                        Diagnostic::new(
                            DiagnosticCode::TooFewOperands,
                            rest[i - 1].span,
                            format!("trailing comma after the last {mnemonic} operand"),
                        )
                        .with_help("remove the trailing comma"),
                    );
                    bad = true;
                }
            } else {
                diagnostics.push(
                    Diagnostic::new(
                        DiagnosticCode::ExpectedToken,
                        rest[i].span,
                        format!(
                            "expected `,` between operands, found {}",
                            rest[i].kind.describe()
                        ),
                    )
                    .with_help("separate operands with commas: `CNOT q0, q1`"),
                );
                bad = true;
                // Resynchronise: skip until a comma.
                while i < rest.len() && rest[i].kind != TokenKind::Comma {
                    i += 1;
                }
                if i < rest.len() {
                    i += 1;
                }
            }
        }
    }

    // Arity / kind checking.
    if let Some(sig) = operand_signature(mnemonic) {
        if sig.variadic {
            for e in &operands {
                if !matches!(e.kind, ExprKind::QuantumReg(_) | ExprKind::Ident(_)) {
                    diagnostics.push(Diagnostic::new(
                        DiagnosticCode::WrongOperandKind,
                        e.text_span,
                        format!("{mnemonic} expects quantum registers, found an address/number"),
                    ));
                    bad = true;
                }
            }
        } else {
            if operands.len() < sig.kinds.len() {
                let (line, col) = (head.span.line, head.span.column);
                diagnostics.push(
                    Diagnostic::new(
                        DiagnosticCode::TooFewOperands,
                        head.span,
                        format!(
                            "{mnemonic} expects {} operand(s), found {}",
                            sig.kinds.len(),
                            operands.len()
                        ),
                    )
                    .with_help(usage_hint(&sig, mnemonic))
                    .with_secondary(
                        Span::new(head.span.start, head.span.end, line, col),
                        "instruction defined here",
                    ),
                );
                bad = true;
            }
            if operands.len() > sig.kinds.len() {
                let extra = &operands[sig.kinds.len()..];
                let span = extra
                    .iter()
                    .map(|e| e.span)
                    .reduce(Span::join)
                    .unwrap_or(head.span);
                diagnostics.push(
                    Diagnostic::new(
                        DiagnosticCode::TooManyOperands,
                        span,
                        format!(
                            "{mnemonic} expects {} operand(s), found {}",
                            sig.kinds.len(),
                            operands.len()
                        ),
                    )
                    .with_help(usage_hint(&sig, mnemonic)),
                );
                bad = true;
            }
            for (e, kind) in operands.iter().zip(sig.kinds.iter()) {
                let ok = {
                    // Identifiers are resolved later (alias or label); a
                    // relative target is only valid where an address is.
                    if matches!(e.kind, ExprKind::Ident(_)) {
                        true
                    } else if e.is_relative() {
                        *kind == OperandKind::Address
                    } else {
                        matches!(
                            (&e.kind, kind),
                            (ExprKind::QuantumReg(_), OperandKind::Quantum)
                                | (ExprKind::ClassicalReg(_), OperandKind::Classical)
                                | (
                                    ExprKind::Integer(_),
                                    OperandKind::Classical | OperandKind::Address
                                )
                        )
                    }
                };
                if !ok {
                    diagnostics.push(
                        Diagnostic::new(
                            DiagnosticCode::WrongOperandKind,
                            e.text_span,
                            format!(
                                "{mnemonic} operand should be a {}, found {}",
                                kind.describe(),
                                describe_expr(e)
                            ),
                        )
                        .with_help(usage_hint(&sig, mnemonic)),
                    );
                    bad = true;
                } else if matches!(kind, OperandKind::Address) && !e.is_relative() {
                    if let ExprKind::Integer(v) = e.kind {
                        if v > u64::from(u16::MAX) {
                            diagnostics.push(Diagnostic::new(
                                DiagnosticCode::BadJumpTarget,
                                e.text_span,
                                format!("jump target {v} exceeds the 16-bit address space"),
                            ));
                            bad = true;
                        }
                    }
                }
            }
        }
    }
    let _ = bad;
    ast.items.push(Item::Instruction(InstructionItem {
        mnemonic: mnemonic.to_string(),
        op,
        operands,
        span: head.span.join(toks.last().map_or(head.span, |t| t.span)),
    }));
}

fn describe_expr(e: &Expr) -> String {
    match &e.kind {
        ExprKind::QuantumReg(i) => format!("quantum register `q{i}`"),
        ExprKind::ClassicalReg(i) => format!("classical register `r{i}`"),
        ExprKind::Integer(v) => format!("integer `{v}`"),
        ExprKind::Ident(s) => format!("identifier `{s}`"),
        ExprKind::RelativeForward(v) => format!("relative target `+{v}`"),
        ExprKind::RelativeBackward(v) => format!("relative target `-{v}`"),
        ExprKind::Str(s) => format!("string `\"{s}\"`"),
    }
}

fn usage_hint(sig: &crate::ast::OperandSignature, mnemonic: &str) -> String {
    if sig.variadic {
        return format!("usage: `{mnemonic} q0, q1, ...` (zero or more quantum registers)");
    }
    let mut q_idx = 0usize;
    let mut c_idx = 0usize;
    let args: Vec<String> = sig
        .kinds
        .iter()
        .map(|k| match k {
            OperandKind::Quantum => {
                let s = format!("q{q_idx}");
                q_idx += 1;
                s
            }
            OperandKind::Classical => {
                let s = format!("r{c_idx}");
                c_idx += 1;
                s
            }
            OperandKind::Address => "label".to_string(),
        })
        .collect();
    format!("usage: `{mnemonic} {}`", args.join(", "))
}

#[allow(clippy::too_many_lines)]
fn parse_directive(toks: &[Token], name: &str, diagnostics: &mut Vec<Diagnostic>, ast: &mut Ast) {
    let head = &toks[0];
    let rest = &toks[1..];
    if !DIRECTIVES.contains(&name) {
        let suggestion = closest(name, DIRECTIVES.iter().copied());
        let mut d = Diagnostic::new(
            DiagnosticCode::UnknownDirective,
            head.span,
            format!("unknown directive `.{name}`"),
        );
        if let Some(s) = suggestion {
            d = d.with_help(format!("did you mean `.{s}`?"));
        }
        diagnostics.push(d);
        return;
    }
    let mut symbol: Option<(String, Span)> = None;
    let mut args: Vec<Expr> = Vec::new();
    match name {
        "equ" | "alias" | "def" => {
            if rest.is_empty() {
                diagnostics.push(Diagnostic::new(
                    DiagnosticCode::BadAlias,
                    head.span,
                    format!(".{name} needs a name"),
                ));
                return;
            }
            let name_tok = &rest[0];
            match &name_tok.kind {
                TokenKind::Ident(n) | TokenKind::LabelDef(n) | TokenKind::Mnemonic(n) => {
                    symbol = Some((n.clone(), name_tok.span));
                }
                other => {
                    diagnostics.push(Diagnostic::new(
                        DiagnosticCode::ExpectedLabel,
                        name_tok.span,
                        format!("expected a symbol name, found {}", other.describe()),
                    ));
                    return;
                }
            }
            if rest.len() < 2 || rest[1].kind != TokenKind::Equals {
                diagnostics.push(Diagnostic::new(
                    DiagnosticCode::BadAlias,
                    name_tok.span,
                    format!(".{name} expects `NAME = VALUE`"),
                ));
                return;
            }
            if rest.len() < 3 {
                diagnostics.push(Diagnostic::new(
                    DiagnosticCode::BadAlias,
                    name_tok.span,
                    format!(".{name} is missing its value"),
                ));
                return;
            }
            let mut i = 2usize;
            while i < rest.len() {
                let t = &rest[i];
                match &t.kind {
                    TokenKind::Minus => {
                        if i + 1 < rest.len() {
                            if let TokenKind::Integer(v) = rest[i + 1].kind {
                                args.push(Expr {
                                    kind: ExprKind::RelativeBackward(v),
                                    span: t.span.join(rest[i + 1].span),
                                    text_span: rest[i + 1].span,
                                });
                                i += 2;
                                continue;
                            }
                        }
                        diagnostics.push(Diagnostic::new(
                            DiagnosticCode::BadInteger,
                            t.span,
                            "unexpected `-`",
                        ));
                        i += 1;
                    }
                    TokenKind::Plus => {
                        if i + 1 < rest.len() {
                            if let TokenKind::Integer(v) = rest[i + 1].kind {
                                args.push(Expr {
                                    kind: ExprKind::RelativeForward(v),
                                    span: t.span.join(rest[i + 1].span),
                                    text_span: rest[i + 1].span,
                                });
                                i += 2;
                                continue;
                            }
                        }
                        diagnostics.push(Diagnostic::new(
                            DiagnosticCode::BadInteger,
                            t.span,
                            "unexpected `+`",
                        ));
                        i += 1;
                    }
                    kind => {
                        if let Some(e) = expr_from_token(kind, t.span) {
                            args.push(e);
                        } else if *kind != TokenKind::Comma {
                            diagnostics.push(Diagnostic::new(
                                DiagnosticCode::WrongOperandKind,
                                t.span,
                                format!("unexpected {} in directive value", kind.describe()),
                            ));
                        }
                        i += 1;
                    }
                }
            }
        }
        "qubits" | "cregs" => {
            if let Some(t) = rest.first() {
                if let Some(e) = expr_from_token(&t.kind, t.span) {
                    args.push(e);
                } else {
                    diagnostics.push(Diagnostic::new(
                        DiagnosticCode::WrongOperandKind,
                        t.span,
                        format!(".{name} expects an integer"),
                    ));
                }
                if rest.len() > 1 {
                    diagnostics.push(Diagnostic::new(
                        DiagnosticCode::TooManyOperands,
                        rest[1].span,
                        format!(".{name} takes exactly one integer"),
                    ));
                }
            } else {
                diagnostics.push(Diagnostic::new(
                    DiagnosticCode::TooFewOperands,
                    head.span,
                    format!(".{name} expects an integer"),
                ));
            }
        }
        "source" | "name" | "desc" | "include" => {
            for t in rest {
                if let Some(e) = expr_from_token(&t.kind, t.span) {
                    if !matches!(
                        e.kind,
                        ExprKind::Ident(_) | ExprKind::Str(_) | ExprKind::Integer(_)
                    ) {
                        diagnostics.push(Diagnostic::new(
                            DiagnosticCode::WrongOperandKind,
                            t.span,
                            format!(".{name} expects a string"),
                        ));
                        continue;
                    }
                    args.push(e);
                }
            }
            if args.is_empty() {
                diagnostics.push(Diagnostic::new(
                    DiagnosticCode::TooFewOperands,
                    head.span,
                    format!(".{name} expects a string argument"),
                ));
            }
        }
        _ => {}
    }
    ast.items.push(Item::Directive(DirectiveItem {
        name: name.to_string(),
        symbol,
        args,
        span: head.span.join(toks.last().map_or(head.span, |t| t.span)),
    }));
}

/// Find the closest word by simple edit distance; returns `Some` if close enough.
fn closest<'a>(word: &str, candidates: impl Iterator<Item = &'a str>) -> Option<&'a str> {
    let mut best: Option<(usize, &'a str)> = None;
    for c in candidates {
        let d = edit_distance(word, c);
        if best.is_none_or(|(bd, _)| d < bd) {
            best = Some((d, c));
        }
    }
    match best {
        Some((d, c)) if d <= 2 => Some(c),
        _ => None,
    }
}

/// Levenshtein distance, capped at `3` for speed (we only care about "close").
fn edit_distance(a: &str, b: &str) -> usize {
    let a: Vec<char> = a.chars().collect();
    let b: Vec<char> = b.chars().collect();
    if a.len().abs_diff(b.len()) > 3 {
        return 4;
    }
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0usize; b.len() + 1];
    for i in 1..=a.len() {
        cur[0] = i;
        for j in 1..=b.len() {
            let cost = usize::from(a[i - 1] != b[j - 1]);
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    prev[b.len()]
}

/// Suggest a mnemonic for an unknown instruction word.
#[must_use]
pub fn suggest_mnemonic(word: &str) -> Option<&'static str> {
    let upper = word.to_ascii_uppercase();
    let best = OpCode::ALL
        .iter()
        .map(|o| (edit_distance(&upper, o.mnemonic()), o.mnemonic()))
        .filter(|(d, _)| *d <= 2)
        .min_by_key(|(d, _)| *d);
    best.map(|(_, m)| m)
}

/// Collect every mnemonic and directive name (used by docs and the TUI help).
#[must_use]
pub fn vocabulary() -> BTreeSet<String> {
    let mut v: BTreeSet<String> = OpCode::ALL
        .iter()
        .map(|o| o.mnemonic().to_string())
        .collect();
    v.extend(DIRECTIVES.iter().map(|d| format!(".{d}")));
    v
}

/// Severity filter used by tests: does any diagnostic have `Error` severity?
#[must_use]
pub fn has_errors(diagnostics: &[Diagnostic]) -> bool {
    diagnostics.iter().any(|d| d.severity == Severity::Error)
}

/// Convenience: the first error's code, for compact test assertions.
#[must_use]
pub fn first_error_code(diagnostics: &[Diagnostic]) -> Option<DiagnosticCode> {
    diagnostics
        .iter()
        .find(|d| d.severity == Severity::Error)
        .map(|d| d.code)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::lexer::lex;

    fn parse_src(src: &str) -> (Ast, Vec<Diagnostic>) {
        parse(&lex(src))
    }

    #[test]
    fn parses_bell_program() {
        let src = "QALLOC q0\nQALLOC q1\nH q0\nCNOT q0, q1\nMEASURE q0, r0\nMEASURE q1, r1\nHALT\n";
        let (ast, diags) = parse_src(src);
        assert!(diags.is_empty(), "{diags:?}");
        assert_eq!(ast.items.len(), 7);
        match &ast.items[3] {
            Item::Instruction(i) => {
                assert_eq!(i.op, OpCode::CNot);
                assert_eq!(i.operands.len(), 2);
            }
            other => panic!("unexpected {other:?}"),
        }
    }

    #[test]
    fn parses_labels() {
        let (ast, diags) = parse_src("again: loop:\nJMP again\n");
        assert!(diags.is_empty(), "{diags:?}");
        assert!(matches!(&ast.items[0], Item::Label { name, .. } if name == "again"));
        assert!(matches!(&ast.items[1], Item::Label { name, .. } if name == "loop"));
    }

    #[test]
    fn reports_too_few_operands() {
        let (_, diags) = parse_src("CNOT q0\nHALT\n");
        assert_eq!(
            first_error_code(&diags),
            Some(DiagnosticCode::TooFewOperands)
        );
    }

    #[test]
    fn reports_too_many_operands() {
        let (_, diags) = parse_src("HALT q0\n");
        assert_eq!(
            first_error_code(&diags),
            Some(DiagnosticCode::TooManyOperands)
        );
    }

    #[test]
    fn reports_wrong_operand_kind() {
        let (_, diags) = parse_src("H r0\n");
        assert_eq!(
            first_error_code(&diags),
            Some(DiagnosticCode::WrongOperandKind)
        );
        let (_, diags) = parse_src("MEASURE q0, q1\n");
        assert_eq!(
            first_error_code(&diags),
            Some(DiagnosticCode::WrongOperandKind)
        );
    }

    #[test]
    fn reports_missing_comma() {
        let (_, diags) = parse_src("CNOT q0 q1\n");
        assert_eq!(
            first_error_code(&diags),
            Some(DiagnosticCode::ExpectedToken)
        );
    }

    #[test]
    fn reports_unknown_instruction() {
        let (_, diags) = parse_src("FOO q0\n");
        assert_eq!(
            first_error_code(&diags),
            Some(DiagnosticCode::UnknownMnemonic)
        );
    }

    #[test]
    fn parses_directives() {
        let (ast, diags) = parse_src(".equ N = 3\n.source \"a.qvma\"\n.alias A = q0\n");
        assert!(diags.is_empty(), "{diags:?}");
        assert!(matches!(&ast.items[0], Item::Directive(d) if d.name == "equ"));
        assert!(matches!(&ast.items[1], Item::Directive(d) if d.name == "source"));
        assert!(
            matches!(&ast.items[2], Item::Directive(d) if d.name == "alias"
            && d.symbol.as_ref().is_some_and(|(n, _)| n == "A"))
        );
    }

    #[test]
    fn relative_targets_parse() {
        let (ast, diags) = parse_src("loop: NOP\nJMP -2\nJMP +1\nHALT\n");
        assert!(diags.is_empty(), "{diags:?}");
        let exprs: Vec<&Expr> = ast
            .items
            .iter()
            .filter_map(|i| match i {
                Item::Instruction(x) => x.operands.first(),
                _ => None,
            })
            .collect();
        assert_eq!(exprs[0].kind, ExprKind::RelativeBackward(2));
        assert_eq!(exprs[1].kind, ExprKind::RelativeForward(1));
    }

    #[test]
    fn suggestion_for_typos() {
        assert_eq!(suggest_mnemonic("CNOTT"), Some("CNOT"));
        assert_eq!(suggest_mnemonic("HALT"), Some("HALT"));
        assert_eq!(suggest_mnemonic("ZZZZ"), None);
    }

    #[test]
    fn tolerant_of_by_default() {
        assert!(qvm_isa::OpCode::from_mnemonic("barrier").is_some());
    }
}
