//! Symbol table: labels, `.equ` constants and register aliases.
//!
//! Name resolution happens in two passes:
//!
//! 1. *collection* — every definition is recorded together with which kind it
//!    is, so duplicates are reported against their original definition;
//! 2. *resolution* — operand expressions are resolved lazily, which also lets
//!    forward references (jumping to a label defined later) work.

use std::collections::BTreeMap;

use crate::diagnostic::{Diagnostic, DiagnosticCode, Span};

/// What a symbol denotes.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SymbolKind {
    /// A `label:` — an instruction address.
    Label,
    /// An `.equ NAME = value` constant.
    Constant,
    /// An `alias NAME = qN` quantum register alias (also `.def`).
    QuantumAlias,
    /// A classical alias (`alias NAME = rN`).
    ClassicalAlias,
}

impl SymbolKind {
    /// Human readable name.
    #[must_use]
    pub const fn describe(self) -> &'static str {
        match self {
            Self::Label => "label",
            Self::Constant => "constant",
            Self::QuantumAlias => "quantum register alias",
            Self::ClassicalAlias => "classical register alias",
        }
    }
}

/// A resolved symbol value.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SymbolValue {
    /// An instruction address.
    Address(u32),
    /// An integer constant.
    Constant(u64),
    /// A quantum register index.
    Quantum(u8),
    /// A classical register index.
    Classical(u8),
}

/// A symbol definition.
#[derive(Debug, Clone)]
pub struct Symbol {
    /// The name as written.
    pub name: String,
    /// What it denotes.
    pub kind: SymbolKind,
    /// Its resolved value.
    pub value: SymbolValue,
    /// Where it was defined.
    pub span: Span,
}

/// The symbol table of one program.
#[derive(Debug, Clone, Default)]
pub struct Symbols {
    entries: BTreeMap<String, Symbol>,
    /// Names in definition order (for "defined here" style secondary spans).
    order: Vec<String>,
}

impl Symbols {
    /// Insert a symbol, reporting duplicates.
    ///
    /// Returns `true` when the symbol was inserted.
    pub fn define(&mut self, symbol: Symbol, diagnostics: &mut Vec<Diagnostic>) -> bool {
        if let Some(previous) = self.entries.get(&symbol.name) {
            let kind = if symbol.kind == SymbolKind::Label {
                DiagnosticCode::DuplicateLabel
            } else {
                DiagnosticCode::DuplicateSymbol
            };
            diagnostics.push(
                Diagnostic::new(
                    kind,
                    symbol.span,
                    format!("`{}` is already defined", symbol.name),
                )
                .with_secondary(previous.span, "previously defined here")
                .with_help("rename one of the definitions"),
            );
            return false;
        }
        self.order.push(symbol.name.clone());
        self.entries.insert(symbol.name.clone(), symbol);
        true
    }

    /// Look up a symbol.
    #[must_use]
    pub fn get(&self, name: &str) -> Option<&Symbol> {
        self.entries.get(name)
    }

    /// Number of symbols.
    #[must_use]
    pub fn len(&self) -> usize {
        self.entries.len()
    }

    /// `true` when the table is empty.
    #[must_use]
    pub fn is_empty(&self) -> bool {
        self.entries.is_empty()
    }

    /// Iterate over symbols in name order.
    pub fn iter(&self) -> impl Iterator<Item = (&String, &Symbol)> {
        self.entries.iter()
    }

    /// Iterate over the definition order.
    #[must_use]
    pub fn names_in_order(&self) -> &[String] {
        &self.order
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn sym(name: &str, kind: SymbolKind, value: SymbolValue, line: u32) -> Symbol {
        Symbol {
            name: name.into(),
            kind,
            value,
            span: Span::new(0, 0, line, 1),
        }
    }

    #[test]
    fn defines_and_finds() {
        let mut s = Symbols::default();
        let mut d = Vec::new();
        assert!(s.define(
            sym("a", SymbolKind::Label, SymbolValue::Address(3), 1),
            &mut d
        ));
        assert_eq!(s.get("a").unwrap().value, SymbolValue::Address(3));
        assert_eq!(s.len(), 1);
        assert_eq!(s.names_in_order(), &["a".to_string()]);
    }

    #[test]
    fn duplicate_definitions_are_reported() {
        let mut s = Symbols::default();
        let mut d = Vec::new();
        s.define(
            sym("a", SymbolKind::Label, SymbolValue::Address(3), 1),
            &mut d,
        );
        assert!(!s.define(
            sym("a", SymbolKind::Label, SymbolValue::Address(9), 5),
            &mut d
        ));
        assert_eq!(d.len(), 1);
        assert_eq!(d[0].code, DiagnosticCode::DuplicateLabel);
        assert!(d[0].secondary.is_some());
        assert_eq!(s.get("a").unwrap().value, SymbolValue::Address(3));
    }

    #[test]
    fn duplicate_constants_are_reported() {
        let mut s = Symbols::default();
        let mut d = Vec::new();
        s.define(
            sym("k", SymbolKind::Constant, SymbolValue::Constant(1), 1),
            &mut d,
        );
        s.define(
            sym("k", SymbolKind::Constant, SymbolValue::Constant(2), 2),
            &mut d,
        );
        assert_eq!(d[0].code, DiagnosticCode::DuplicateSymbol);
    }
}
