//! GUI-free rendering regression tests for the TUI.
//!
//! These lock in the fixes found during the V0.1.0 real-terminal acceptance run:
//!
//! 1. **Every glyph that is rendered into a panel must be one terminal cell
//!    wide.** Ratatui reports the *render cell* count from `unicode-width`, but
//!    real terminal hosts (Windows conhost / Windows Terminal) advance the
//!    cursor differently for East-Asian *ambiguous-width* glyphs such as
//!    `—`, `▶`, `→`, `↑`, `⚠`. That mismatch left stray characters behind when
//!    a longer line was replaced by a shorter one, and shifted every
//!    instruction line when the assembly cursor marker changed.
//! 2. Redrawing with different content must not leave residue in the buffer.

use qvm_tui::{layout, App};
use ratatui::backend::TestBackend;
use ratatui::Terminal;

fn dump(terminal: &Terminal<TestBackend>) -> Vec<String> {
    let buffer = terminal.backend().buffer().clone();
    let mut rows = Vec::new();
    for y in 0..buffer.area.height {
        let mut s = String::new();
        for x in 0..buffer.area.width {
            s.push_str(buffer[(x, y)].symbol());
        }
        rows.push(s);
    }
    rows
}

/// Glyphs that are safe in every terminal QVM-Lite targets.
fn is_single_cell(ch: char) -> bool {
    let cp = ch as u32;
    matches!(
        cp,
        0x20..=0x7E                    // printable ASCII
        | 0x00B2                       // SUPERSCRIPT TWO (used in "|a|^2")
        | 0x2500..=0x257F              // box drawing
        | 0x2580..=0x259F              // block elements (histogram bar)
        | 0x27E9                       // RIGHT ANGLE BRACKET (ket notation)
    )
}

#[test]
fn rendered_frames_contain_only_single_cell_glyphs() {
    let mut app = App::load(None, Some(42)).expect("load examples");
    // Exercise every panel with real data, then the help overlay.
    app.handle_key(qvm_tui::app::Key::NextExample); // bell
    app.handle_key(qvm_tui::app::Key::Step);
    app.handle_key(qvm_tui::app::Key::Run);

    for size in [(120u16, 30u16), (80, 24), (50, 15), (20, 5)] {
        let mut terminal = Terminal::new(TestBackend::new(size.0, size.1)).expect("terminal");
        terminal.draw(|f| qvm_tui::ui::draw(f, &app)).expect("draw");
        for row in dump(&terminal) {
            for ch in row.chars() {
                assert!(
                    is_single_cell(ch),
                    "non single-cell glyph U+{:04X} {ch:?} rendered at {:?}: {row:?}",
                    ch as u32,
                    size
                );
            }
        }
    }

    // Help overlay too.
    app.handle_key(qvm_tui::app::Key::Help);
    let mut terminal = Terminal::new(TestBackend::new(120, 30)).expect("terminal");
    terminal.draw(|f| qvm_tui::ui::draw(f, &app)).expect("draw");
    for row in dump(&terminal) {
        for ch in row.chars() {
            assert!(
                is_single_cell(ch),
                "non single-cell glyph U+{:04X} {ch:?} in help overlay",
                ch as u32
            );
        }
    }
}

#[test]
fn assembly_cursor_does_not_shift_instruction_columns() {
    let mut app = App::load(None, Some(1)).expect("load examples");
    // Step through the program so the cursor moves down the listing.
    let mut previous_instruction_column: Option<usize> = None;
    for _ in 0..4 {
        let mut terminal = Terminal::new(TestBackend::new(120, 30)).expect("terminal");
        terminal.draw(|f| qvm_tui::ui::draw(f, &app)).expect("draw");
        let rows = dump(&terminal);
        // The instruction column is where "QALLOC" starts on an assembly row.
        if let Some(row) = rows.iter().find(|r| r.contains("QALLOC")) {
            let col = row.find("QALLOC").expect("QALLOC");
            if let Some(prev) = previous_instruction_column {
                assert_eq!(col, prev, "instruction column moved: {row:?}");
            }
            previous_instruction_column = Some(col);
        }
        app.handle_key(qvm_tui::app::Key::Step);
    }
}

#[test]
fn redraw_with_shorter_content_leaves_no_residue() {
    // Render a "long" frame followed by a "short" one at the same size and
    // verify the second frame contains no characters from the first.
    let mut app = App::load(None, Some(42)).expect("load examples");
    app.handle_key(qvm_tui::app::Key::NextExample); // bell: "no measurements yet - press R to run"
    let mut terminal = Terminal::new(TestBackend::new(120, 30)).expect("terminal");
    terminal.draw(|f| qvm_tui::ui::draw(f, &app)).expect("draw");
    let before = dump(&terminal);
    assert!(before.iter().any(|r| r.contains("no measurements yet")));

    // Run: the measurement panel now shows a much shorter header line.
    app.handle_key(qvm_tui::app::Key::Run);
    terminal.draw(|f| qvm_tui::ui::draw(f, &app)).expect("draw");
    let after = dump(&terminal);
    assert!(!after.iter().any(|r| r.contains("no measurements yet")));
    // No stray tail of the previous line may survive on the measurement header.
    let header_row = after
        .iter()
        .find(|r| r.contains("outcome(s)"))
        .expect("measurement header");
    let tail = header_row.split("outcome(s)").nth(1).unwrap();
    assert!(
        tail.chars().all(|c| c == ' '
            || c == '\u{2502}'
            || c == '\u{250C}'
            || c == '\u{2510}'
            || c == '\u{2500}'),
        "residue after the measurement header: {header_row:?}"
    );
}

#[test]
fn every_layout_tier_renders_the_header() {
    let app = App::load(None, Some(1)).expect("load examples");
    for (w, h, _tier) in [
        (120u16, 30u16, layout::Tier::Full),
        (80, 24, layout::Tier::Compact),
        (50, 15, layout::Tier::Minimal),
        (20, 5, layout::Tier::Tiny),
    ] {
        let mut terminal = Terminal::new(TestBackend::new(w, h)).expect("terminal");
        terminal.draw(|f| qvm_tui::ui::draw(f, &app)).expect("draw");
        let frame = dump(&terminal).join("\n");
        assert!(frame.contains("QVM-Lite"), "no header at {w}x{h}");
    }
}
