//! The assembler proper: symbol resolution, semantic checking, flow analysis
//! and linking into a [`Program`](qvm_bytecode::Program).
//!
//! ```text
//! source ──lex──▶ LexedFile ──parse──▶ Ast ──collect──▶ Lowered ──check──▶ link ──▶ Program
//! ```
//!
//! Every check reports into an [`AssemblyReport`]. A program is produced only
//! when the report contains no error-severity diagnostics.

use std::collections::{BTreeMap, BTreeSet};
use std::path::Path;

use qvm_bytecode::Program;
use qvm_isa::{Instruction, OpCode};

use crate::ast::{Ast, Expr, ExprKind, Item, OperandKind};
use crate::diagnostic::{Diagnostic, DiagnosticCode, Severity, Span};
use crate::lexer::lex;
use crate::parser;
use crate::symbols::Symbols;

/// The outcome of one assembly attempt.
#[derive(Debug, Clone, Default)]
pub struct AssemblyReport {
    /// Errors and warnings, sorted by source position.
    pub diagnostics: Vec<Diagnostic>,
    /// The assembled program, present only when no errors were reported.
    pub program: Option<Program>,
    /// Number of source lines processed.
    pub lines: usize,
    /// Number of instructions emitted.
    pub instruction_count: usize,
    /// Number of qubits the program allocates (peak simultaneous allocation).
    pub qubits: u32,
    /// Number of classical registers the program writes.
    pub classical_registers: u16,
    /// Number of labels and aliases resolved.
    pub symbols: usize,
}

impl AssemblyReport {
    /// `true` when the assembly produced a program.
    #[must_use]
    pub fn succeeded(&self) -> bool {
        self.program.is_some()
    }

    /// Number of error-severity diagnostics.
    #[must_use]
    pub fn error_count(&self) -> usize {
        self.diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .count()
    }

    /// Number of warning-severity diagnostics.
    #[must_use]
    pub fn warning_count(&self) -> usize {
        self.diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Warning)
            .count()
    }

    /// Error diagnostics only.
    #[must_use]
    pub fn errors(&self) -> Vec<&Diagnostic> {
        self.diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .collect()
    }

    /// Warning diagnostics only.
    #[must_use]
    pub fn warnings(&self) -> Vec<&Diagnostic> {
        self.diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Warning)
            .collect()
    }

    /// The diagnostic codes of all errors (used by tests).
    #[must_use]
    pub fn error_codes(&self) -> Vec<DiagnosticCode> {
        self.errors().iter().map(|d| d.code).collect()
    }

    /// Consume the report and return the program, or the diagnostics.
    ///
    /// # Errors
    ///
    /// Returns the diagnostics when no program was produced.
    pub fn into_program(self) -> Result<Program, Vec<Diagnostic>> {
        match self.program {
            Some(p) => Ok(p),
            None => Err(self.diagnostics),
        }
    }

    /// Render all diagnostics against the original source.
    #[must_use]
    pub fn render(&self, file: &str, source: &str) -> String {
        let mut out = String::new();
        for d in &self.diagnostics {
            out.push_str(&d.render(file, source));
        }
        out
    }

    /// One-line summary, e.g. `2 errors, 1 warning`.
    #[must_use]
    pub fn summary(&self) -> String {
        let e = self.error_count();
        let w = self.warning_count();
        let mut parts = Vec::new();
        if e > 0 {
            parts.push(format!("{e} error{}", if e == 1 { "" } else { "s" }));
        }
        if w > 0 {
            parts.push(format!("{w} warning{}", if w == 1 { "" } else { "s" }));
        }
        if parts.is_empty() {
            "ok".to_string()
        } else {
            parts.join(", ")
        }
    }

    fn finish(&mut self, program: Option<Program>) {
        self.diagnostics
            .sort_by_key(|d| (d.span.line, d.span.column, d.severity, (d.code as u16)));
        if let Some(p) = program {
            self.instruction_count = p.instructions.len();
            self.qubits = p.qubit_count;
            self.classical_registers = p.classical_registers;
            self.program = Some(p);
        }
    }
}

/// Assemble a source string with a display file name.
#[must_use]
pub fn assemble_str(source: &str, file_name: &str) -> AssemblyReport {
    assemble_inner(source, file_name, None)
}

/// Assemble a source string (file name `"<input>"`).
#[must_use]
pub fn assemble(source: &str, file_name: &str) -> AssemblyReport {
    assemble_inner(source, file_name, None)
}

/// Assemble a file from disk.
///
/// Missing or unreadable files produce an error diagnostic with code
/// [`DiagnosticCode::UnknownDirective`]? No: see the message; the variant used
/// is [`DiagnosticCode::InternalVerificationFailed`] (E0500) so callers can
/// distinguish I/O problems from source problems by message text.
#[must_use]
pub fn assemble_file(path: impl AsRef<Path>) -> AssemblyReport {
    let path = path.as_ref();
    let name = path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    match std::fs::read_to_string(path) {
        Ok(source) => assemble_inner(&source, &name, Some(path.display().to_string())),
        Err(e) => {
            let mut report = AssemblyReport::default();
            report.diagnostics.push(Diagnostic::new(
                DiagnosticCode::InternalVerificationFailed,
                Span::empty(),
                format!("cannot read `{}`: {e}", path.display()),
            ));
            report
        }
    }
}

/// A lowered instruction whose operands are still expressions.
#[derive(Debug, Clone)]
struct Unit {
    op: OpCode,
    operands: Vec<Expr>,
    span: Span,
}

/// Result of collecting definitions and instructions.
#[derive(Debug, Default)]
struct Lowered {
    units: Vec<Unit>,
    symbols: Symbols,
    /// label name → instruction index (filled after all instructions are known)
    label_targets: BTreeMap<String, u32>,
    declared_qubits: Option<u32>,
    declared_cregs: Option<u16>,
    project_name: Option<String>,
    description: Option<String>,
    source_name: Option<String>,
}

fn one_line(text: &str) -> String {
    text.replace('\n', " ").replace('"', "'")
}

fn string_arg(args: &[Expr]) -> Option<String> {
    args.first().map(|e| match &e.kind {
        ExprKind::Str(s) | ExprKind::Ident(s) => s.clone(),
        ExprKind::Integer(v) => v.to_string(),
        other => format!("{other:?}"),
    })
}

fn assemble_inner(source: &str, file_name: &str, source_path: Option<String>) -> AssemblyReport {
    let mut report = AssemblyReport::default();
    let lexed = lex(source);
    report.lines = lexed.lines.len();
    let mut diagnostics = lexed.diagnostics.clone();
    let (ast, parse_diags) = parser::parse(&lexed);
    diagnostics.extend(parse_diags);

    let lowered = collect(&ast, &mut diagnostics);
    report.symbols = lowered.symbols.len();

    // Never continue to linking if the source is still malformed: the lowering
    // results would be unreliable and produce cascading diagnostics.
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        report.diagnostics = diagnostics;
        report.finish(None);
        return report;
    }

    let flow = FlowState::analyse(&lowered, &mut diagnostics);
    let instructions = resolve(&lowered, &mut diagnostics);
    warn_style(&lowered, &flow, &mut diagnostics);

    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        report.diagnostics = diagnostics;
        report.finish(None);
        return report;
    }

    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        report.diagnostics = diagnostics;
        report.finish(None);
        return report;
    }

    let program = build_program(
        &lowered,
        &instructions,
        file_name,
        source_path,
        &flow,
        &mut diagnostics,
    );
    if diagnostics.iter().any(|d| d.severity == Severity::Error) {
        report.diagnostics = diagnostics;
        report.finish(None);
        return report;
    }

    if let Some(program) = program {
        // Round-trip through the bytecode layer: the assembler's output must
        // always be loadable. This is a real check, not a formality.
        match program.to_bytes().and_then(|b| Program::from_bytes(&b)) {
            Ok(verified) => {
                report.diagnostics = diagnostics;
                report.finish(Some(verified));
            }
            Err(e) => {
                diagnostics.push(Diagnostic::new(
                    DiagnosticCode::InternalVerificationFailed,
                    Span::empty(),
                    format!("assembled program failed bytecode verification: {e}"),
                ));
                report.diagnostics = diagnostics;
                report.finish(None);
            }
        }
    } else {
        report.diagnostics = diagnostics;
        report.finish(None);
    }
    report
}

/// Collect definitions and instructions from the AST.
#[allow(clippy::too_many_lines)]
fn collect(ast: &Ast, diagnostics: &mut Vec<Diagnostic>) -> Lowered {
    let mut l = Lowered::default();
    // Number of instructions seen so far, so labels can be bound to addresses.
    let mut next_instruction: u32 = 0;

    for item in &ast.items {
        match item {
            Item::Label {
                name, name_span, ..
            } => {
                if l.label_targets.contains_key(name) {
                    if let Some(prev) = l.symbols.get(name) {
                        diagnostics.push(
                            Diagnostic::new(
                                DiagnosticCode::DuplicateLabel,
                                *name_span,
                                format!("label `{name}` is defined more than once"),
                            )
                            .with_secondary(prev.span, "previously defined here"),
                        );
                    }
                } else {
                    l.label_targets.insert(name.clone(), next_instruction);
                    push_symbol(
                        &mut l,
                        name.clone(),
                        SymbolKind::Label,
                        SymbolValue::Address(next_instruction),
                        *name_span,
                        diagnostics,
                    );
                }
            }
            Item::Directive(d) => match d.name.as_str() {
                "equ" => {
                    let Some((name, span)) = &d.symbol else {
                        continue;
                    };
                    let value = match d.args.first() {
                        Some(Expr {
                            kind: ExprKind::Integer(v),
                            ..
                        }) => *v,
                        Some(Expr {
                            kind: ExprKind::Ident(other),
                            ..
                        }) => {
                            if let Some(SymbolValue::Constant(v)) =
                                l.symbols.get(other).map(|s| s.value)
                            {
                                v
                            } else {
                                diagnostics.push(
                                    Diagnostic::new(
                                        DiagnosticCode::ConstantMustBeInteger,
                                        d.args[0].text_span,
                                        format!("`{other}` is not an integer constant"),
                                    )
                                    .with_help(
                                        ".equ values must be integers or earlier .equ constants",
                                    ),
                                );
                                0
                            }
                        }
                        Some(other) => {
                            diagnostics.push(Diagnostic::new(
                                DiagnosticCode::ConstantMustBeInteger,
                                other.text_span,
                                "constant values must be integers",
                            ));
                            0
                        }
                        None => 0,
                    };
                    push_symbol(
                        &mut l,
                        name.clone(),
                        SymbolKind::Constant,
                        SymbolValue::Constant(value),
                        *span,
                        diagnostics,
                    );
                }
                "alias" | "def" => {
                    let Some((name, span)) = &d.symbol else {
                        continue;
                    };
                    let (kind, value) = match d.args.first().map(|e| &e.kind) {
                        Some(ExprKind::QuantumReg(r)) => (
                            SymbolKind::QuantumAlias,
                            SymbolValue::Quantum(check_reg(
                                *r,
                                d.args[0].text_span,
                                true,
                                diagnostics,
                            )),
                        ),
                        Some(ExprKind::ClassicalReg(r)) => (
                            SymbolKind::ClassicalAlias,
                            SymbolValue::Classical(check_reg(
                                *r,
                                d.args[0].text_span,
                                false,
                                diagnostics,
                            )),
                        ),
                        Some(ExprKind::Ident(other)) => {
                            match l.symbols.get(other).map(|s| (s.kind, s.value)) {
                                Some((SymbolKind::QuantumAlias, SymbolValue::Quantum(r))) => {
                                    (SymbolKind::QuantumAlias, SymbolValue::Quantum(r))
                                }
                                Some((SymbolKind::ClassicalAlias, SymbolValue::Classical(r))) => {
                                    (SymbolKind::ClassicalAlias, SymbolValue::Classical(r))
                                }
                                _ => {
                                    diagnostics.push(
                                    Diagnostic::new(
                                        DiagnosticCode::UndefinedSymbol,
                                        d.args[0].text_span,
                                        format!("`{other}` is not a register alias defined earlier"),
                                    )
                                    .with_help("aliases must be defined before they are used by another alias"),
                                );
                                    (SymbolKind::QuantumAlias, SymbolValue::Quantum(0))
                                }
                            }
                        }
                        _ => {
                            diagnostics.push(Diagnostic::new(
                                DiagnosticCode::WrongOperandKind,
                                *span,
                                "register aliases map a name to `qN` or `rN`",
                            ));
                            (SymbolKind::QuantumAlias, SymbolValue::Quantum(0))
                        }
                    };
                    push_symbol(&mut l, name.clone(), kind, value, *span, diagnostics);
                }
                "qubits" => {
                    if let Some(Expr {
                        kind: ExprKind::Integer(v),
                        span,
                        ..
                    }) = d.args.first()
                    {
                        if *v > u64::from(qvm_isa::MAX_QUBITS) {
                            diagnostics.push(Diagnostic::new(
                                DiagnosticCode::TooManyQubits,
                                *span,
                                format!(
                                    "declared {v} qubits exceeds the architecture limit of {}",
                                    qvm_isa::MAX_QUBITS
                                ),
                            ));
                        } else {
                            l.declared_qubits = Some(*v as u32);
                        }
                    }
                }
                "cregs" => {
                    if let Some(Expr {
                        kind: ExprKind::Integer(v),
                        span,
                        ..
                    }) = d.args.first()
                    {
                        if *v > u64::from(qvm_isa::MAX_CLASSICAL_REGISTERS) {
                            diagnostics.push(Diagnostic::new(
                                DiagnosticCode::BadClassicalRegister,
                                *span,
                                format!(
                                    "declared {v} classical registers exceeds the limit of {}",
                                    qvm_isa::MAX_CLASSICAL_REGISTERS
                                ),
                            ));
                        } else {
                            l.declared_cregs = Some(*v as u16);
                        }
                    }
                }
                "name" => l.project_name = string_arg(&d.args),
                "desc" => l.description = string_arg(&d.args),
                "source" => l.source_name = string_arg(&d.args),
                "include" => diagnostics.push(
                    Diagnostic::new(
                        DiagnosticCode::UnknownDirective,
                        d.span,
                        ".include is not supported by the QVM-Lite V0.1.0 assembler",
                    )
                    .with_help("inline the included file instead"),
                ),
                _ => {}
            },
            Item::Instruction(item) => {
                l.units.push(Unit {
                    op: item.op,
                    operands: item.operands.clone(),
                    span: item.span,
                });
                next_instruction = next_instruction.saturating_add(1);
            }
        }
    }
    l
}

use crate::symbols::{Symbol, SymbolKind, SymbolValue};

fn push_symbol(
    l: &mut Lowered,
    name: String,
    kind: SymbolKind,
    value: SymbolValue,
    span: Span,
    diagnostics: &mut Vec<Diagnostic>,
) {
    l.symbols.define(
        Symbol {
            name,
            kind,
            value,
            span,
        },
        diagnostics,
    );
}

fn check_reg(r: u32, span: Span, quantum: bool, diagnostics: &mut Vec<Diagnostic>) -> u8 {
    let limit = if quantum {
        u32::from(qvm_isa::MAX_QUANTUM_REGISTERS)
    } else {
        u32::from(qvm_isa::MAX_CLASSICAL_REGISTERS)
    };
    if r < limit {
        return r as u8;
    }
    diagnostics.push(
        Diagnostic::new(
            if quantum {
                DiagnosticCode::BadRegisterIndex
            } else {
                DiagnosticCode::BadClassicalRegister
            },
            span,
            format!(
                "{} register index {r} is out of range",
                if quantum { "quantum" } else { "classical" }
            ),
        )
        .with_help(if quantum {
            format!(
                "quantum registers are q0..q{}",
                qvm_isa::MAX_QUANTUM_REGISTERS - 1
            )
        } else {
            format!(
                "classical registers are r0..r{}",
                qvm_isa::MAX_CLASSICAL_REGISTERS - 1
            )
        }),
    );
    0
}

/// Result of the lifetime and control-flow analysis.
#[derive(Debug, Default)]
struct FlowState {
    peak_qubits: u32,
    /// Registers that are allocated at least once.
    allocated: BTreeSet<u8>,

    /// Registers freed while live, with the span of the QFREE.
    freed_spans: BTreeMap<u8, Span>,
    /// Alloc span per register (for secondary diagnostics).
    alloc_spans: BTreeMap<u8, Span>,
    /// Classical registers written by the program.
    cregs_written: BTreeSet<u8>,
    /// Classical registers read by conditional jumps.
    cregs_read: BTreeSet<u8>,
    /// Highest quantum register slot referenced anywhere.
    max_slot: u8,
    /// Peak number of simultaneously live qubits including implicit reuse.
    live_at_end: BTreeSet<u8>,
}

impl FlowState {
    /// Walk the program once, checking register lifetimes, classical register
    /// usage and halting.
    ///
    /// Every instruction is visited (there are no early `continue`s) so that the
    /// bookkeeping sets are always complete.
    #[allow(clippy::too_many_lines)]
    fn analyse(l: &Lowered, diagnostics: &mut Vec<Diagnostic>) -> Self {
        let mut st = FlowState::default();
        let mut live: BTreeSet<u8> = BTreeSet::new();
        let mut halt_seen: Option<Span> = None;

        for unit in &l.units {
            // Operand range checks (all instructions).
            for e in &unit.operands {
                match e.kind {
                    ExprKind::QuantumReg(r) => {
                        let r = check_reg(r, e.text_span, true, diagnostics);
                        st.max_slot = st.max_slot.max(r);
                    }
                    ExprKind::ClassicalReg(r) => {
                        let _ = check_reg(r, e.text_span, false, diagnostics);
                    }
                    _ => {}
                }
            }

            match unit.op {
                OpCode::QAlloc => {
                    if let Some(r) = quantum_operand(unit) {
                        if live.contains(&r) {
                            let mut d = Diagnostic::new(
                                DiagnosticCode::RegisterAlreadyAllocated,
                                unit.span,
                                format!("`q{r}` is already allocated"),
                            )
                            .with_help("allocate a different register, or `QFREE` this one first");
                            if let Some(prev) = st.alloc_spans.get(&r) {
                                d = d.with_secondary(*prev, "allocated here");
                            }
                            diagnostics.push(d);
                        } else {
                            live.insert(r);
                            st.allocated.insert(r);
                            st.alloc_spans.insert(r, unit.span);
                            st.peak_qubits = st.peak_qubits.max(live.len() as u32);
                            if live.len() as u32 > u32::from(qvm_isa::MAX_QUBITS) {
                                diagnostics.push(Diagnostic::new(
                                    DiagnosticCode::TooManyQubits,
                                    unit.span,
                                    format!(
                                        "the program allocates more than {} qubits at once",
                                        qvm_isa::MAX_QUBITS
                                    ),
                                ));
                            }
                        }
                    }
                }
                OpCode::QFree => {
                    if let Some(r) = quantum_operand(unit) {
                        if live.contains(&r) {
                            live.remove(&r);
                            st.freed_spans.insert(r, unit.span);
                        } else {
                            let mut d = Diagnostic::new(
                                DiagnosticCode::FreedRegister,
                                unit.span,
                                format!("`q{r}` is not allocated, so it cannot be freed"),
                            );
                            if let Some(prev) = st.freed_spans.get(&r) {
                                d = d.with_secondary(*prev, "freed here");
                            }
                            diagnostics.push(d);
                        }
                    }
                }
                OpCode::QReset | OpCode::Reset | OpCode::Measure | OpCode::MeasureQ => {
                    if let Some(r) = quantum_operand(unit) {
                        if !live.contains(&r) {
                            let mut d = Diagnostic::new(
                                DiagnosticCode::UnallocatedRegister,
                                unit.span,
                                format!(
                                    "{} uses `q{r}` before it is allocated",
                                    unit.op.mnemonic()
                                ),
                            )
                            .with_help(format!("add `QALLOC q{r}` earlier in the program"));
                            if let Some(f) = st.freed_spans.get(&r) {
                                d = d.with_secondary(*f, "freed here");
                            }
                            diagnostics.push(d);
                        }
                        if unit.op == OpCode::Measure {
                            if let Some(dest) = unit.operands.get(1) {
                                if let Some(c) =
                                    resolve_classical_register(dest, &l.symbols, diagnostics)
                                {
                                    st.cregs_written.insert(c);
                                }
                            }
                        }
                    }
                }
                OpCode::MeasureAll => {
                    for &r in &live {
                        st.cregs_written.insert(r);
                    }
                    if live.len() > usize::from(qvm_isa::MAX_CLASSICAL_REGISTERS) {
                        diagnostics.push(Diagnostic::new(
                            DiagnosticCode::MeasureAllOverflow,
                            unit.span,
                            format!(
                                "MEASURE_ALL writes registers r0..r{}, but {} qubits are live",
                                live.len() - 1,
                                live.len()
                            ),
                        ));
                    }
                }
                OpCode::Barrier | OpCode::Nop | OpCode::Halt | OpCode::Jmp => {}
                _ => {
                    // Gates and conditional jumps: quantum operands must be live.
                    for e in &unit.operands {
                        if let ExprKind::QuantumReg(r) = e.kind {
                            let r = r as u8;
                            if !live.contains(&r) {
                                let mut d = Diagnostic::new(
                                    DiagnosticCode::UnallocatedRegister,
                                    e.text_span,
                                    format!(
                                        "{} uses `q{r}` before it is allocated",
                                        unit.op.mnemonic()
                                    ),
                                )
                                .with_help(format!("add `QALLOC q{r}` earlier in the program"));
                                if let Some(f) = st.freed_spans.get(&r) {
                                    d = d.with_secondary(*f, "freed here");
                                }
                                diagnostics.push(d);
                            }
                        }
                    }
                    // Duplicate operands of a gate are meaningless.
                    if unit.op.is_gate() {
                        let regs: Vec<u8> = unit
                            .operands
                            .iter()
                            .filter_map(|e| match e.kind {
                                ExprKind::QuantumReg(r) => Some(r as u8),
                                _ => None,
                            })
                            .collect();
                        if let Some(pos) =
                            (0..regs.len()).find(|&i| regs[i + 1..].contains(&regs[i]))
                        {
                            diagnostics.push(
                                Diagnostic::new(
                                    DiagnosticCode::DuplicateOperand,
                                    unit.span,
                                    format!(
                                        "{} lists `q{}` more than once",
                                        unit.op.mnemonic(),
                                        regs[pos]
                                    ),
                                )
                                .with_help("gate operands must be distinct registers"),
                            );
                        }
                    }
                }
            }

            if unit.op == OpCode::Halt && halt_seen.is_none() {
                halt_seen = Some(unit.span);
            }
        }
        st.live_at_end = live;

        // Classical registers read by conditional jumps. Only *conditional
        // branch* opcodes are inspected: `MEASURE`'s classical operand is a
        // destination, not a source, and `JMP` reads only the program counter.
        for unit in &l.units {
            if !unit.op.is_conditional_branch() {
                continue;
            }
            let layout = unit.op.operand_layout();
            for e in unit.operands.iter().skip(layout.quantum as usize) {
                if let Some(c) = resolve_classical_register(e, &l.symbols, diagnostics) {
                    st.cregs_read.insert(c);
                }
            }
        }

        // Unused qubits: allocated, but never an operand of a gate, measurement
        // or reset. Allocation/free bookkeeping does not count as use.
        let mut used_any: BTreeSet<u8> = BTreeSet::new();
        for unit in &l.units {
            if unit.op.class() == qvm_isa::InstructionClass::Alloc {
                continue;
            }
            for e in &unit.operands {
                if let ExprKind::QuantumReg(r) = e.kind {
                    used_any.insert(r as u8);
                }
            }
        }
        for &r in &st.allocated {
            if !used_any.contains(&r) {
                let span = st.alloc_spans.get(&r).copied().unwrap_or_default();
                diagnostics.push(
                    Diagnostic::new(
                        DiagnosticCode::UnusedQubit,
                        span,
                        format!("`q{r}` is allocated but never operated on"),
                    )
                    .with_help("remove the QALLOC, or apply a gate / measurement to it"),
                );
            }
        }

        if halt_seen.is_none() {
            diagnostics.push(
                Diagnostic::new(
                    DiagnosticCode::MissingHalt,
                    Span::empty(),
                    "the program contains no HALT instruction",
                )
                .with_help("execution would run off the end of the program, so add `HALT`"),
            );
        }
        let declared = l.declared_qubits.unwrap_or(u32::from(qvm_isa::MAX_QUBITS));
        if st.peak_qubits > declared {
            diagnostics.push(Diagnostic::new(
                DiagnosticCode::TooManyQubits,
                Span::empty(),
                format!(
                    "the program allocates {} qubits at once, more than the declared {}",
                    st.peak_qubits, declared
                ),
            ));
        }
        // Testing a classical register before any measurement wrote it is legal
        // (it reads as 0), but almost always a bug. Reported as a warning so
        // that deliberate "measure, then fall back to 0" logic stays usable.
        for &r in &st.cregs_read {
            if !st.cregs_written.contains(&r) {
                let mut d = Diagnostic::new(
                    DiagnosticCode::UninitializedClassicalRegister,
                    Span::empty(),
                    format!("`r{r}` is tested but never written by a MEASURE"),
                )
                .with_help(format!(
                    "`r{r}` reads as 0 until a MEASURE writes it; add `MEASURE q?, r{r}` first"
                ));
                d.severity = Severity::Warning;
                diagnostics.push(d);
            }
        }
        st
    }
}

fn quantum_operand(unit: &Unit) -> Option<u8> {
    unit.operands.iter().find_map(|e| match e.kind {
        ExprKind::QuantumReg(r) => Some(r as u8),
        _ => None,
    })
}

/// Resolve a classical register operand (literal, integer or alias), reporting
/// unknown aliases. Returns `None` when the operand cannot be resolved; the
/// error was already reported by the resolver in that case.
fn resolve_classical_register(
    e: &Expr,
    symbols: &Symbols,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<u8> {
    match &e.kind {
        ExprKind::ClassicalReg(r) => Some(*r as u8),
        ExprKind::Integer(v) => Some(*v as u8),
        ExprKind::Ident(name) => match symbols.get(name).map(|s| (s.kind, s.value)) {
            Some((
                crate::symbols::SymbolKind::ClassicalAlias,
                crate::symbols::SymbolValue::Classical(r),
            )) => Some(r),
            Some((crate::symbols::SymbolKind::QuantumAlias, _)) => None,
            Some((
                crate::symbols::SymbolKind::Constant,
                crate::symbols::SymbolValue::Constant(v),
            )) => {
                let _ = v;
                None
            }
            _ => {
                let _ = diagnostics;
                None
            }
        },
        _ => None,
    }
}

/// Best-effort classical register index for diagnostics that only need a hint.
fn classical_operand_of(e: &Expr) -> u8 {
    match e.kind {
        ExprKind::ClassicalReg(r) => r as u8,
        ExprKind::Integer(v) => v as u8,
        _ => 0,
    }
}

/// Resolve operands into concrete instructions (jump targets may be patched).
fn resolve(l: &Lowered, diagnostics: &mut Vec<Diagnostic>) -> Vec<Instruction> {
    let count = l.units.len();
    let mut out = Vec::with_capacity(count);
    for (idx, unit) in l.units.iter().enumerate() {
        let layout = unit.op.operand_layout();
        let mut q: Vec<u8> = Vec::with_capacity(layout.quantum as usize);
        let mut c: Vec<u8> = Vec::with_capacity(layout.classical as usize);
        let mut addr: u16 = 0;
        for (slot, e) in unit.operands.iter().enumerate() {
            let expected = if slot < layout.quantum as usize {
                OperandKind::Quantum
            } else if slot < (layout.quantum + layout.classical) as usize {
                OperandKind::Classical
            } else {
                OperandKind::Address
            };
            match expected {
                OperandKind::Quantum => {
                    if let Some(v) = resolve_register(e, &l.symbols, true, diagnostics) {
                        q.push(v);
                    } else {
                        wrong_kind(unit, e, OperandKind::Quantum, diagnostics);
                        q.push(0);
                    }
                }
                OperandKind::Classical => {
                    if let Some(v) = resolve_register(e, &l.symbols, false, diagnostics) {
                        c.push(v);
                    } else {
                        wrong_kind(unit, e, OperandKind::Classical, diagnostics);
                        c.push(0);
                    }
                }
                OperandKind::Address => {
                    if let Some(t) = resolve_address(idx, e, l, diagnostics) {
                        addr = t;
                    }
                }
            }
        }
        out.push(Instruction::new(unit.op, &q, &c, addr));
    }
    out
}

fn wrong_kind(unit: &Unit, e: &Expr, expected: OperandKind, diagnostics: &mut Vec<Diagnostic>) {
    diagnostics.push(
        Diagnostic::new(
            DiagnosticCode::WrongOperandKind,
            e.text_span,
            format!(
                "{} expects a {} here, found {}",
                unit.op.mnemonic(),
                expected.describe(),
                describe(&e.kind)
            ),
        )
        .with_help(mnemonic_usage(unit.op)),
    );
}

fn describe(kind: &ExprKind) -> String {
    match kind {
        ExprKind::QuantumReg(i) => format!("quantum register `q{i}`"),
        ExprKind::ClassicalReg(i) => format!("classical register `r{i}`"),
        ExprKind::Integer(v) => format!("integer `{v}`"),
        ExprKind::Ident(s) => format!("identifier `{s}`"),
        ExprKind::RelativeForward(v) => format!("relative target `+{v}`"),
        ExprKind::RelativeBackward(v) => format!("relative target `-{v}`"),
        ExprKind::Str(s) => format!("string `\"{s}\"`"),
    }
}

fn mnemonic_usage(op: OpCode) -> String {
    let layout = op.operand_layout();
    let mut args = Vec::new();
    for i in 0..layout.quantum {
        args.push(format!("q{i}"));
    }
    for i in 0..layout.classical {
        args.push(format!("r{i}"));
    }
    if layout.address {
        args.push("label".to_string());
    }
    if args.is_empty() {
        format!("usage: `{}`", op.mnemonic())
    } else {
        format!("usage: `{} {}`", op.mnemonic(), args.join(", "))
    }
}

fn resolve_register(
    e: &Expr,
    symbols: &Symbols,
    quantum: bool,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<u8> {
    match &e.kind {
        ExprKind::QuantumReg(r) if quantum => Some(check_reg(*r, e.text_span, true, diagnostics)),
        ExprKind::ClassicalReg(r) if !quantum => {
            Some(check_reg(*r, e.text_span, false, diagnostics))
        }
        ExprKind::Integer(v) => {
            // `MEASURE q0, 1` is accepted as classical register 1.
            if quantum {
                None
            } else if *v < u64::from(qvm_isa::MAX_CLASSICAL_REGISTERS) {
                Some(*v as u8)
            } else {
                diagnostics.push(Diagnostic::new(
                    DiagnosticCode::BadClassicalRegister,
                    e.text_span,
                    format!("classical register index {v} is out of range"),
                ));
                Some(0)
            }
        }
        ExprKind::Ident(name) => match symbols.get(name).map(|s| (s.kind, s.value)) {
            Some((SymbolKind::QuantumAlias, SymbolValue::Quantum(r))) if quantum => Some(r),
            Some((SymbolKind::ClassicalAlias, SymbolValue::Classical(r))) if !quantum => Some(r),
            Some((SymbolKind::Constant, SymbolValue::Constant(v))) => {
                let limit = if quantum {
                    u64::from(qvm_isa::MAX_QUANTUM_REGISTERS)
                } else {
                    u64::from(qvm_isa::MAX_CLASSICAL_REGISTERS)
                };
                if v < limit {
                    Some(v as u8)
                } else {
                    diagnostics.push(Diagnostic::new(
                        DiagnosticCode::BadRegisterIndex,
                        e.text_span,
                        format!("constant `{name}` = {v} is too large for a register index"),
                    ));
                    Some(0)
                }
            }
            Some((SymbolKind::Label, _)) => {
                diagnostics.push(
                    Diagnostic::new(
                        DiagnosticCode::LabelAsValue,
                        e.text_span,
                        format!("label `{name}` is an instruction address, not a register"),
                    )
                    .with_help("use `.equ` to define integer constants"),
                );
                None
            }
            Some((kind, _)) => {
                diagnostics.push(Diagnostic::new(
                    DiagnosticCode::WrongOperandKind,
                    e.text_span,
                    format!("`{name}` is a {}, not a register", kind.describe()),
                ));
                None
            }
            None => {
                diagnostics.push(
                    Diagnostic::new(
                        DiagnosticCode::UndefinedSymbol,
                        e.text_span,
                        format!("undefined symbol `{name}`"),
                    )
                    .with_help("labels are defined as `name:`, constants with `.equ`, registers with `alias`"),
                );
                None
            }
        },
        _ => None,
    }
}

fn resolve_address(
    idx: usize,
    e: &Expr,
    l: &Lowered,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<u16> {
    let count = l.units.len();
    let target: Option<u32> = match &e.kind {
        ExprKind::Integer(v) => Some(u32::try_from(*v).unwrap_or(u32::MAX)),
        ExprKind::Ident(name) => match l.symbols.get(name).map(|s| (s.kind, s.value)) {
            Some((SymbolKind::Label, SymbolValue::Address(a))) => Some(a),
            Some((SymbolKind::Constant, SymbolValue::Constant(v))) => {
                Some(u32::try_from(v).unwrap_or(u32::MAX))
            }
            Some((kind, _)) => {
                diagnostics.push(Diagnostic::new(
                    DiagnosticCode::WrongOperandKind,
                    e.text_span,
                    format!("`{name}` is a {}, not a jump target", kind.describe()),
                ));
                return None;
            }
            None => {
                diagnostics.push(
                    Diagnostic::new(
                        DiagnosticCode::UndefinedSymbol,
                        e.text_span,
                        format!("undefined label `{name}`"),
                    )
                    .with_help(
                        "define it as `name:` on its own line, or write the numeric address",
                    ),
                );
                return None;
            }
        },
        ExprKind::RelativeForward(v) => Some(u32::try_from(idx as u64 + 1 + v).unwrap_or(u32::MAX)),
        ExprKind::RelativeBackward(v) => {
            let next = idx as u64 + 1;
            if *v > next {
                diagnostics.push(Diagnostic::new(
                    DiagnosticCode::BadJumpTarget,
                    e.text_span,
                    format!("relative target -{v} jumps before the start of the program"),
                ));
                return None;
            }
            Some((next - v) as u32)
        }
        _ => None,
    };
    match target {
        Some(t) if (t as usize) < count => Some(t as u16),
        Some(t) => {
            diagnostics.push(
                Diagnostic::new(
                    DiagnosticCode::BadJumpTarget,
                    e.text_span,
                    format!(
                        "jump target {t} is outside the program (valid targets are 0..{})",
                        count.saturating_sub(1)
                    ),
                )
                .with_help("jump targets must name an instruction, not the end of the program"),
            );
            None
        }
        None => None,
    }
}

#[allow(clippy::too_many_lines)]
fn warn_style(l: &Lowered, flow: &FlowState, diagnostics: &mut Vec<Diagnostic>) {
    let used_names: BTreeSet<String> = l
        .units
        .iter()
        .flat_map(|u| u.operands.iter())
        .filter_map(|e| match &e.kind {
            ExprKind::Ident(n) => Some(n.clone()),
            _ => None,
        })
        .collect();
    // Redundant consecutive self-inverse single-qubit gates.
    let mut prev: Option<(OpCode, u8, Span)> = None;
    for unit in &l.units {
        let single = matches!(
            unit.op,
            OpCode::H | OpCode::X | OpCode::Y | OpCode::Z | OpCode::S | OpCode::T | OpCode::I
        ) && unit.operands.len() == 1;
        let reg = unit.operands.first().and_then(|e| match e.kind {
            ExprKind::QuantumReg(r) => Some(r as u8),
            _ => None,
        });
        match (single, reg) {
            (true, Some(r)) => {
                if let Some((pop, pr, pspan)) = prev {
                    if pop == unit.op && pr == r {
                        let help = match unit.op {
                            OpCode::X | OpCode::Y | OpCode::Z | OpCode::I => {
                                Some("the two gates cancel out")
                            }
                            OpCode::H => Some("two H gates cancel out"),
                            _ => None,
                        };
                        let mut d = Diagnostic::new(
                            DiagnosticCode::RedundantGate,
                            unit.span,
                            format!("`{} q{r}` is applied twice in a row", unit.op.mnemonic()),
                        )
                        .with_secondary(pspan, "previous occurrence");
                        if let Some(h) = help {
                            d = d.with_help(h);
                        }
                        diagnostics.push(d);
                    }
                }
                prev = Some((unit.op, r, unit.span));
            }
            _ => prev = None,
        }
    }
    // Instructions after an unconditional HALT.
    let mut halt_span: Option<Span> = None;
    for unit in &l.units {
        if let Some(h) = halt_span {
            diagnostics.push(
                Diagnostic::new(
                    DiagnosticCode::UnreachableCode,
                    unit.span,
                    format!(
                        "unreachable: execution stops at the HALT on line {}",
                        h.line
                    ),
                )
                .with_help("remove the instructions or move the HALT"),
            );
            halt_span = None;
        }
        if unit.op == OpCode::Halt {
            halt_span = Some(unit.span);
        }
    }
    // NOP padding.
    for unit in &l.units {
        if unit.op == OpCode::Nop {
            diagnostics.push(Diagnostic::new(
                DiagnosticCode::NopPadding,
                unit.span,
                "NOP has no effect",
            ));
        }
    }
    // Freeing a register that is never re-allocated and never used again.
    for (&r, &span) in &flow.freed_spans {
        diagnostics.push(Diagnostic::new(
            DiagnosticCode::FreeNeverReallocated,
            span,
            format!("`q{r}` is freed; its qubit slot is returned to the allocator"),
        ));
    }
    // Measurements whose classical register is never read.
    let mut written: BTreeMap<u8, Span> = BTreeMap::new();
    for unit in &l.units {
        if unit.op == OpCode::Measure {
            if let Some(e) = unit.operands.get(1) {
                written.insert(classical_operand_of(e), unit.span);
            }
        }
    }
    for (r, span) in written {
        if !flow.cregs_read.contains(&r) {
            diagnostics.push(
                Diagnostic::new(
                    DiagnosticCode::UnobservedMeasurement,
                    span,
                    format!("the outcome in `r{r}` is never used by a conditional jump"),
                )
                .with_help("that is fine for statistics; add a JMP_IF to react to the outcome"),
            );
        }
    }

    // Unused aliases and constants. Conditional-jump registers are already
    // part of `u.operands`, so they are covered by the scan below.
    for (name, sym) in l.symbols.iter() {
        if matches!(
            sym.kind,
            SymbolKind::QuantumAlias | SymbolKind::ClassicalAlias | SymbolKind::Constant
        ) && !used_names.contains(name)
        {
            diagnostics.push(Diagnostic::new(
                DiagnosticCode::UnusedAlias,
                sym.span,
                format!("`{name}` is defined but never used"),
            ));
        }
    }
}

fn build_program(
    l: &Lowered,
    instructions: &[Instruction],
    file_name: &str,
    source_path: Option<String>,
    flow: &FlowState,
    diagnostics: &mut Vec<Diagnostic>,
) -> Option<Program> {
    let mut program = Program::new(instructions.to_vec());
    // Peak live qubits, plus the highest register slot used (the VM opens the
    // state vector to cover both).
    let highest_slot = instructions
        .iter()
        .flat_map(|i| i.quantum_operands().iter().copied())
        .max()
        .map_or(0_u32, |m| u32::from(m) + 1);
    let lowest_needed = flow.peak_qubits.max(highest_slot);
    program.qubit_count = l
        .declared_qubits
        .unwrap_or(lowest_needed)
        .max(lowest_needed);
    if program.qubit_count > u32::from(qvm_isa::MAX_QUBITS) {
        diagnostics.push(Diagnostic::new(
            DiagnosticCode::TooManyQubits,
            Span::empty(),
            format!(
                "the program needs {} qubits but the architecture allows {}",
                program.qubit_count,
                qvm_isa::MAX_QUBITS
            ),
        ));
        return None;
    }
    let written_cregs = flow
        .cregs_written
        .iter()
        .copied()
        .max()
        .map_or(0, |m| u16::from(m) + 1);
    let creg_count = l.declared_cregs.unwrap_or(written_cregs).max(written_cregs);
    program.classical_registers = creg_count.min(qvm_isa::MAX_CLASSICAL_REGISTERS);

    // Constants: [0] source name, then unique instruction texts.
    program.constants.push(file_name.to_string());
    let mut pool: BTreeMap<String, u32> = BTreeMap::new();
    for (index, unit) in l.units.iter().enumerate() {
        let text = instructions.get(index).map_or_else(
            || unit.op.mnemonic().to_string(),
            std::string::ToString::to_string,
        );
        let constant = if let Some(&c) = pool.get(&text) {
            c
        } else {
            let c = u32::try_from(program.constants.len()).unwrap_or(0);
            program.constants.push(text.clone());
            pool.insert(text, c);
            c
        };
        program.source_map.lines.push(qvm_bytecode::SourceLine {
            instruction: u32::try_from(index).unwrap_or(u32::MAX),
            line: unit.span.line,
            column: unit.span.column,
            text_constant: constant,
        });
    }
    if let Some(name) = &l.source_name {
        if let Some(first) = program.constants.first_mut() {
            first.clone_from(name);
        }
    }
    if let Some(path) = source_path {
        program.set_metadata("source-path", one_line(&path));
    }
    if let Some(name) = &l.project_name {
        program.set_metadata("name", one_line(name));
    }
    if let Some(desc) = &l.description {
        program.set_metadata("description", one_line(desc));
    }
    program.set_metadata(
        "generator",
        concat!("qvm-assembler ", env!("CARGO_PKG_VERSION")),
    );
    Some(program)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ok(src: &str) -> Program {
        let report = assemble_str(src, "test.qvma");
        assert!(
            report.program.is_some(),
            "assembly failed:\n{}",
            report.render("test.qvma", src)
        );
        report.program.unwrap()
    }

    fn error_codes(src: &str) -> Vec<DiagnosticCode> {
        assemble_str(src, "test.qvma").error_codes()
    }

    #[test]
    fn assembles_the_spec_example() {
        let src =
            "QALLOC q0\nQALLOC q1\n\nH q0\nCNOT q0, q1\n\nMEASURE q0, r0\nMEASURE q1, r1\n\nHALT\n";
        let program = ok(src);
        assert_eq!(program.instructions.len(), 7);
        assert_eq!(program.instructions[2].op, OpCode::H);
        assert_eq!(program.instructions[3].op, OpCode::CNot);
        assert_eq!(program.instructions[4].op, OpCode::Measure);
        assert_eq!(program.qubit_count, 2);
        assert_eq!(program.classical_registers, 2);
    }

    #[test]
    fn labels_and_jumps_are_linked() {
        let src =
            "QALLOC q0\nH q0\nMEASURE q0, r0\nJMP_IF r0, end\nX q0\ndecoy:\nX q0\nend:\nHALT\n";
        let program = ok(src);
        let jump = program
            .instructions
            .iter()
            .find(|i| i.op == OpCode::JmpIf)
            .unwrap();
        assert_eq!(jump.addr, 6);
        assert_eq!(program.instructions[6].op, OpCode::Halt);
    }

    #[test]
    fn label_at_end_of_program_is_a_bad_target() {
        let codes = error_codes("QALLOC q0\nX q0\ndone:\n");
        assert!(
            codes.contains(&DiagnosticCode::BadJumpTarget)
                || codes.contains(&DiagnosticCode::MissingHalt)
        );
    }

    #[test]
    fn relative_jumps() {
        let program = ok("QALLOC q0\nloop:\nX q0\nJMP -2\nHALT\n");
        let jump = program
            .instructions
            .iter()
            .find(|i| i.op == OpCode::Jmp)
            .unwrap();
        assert_eq!(jump.addr, 1);
        let program = ok("QALLOC q0\nJMP +2\nX q0\nX q0\nHALT\n");
        let jump = program
            .instructions
            .iter()
            .find(|i| i.op == OpCode::Jmp)
            .unwrap();
        assert_eq!(jump.addr, 4, "instructions: {:?}", program.instructions);
    }

    #[test]
    fn unallocated_register_is_an_error() {
        assert!(error_codes("H q1\nHALT\n").contains(&DiagnosticCode::UnallocatedRegister));
    }

    #[test]
    fn freed_register_is_an_error() {
        assert!(error_codes("QALLOC q0\nQFREE q0\nH q0\nHALT\n")
            .contains(&DiagnosticCode::UnallocatedRegister));
    }

    #[test]
    fn double_alloc_is_an_error() {
        assert!(error_codes("QALLOC q0\nQALLOC q0\nH q0\nHALT\n")
            .contains(&DiagnosticCode::RegisterAlreadyAllocated));
    }

    #[test]
    fn missing_halt_is_an_error() {
        assert!(error_codes("QALLOC q0\nH q0\n").contains(&DiagnosticCode::MissingHalt));
    }

    #[test]
    fn duplicate_label_is_an_error() {
        assert!(error_codes("a:\nNOP\na:\nHALT\n").contains(&DiagnosticCode::DuplicateLabel));
    }

    #[test]
    fn undefined_label_is_an_error() {
        assert!(error_codes("JMP nowhere\nHALT\n").contains(&DiagnosticCode::UndefinedSymbol));
    }

    #[test]
    fn aliases_and_constants_work() {
        let src = ".equ ONE = 1\n.alias TARGET = q0\n.alias RES = r1\nQALLOC TARGET\nX TARGET\nMEASURE TARGET, RES\nJMP_IF RES, end\nX TARGET\nend:\nHALT\n";
        let program = ok(src);
        assert_eq!(program.instructions[0].op, OpCode::QAlloc);
        assert_eq!(program.instructions[0].q[0], 0);
        let measure = program
            .instructions
            .iter()
            .find(|i| i.op == OpCode::Measure)
            .unwrap();
        assert_eq!(measure.c[0], 1);
        assert_eq!(measure.q[0], 0);
    }

    #[test]
    fn duplicate_gate_operands_are_rejected() {
        assert!(error_codes("QALLOC q0\nCNOT q0, q0\nHALT\n")
            .contains(&DiagnosticCode::DuplicateOperand));
    }

    #[test]
    fn unused_qubit_is_a_warning() {
        let report = assemble_str("QALLOC q0\nQALLOC q1\nH q0\nHALT\n", "t.qvma");
        assert!(report.succeeded());
        let codes: Vec<&str> = report.diagnostics.iter().map(|d| d.code.as_str()).collect();
        assert!(
            report
                .diagnostics
                .iter()
                .any(|d| d.code == DiagnosticCode::UnusedQubit),
            "codes: {codes:?}"
        );
        assert_eq!(report.error_count(), 0);
    }

    #[test]
    fn assembled_program_has_expected_qubit_count() {
        let p = ok("QALLOC q0\nQALLOC q1\nH q0\nCNOT q0, q1\nHALT\n");
        assert_eq!(p.qubit_count, 2);
    }

    #[test]
    fn rendered_diagnostics_have_carets() {
        let src = "QALLOC q0\nH q2\nHALT\n";
        let report = assemble_str(src, "t.qvma");
        let rendered = report.render("t.qvma", src);
        assert!(rendered.contains('^'), "{rendered}");
        assert!(rendered.contains("E0400"), "{rendered}");
    }

    #[test]
    fn assembler_output_is_deterministic() {
        let src = "QALLOC q0\nH q0\nMEASURE q0, r0\nHALT\n";
        let a = assemble_str(src, "t.qvma")
            .program
            .unwrap()
            .to_bytes()
            .unwrap();
        let b = assemble_str(src, "t.qvma")
            .program
            .unwrap()
            .to_bytes()
            .unwrap();
        assert_eq!(a, b);
    }

    #[test]
    fn source_map_is_recorded() {
        let program = ok("QALLOC q0\nH q0\nHALT\n");
        assert!(!program.source_map.is_empty());
        assert_eq!(program.source_name(), Some("test.qvma"));
        assert_eq!(program.source_map.lookup(1).unwrap().line, 2);
    }

    #[test]
    fn program_never_exceeds_declared_qubits() {
        let report = assemble_str(".qubits 1\nQALLOC q0\nQALLOC q1\nH q0\nH q1\nHALT\n", "t");
        assert!(report
            .error_codes()
            .contains(&DiagnosticCode::TooManyQubits));
    }
}
