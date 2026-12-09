//! Ratatui widgets for the six panels.
//!
//! Rendering is a pure function of `&App`, so the layout can be exercised by
//! `TestBackend` in tests without a real terminal.

use ratatui::layout::{Constraint, Rect};
use ratatui::style::{Color, Modifier, Style};
use ratatui::text::{Line, Span};
use ratatui::widgets::{Block, Borders, Cell, Clear, Paragraph, Row, Table, Wrap};
use ratatui::Frame;

use crate::app::App;
use crate::layout::{self, LayoutRects, Tier};

/// Colour palette (dark terminal, restrained).
mod palette {
    use ratatui::style::Color;
    pub const ACCENT: Color = Color::Rgb(0x5E, 0xC8, 0xF0);
    pub const GOOD: Color = Color::Rgb(0x7E, 0xD3, 0x7E);
    pub const WARN: Color = Color::Rgb(0xF0, 0xC8, 0x5E);
    pub const DIM: Color = Color::Rgb(0x80, 0x88, 0x94);
    pub const TEXT: Color = Color::Rgb(0xD8, 0xDE, 0xE9);
    pub const BAD: Color = Color::Rgb(0xF0, 0x6C, 0x6C);
    pub const BAR: Color = Color::Rgb(0x4E, 0x9A, 0xD9);
}

const CRATE_VERSION: &str = env!("CARGO_PKG_VERSION");

/// Draw the whole UI.
///
/// The whole frame is cleared before drawing. `Paragraph` and `Table` only
/// write the cells they produce, so without a clear a shorter line leaves the
/// tail of the previous frame's longer line visible (for example the status
/// text `no measurements yet - press R to run` being replaced by the much
/// shorter `  1 shots   1 outcome(s)` line). Found during the V0.1.0
/// real-terminal acceptance run.
pub fn draw(frame: &mut Frame, app: &App) {
    let area = frame.area();
    let rects = layout::compute(area);
    frame.render_widget(Clear, area);
    if rects.tier == Tier::Tiny {
        let msg = Paragraph::new(vec![
            Line::from(Span::styled(
                "QVM-Lite",
                Style::default()
                    .fg(palette::ACCENT)
                    .add_modifier(Modifier::BOLD),
            )),
            Line::from("terminal too small - enlarge the window"),
            Line::from(format!(
                "current size: {}x{} (need at least 40x12)",
                area.width, area.height
            )),
            Line::from("Q: quit"),
        ])
        .block(Block::default().borders(Borders::ALL))
        .wrap(Wrap { trim: true });
        frame.render_widget(msg, rects.footer);
        return;
    }

    draw_header(frame, app, rects.header, &rects);
    match rects.tier {
        Tier::Full => {
            draw_assembly(frame, app, rects.assembly);
            draw_state(frame, app, rects.state);
            draw_measurement(frame, app, rects.measurement);
            draw_trace(frame, app, rects.trace);
        }
        Tier::Compact => {
            draw_assembly(frame, app, rects.assembly);
            draw_state_compact(frame, app, rects.state);
            draw_measurement(frame, app, rects.measurement);
        }
        Tier::Minimal => {
            // The minimal tier shows a compact one-line header plus the
            // consolidated status panel below it.
            draw_header_compact(frame, app, rects.header);
            draw_minimal(frame, app, rects.assembly);
        }
        Tier::Tiny => {}
    }
    draw_footer(frame, app, rects.footer);

    if app.show_help {
        draw_help(frame, area);
    }
}

fn panel(title: &str) -> Block<'_> {
    Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(palette::DIM))
        .title(Span::styled(
            format!(" {title} "),
            Style::default()
                .fg(palette::ACCENT)
                .add_modifier(Modifier::BOLD),
        ))
}

/// One-line header used by the minimal layout tier.
///
/// The full header needs two text lines plus a border (4 rows). At the minimum
/// supported size the minimal tier can only spare 3 rows, so this variant
/// renders the program name and status on a single line.
fn draw_header_compact(frame: &mut Frame, app: &App, area: Rect) {
    let colour = match app.mode.label() {
        "RUNNING" => palette::GOOD,
        "PAUSED" => palette::WARN,
        _ => palette::TEXT,
    };
    let line = Line::from(vec![
        Span::styled(
            "QVM-Lite",
            Style::default()
                .fg(palette::ACCENT)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!(" v{CRATE_VERSION}"),
            Style::default().fg(palette::DIM),
        ),
        Span::styled("  |  ", Style::default().fg(palette::DIM)),
        Span::styled(
            app.program().name.clone(),
            Style::default().fg(palette::TEXT),
        ),
        Span::styled("  |  ", Style::default().fg(palette::DIM)),
        Span::styled(app.status_line(), Style::default().fg(colour)),
    ]);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(palette::ACCENT));
    frame.render_widget(Paragraph::new(vec![line]).block(block), area);
}

fn draw_header(frame: &mut Frame, app: &App, area: Rect, _rects: &LayoutRects) {
    let state = app.vm.state();
    let status_colour = match app.mode.label() {
        "RUNNING" => palette::GOOD,
        "PAUSED" => palette::WARN,
        _ => palette::DIM,
    };
    let title = Line::from(vec![
        Span::styled(
            "QVM-Lite",
            Style::default()
                .fg(palette::ACCENT)
                .add_modifier(Modifier::BOLD),
        ),
        Span::styled(
            format!(" v{CRATE_VERSION}"),
            Style::default().fg(palette::DIM),
        ),
        Span::raw("  "),
        Span::styled("│ ", Style::default().fg(palette::DIM)),
        Span::styled(
            app.program().name.clone(),
            Style::default().fg(palette::TEXT),
        ),
        Span::raw("  "),
        Span::styled(app.status_line(), Style::default().fg(palette::TEXT)),
    ]);
    let second = Line::from(vec![
        Span::styled("state ", Style::default().fg(palette::DIM)),
        Span::styled(
            state.name().to_uppercase(),
            Style::default().fg(status_colour),
        ),
        Span::raw("   "),
        Span::styled("current ", Style::default().fg(palette::DIM)),
        Span::styled(
            app.current_instruction_text()
                .unwrap_or_else(|| "-".to_string()),
            Style::default().fg(palette::WARN),
        ),
        Span::raw("   "),
        Span::styled(
            format!("qubits {}", app.vm.snapshot().qubits),
            Style::default().fg(palette::DIM),
        ),
    ]);
    let block = Block::default()
        .borders(Borders::ALL)
        .border_style(Style::default().fg(palette::ACCENT));
    frame.render_widget(Paragraph::new(vec![title, second]).block(block), area);
}

/// Return the source line for an instruction index, when a source map exists.
fn source_line(app: &App, index: usize) -> Option<u32> {
    app.program()
        .program
        .source_map
        .lookup(index as u32)
        .map(|r| r.line)
}

fn draw_assembly(frame: &mut Frame, app: &App, area: Rect) {
    let current_pc = app.vm.state().pc().unwrap_or(u32::MAX);
    let source_lines: Vec<&str> = app.program().source_text.lines().collect();
    let mut lines: Vec<Line> = Vec::with_capacity(app.program().program.instructions.len());
    for (index, instr) in app.program().program.instructions.iter().enumerate() {
        let selected = index as u32 == current_pc;
        // The marker column is exactly one terminal cell wide in every row.
        // **ASCII markers only**: every Unicode arrow tested (`>`, `>`, `>`,
        // `->`, `>>`, ...) is rendered two cells wide by Ratatui/Crossterm, which
        // shifts the whole instruction line by one column when the cursor moves
        // to or from it (found during the V0.1.0 real-terminal acceptance run).
        let marker = if selected { ">" } else { " " };
        let style = if selected {
            Style::default()
                .fg(palette::WARN)
                .add_modifier(Modifier::BOLD)
        } else {
            Style::default().fg(palette::TEXT)
        };
        let src = source_line(app, index)
            .and_then(|l| source_lines.get((l as usize).saturating_sub(1)))
            .map(|s| {
                let trimmed = s.trim();
                if trimmed.is_empty() || trimmed.len() > 48 {
                    String::new()
                } else {
                    format!("   ; {trimmed}")
                }
            })
            .unwrap_or_default();
        lines.push(Line::from(vec![
            Span::styled(marker, Style::default().fg(palette::WARN)),
            Span::styled(format!(" {index:>3}  "), Style::default().fg(palette::DIM)),
            Span::styled(instr.to_string(), style),
            Span::styled(src, Style::default().fg(palette::DIM)),
        ]));
    }
    if lines.is_empty() {
        lines.push(Line::from(Span::styled(
            "(program is empty)",
            Style::default().fg(palette::DIM),
        )));
    }
    let scroll = app.assembly_scroll.min(lines.len().saturating_sub(1)) as u16;
    let block = panel("Assembly");
    frame.render_widget(Paragraph::new(lines).block(block).scroll((scroll, 0)), area);
}

fn format_bits(index: usize, qubits: usize) -> String {
    qvm_core::StateVector::format_basis(index, qubits)
}

fn draw_state(frame: &mut Frame, app: &App, area: Rect) {
    let snapshot = app.vm.snapshot();
    if snapshot.qubits == 0 {
        frame.render_widget(
            Paragraph::new(Line::from(Span::styled(
                "no qubits allocated yet - press S to start",
                Style::default().fg(palette::DIM),
            )))
            .block(panel("Quantum State")),
            area,
        );
        return;
    }
    let rows: Vec<Row> = snapshot
        .amplitudes
        .iter()
        .zip(snapshot.probabilities.iter())
        .enumerate()
        .filter(|(_, (_, p))| **p > 1e-12)
        .take(64)
        .map(|(index, (amp, p))| {
            Row::new(vec![
                Cell::from(Line::from(vec![
                    Span::raw("|"),
                    Span::styled(
                        format_bits(index, snapshot.qubits),
                        Style::default().fg(palette::ACCENT),
                    ),
                    Span::raw("⟩"),
                ])),
                Cell::from(format!("{:.3}{:+.3}i", amp.re, amp.im)),
                Cell::from(format!("{p:.4}")),
            ])
        })
        .collect();
    let table = Table::new(
        rows,
        [
            Constraint::Length((snapshot.qubits + 3) as u16),
            Constraint::Min(10),
            Constraint::Length(8),
        ],
    )
    .header(Row::new(vec!["basis", "amplitude", "|a|²"]).style(Style::default().fg(palette::DIM)))
    .block(panel("Quantum State"));
    frame.render_widget(table, area);
}

fn draw_state_compact(frame: &mut Frame, app: &App, area: Rect) {
    let snapshot = app.vm.snapshot();
    let mut lines: Vec<Line> = Vec::new();
    lines.push(Line::from(format!(
        "qubits {}  registers {}",
        snapshot.qubits,
        snapshot.live_registers.len()
    )));
    for (index, p) in snapshot.probabilities.iter().enumerate() {
        if *p > 1e-9 && lines.len() < 8 {
            lines.push(Line::from(format!(
                "|{}⟩  {:.4}",
                format_bits(index, snapshot.qubits),
                p
            )));
        }
    }
    frame.render_widget(Paragraph::new(lines).block(panel("Quantum State")), area);
}

fn draw_measurement(frame: &mut Frame, app: &App, area: Rect) {
    let counts = app.counts();
    let rows_out = counts.sorted();
    if rows_out.is_empty() {
        let mut lines = vec![Line::from(Span::styled(
            "no measurements yet - press R to run",
            Style::default().fg(palette::DIM),
        ))];
        if let Some(shot) = app.last_shot() {
            lines.push(Line::from(format!(
                "registers: {}",
                shot.classical.render()
            )));
        }
        frame.render_widget(Paragraph::new(lines).block(panel("Measurement")), area);
        return;
    }
    let max = rows_out
        .iter()
        .map(|r| r.2)
        .fold(0.0_f64, f64::max)
        .max(1e-12);
    let bar_width = area.width.saturating_sub(30).max(4) as usize;
    let mut lines: Vec<Line> = Vec::with_capacity(rows_out.len() + 2);
    lines.push(Line::from(vec![
        Span::styled(
            format!("{:>3} shots", counts.total()),
            Style::default().fg(palette::DIM),
        ),
        Span::raw("   "),
        Span::styled(
            format!("{} outcome(s)", counts.distinct()),
            Style::default().fg(palette::DIM),
        ),
    ]));
    for (bits, count, freq) in rows_out.iter().take(10) {
        let bar_len =
            usize::try_from(((freq / max) * bar_width as f64).round() as i64).unwrap_or(0);
        lines.push(Line::from(vec![
            Span::styled(format!("{bits:>4} "), Style::default().fg(palette::ACCENT)),
            Span::styled(
                "█".repeat(bar_len.max(1)),
                Style::default().fg(palette::BAR),
            ),
            Span::raw(format!(" {count:>6} ({:.2}%)", freq * 100.0)),
        ]));
    }
    frame.render_widget(Paragraph::new(lines).block(panel("Measurement")), area);
}

fn draw_trace(frame: &mut Frame, app: &App, area: Rect) {
    let records: Vec<_> = app.vm.trace().iter().collect();
    let mut lines: Vec<Line> = Vec::with_capacity(records.len());
    if records.is_empty() {
        lines.push(Line::from(Span::styled(
            "execution trace is empty - press S to step",
            Style::default().fg(palette::DIM),
        )));
    } else {
        let available = area.height.saturating_sub(2) as usize;
        let start = records
            .len()
            .saturating_sub(available.saturating_add(app.trace_scroll_from_bottom));
        for record in records.iter().skip(start).take(available) {
            let colour = match record.status {
                qvm_core::StepStatus::Halt => palette::GOOD,
                qvm_core::StepStatus::Measured => palette::WARN,
                qvm_core::StepStatus::Branch => palette::ACCENT,
                qvm_core::StepStatus::Error => palette::BAD,
                qvm_core::StepStatus::Ok => palette::TEXT,
            };
            let text = if app.compact_trace {
                format!(
                    "{:>3} {:>5} {}",
                    record.pc,
                    record.status.marker(),
                    record.instruction
                )
            } else {
                record.render()
            };
            lines.push(Line::from(Span::styled(text, Style::default().fg(colour))));
        }
    }
    frame.render_widget(Paragraph::new(lines).block(panel("Execution Trace")), area);
}

fn draw_minimal(frame: &mut Frame, app: &App, area: Rect) {
    let snapshot = app.vm.snapshot();
    let mut lines: Vec<Line> = Vec::new();
    lines.push(Line::from(app.status_line()));
    if let Some(text) = app.current_instruction_text() {
        lines.push(Line::from(format!("next: {text}")));
    }
    if let Some(line) = source_line(app, snapshot.state.pc().unwrap_or(0) as usize) {
        if let Some(src) = app.program().source_text.lines().nth(line as usize - 1) {
            lines.push(Line::from(format!("src: {}", src.trim())));
        }
    }
    lines.push(Line::from(format!(
        "probabilities: {}",
        snapshot
            .probabilities
            .iter()
            .take(6)
            .map(|p| format!("{p:.3}"))
            .collect::<Vec<_>>()
            .join(" ")
    )));
    frame.render_widget(
        Paragraph::new(lines).block(panel("QVM-Lite (compact)")),
        area,
    );
}

fn draw_footer(frame: &mut Frame, app: &App, area: Rect) {
    let mut parts = vec![
        Span::styled("R", Style::default().fg(palette::ACCENT)),
        Span::styled(" run  ", Style::default().fg(palette::DIM)),
        Span::styled("S", Style::default().fg(palette::ACCENT)),
        Span::styled(" step  ", Style::default().fg(palette::DIM)),
        Span::styled("P", Style::default().fg(palette::ACCENT)),
        Span::styled(" pause  ", Style::default().fg(palette::DIM)),
        Span::styled("E", Style::default().fg(palette::ACCENT)),
        Span::styled(" example  ", Style::default().fg(palette::DIM)),
        Span::styled("H", Style::default().fg(palette::ACCENT)),
        Span::styled(" help  ", Style::default().fg(palette::DIM)),
        Span::styled("Q", Style::default().fg(palette::ACCENT)),
        Span::styled(" quit", Style::default().fg(palette::DIM)),
    ];
    if let Some(msg) = &app.message {
        parts.push(Span::styled(
            format!("   ! {msg}"),
            Style::default().fg(palette::BAD),
        ));
    }
    frame.render_widget(
        Paragraph::new(Line::from(parts)).style(Style::default().bg(Color::Rgb(0x1B, 0x1F, 0x26))),
        area,
    );
}

fn draw_help(frame: &mut Frame, area: Rect) {
    let width = area.width.min(70);
    let height = area.height.min(18);
    let rect = Rect::new(
        area.x + (area.width.saturating_sub(width)) / 2,
        area.y + (area.height.saturating_sub(height)) / 2,
        width,
        height,
    );
    frame.render_widget(Clear, rect);
    let lines = vec![
        Line::from(Span::styled(
            "QVM-Lite keyboard help",
            Style::default()
                .fg(palette::ACCENT)
                .add_modifier(Modifier::BOLD),
        )),
        Line::from(""),
        Line::from("  R          Run the program (all queued shots)"),
        Line::from("  S          Step one instruction"),
        Line::from("  P          Pause / continue"),
        Line::from("  E          Switch to the next example program"),
        Line::from("  H  or  ?   Toggle this help"),
        Line::from("  B          Restart the current program"),
        Line::from("  ^ / v      Scroll the assembly panel"),
        Line::from("  T          Toggle compact trace"),
        Line::from("  Q  or Esc  Quit and restore the terminal"),
        Line::from(""),
        Line::from(Span::styled(
            "Every number shown comes from the real VM state.",
            Style::default().fg(palette::DIM),
        )),
        Line::from(Span::styled(
            "QVM-Lite is a classical state-vector simulator.",
            Style::default().fg(palette::DIM),
        )),
    ];
    frame.render_widget(
        Paragraph::new(lines)
            .block(panel("Help"))
            .style(Style::default().bg(Color::Rgb(0x12, 0x15, 0x1A))),
        rect,
    );
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::app::App;
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;

    fn render_at(app: &mut App, width: u16, height: u16) -> String {
        let backend = TestBackend::new(width, height);
        let mut terminal = Terminal::new(backend).unwrap();
        terminal.draw(|f| draw(f, app)).expect("draw must succeed");
        let buffer = terminal.backend().buffer().clone();
        let mut text = String::new();
        for y in 0..buffer.area.height {
            for x in 0..buffer.area.width {
                text.push_str(buffer[(x, y)].symbol());
            }
            text.push('\n');
        }
        text
    }

    #[test]
    fn renders_at_every_tier_size() {
        let mut app = App::load(None, Some(1)).unwrap();
        for (w, h) in [(140u16, 45u16), (100, 30), (80, 24), (50, 15), (20, 5)] {
            app.note_frame(w, h);
            let _ = render_at(&mut app, w, h);
        }
    }

    #[test]
    fn header_shows_project_version_and_status() {
        let mut app = App::load(None, Some(1)).unwrap();
        let text = render_at(&mut app, 120, 40);
        assert!(text.contains("QVM-Lite"), "{text}");
        assert!(text.contains(CRATE_VERSION), "{text}");
        assert!(text.contains("READY"), "{text}");
    }

    #[test]
    fn all_six_panels_are_titled_in_full_layout() {
        let mut app = App::load(None, Some(1)).unwrap();
        let text = render_at(&mut app, 140, 45);
        for title in [
            "Assembly",
            "Quantum State",
            "Measurement",
            "Execution Trace",
        ] {
            assert!(text.contains(title), "missing {title} in:\n{text}");
        }
        assert!(text.contains("step"));
        assert!(text.contains("quit"));
    }

    #[test]
    fn stepping_updates_state_panel() {
        let mut app = App::load(None, Some(1)).unwrap();
        // superposition: QALLOC q0, H q0, MEASURE q0, HALT
        app.handle_key(crate::app::Key::Step);
        app.handle_key(crate::app::Key::Step);
        let text = render_at(&mut app, 140, 45);
        // After H, both basis states must be visible with ~0.5 probability.
        assert!(text.contains("0.5000"), "{text}");
    }

    #[test]
    fn running_shows_real_measurement_counts() {
        let mut app = App::load(None, Some(3)).unwrap();
        app.set_shots(64);
        app.handle_key(crate::app::Key::Run);
        let text = render_at(&mut app, 140, 45);
        assert!(text.contains("shots"), "{text}");
        assert!(app.counts().total() > 0);
    }

    #[test]
    fn help_overlay_lists_keys() {
        let mut app = App::load(None, Some(1)).unwrap();
        app.handle_key(crate::app::Key::Help);
        let text = render_at(&mut app, 120, 40);
        assert!(text.contains("keyboard help"), "{text}");
        assert!(text.contains("Quit"), "{text}");
    }

    #[test]
    fn tiny_terminal_shows_a_message() {
        let mut app = App::load(None, Some(1)).unwrap();
        let text = render_at(&mut app, 20, 5);
        assert!(text.contains("too small"), "{text}");
    }
}
