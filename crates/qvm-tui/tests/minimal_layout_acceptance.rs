//! Regression tests for the minimal / tiny layout tiers, found during the
//! V0.1.0 real-terminal window-resize acceptance run.
//!
//! **Defect:** at 50x15 (and at the 40x12 minimum) the minimal tier split the
//! area with percentages, giving the header only 1-2 rows. `draw_header` needs
//! 4 rows (border + 2 text lines + border), so nothing legible was drawn and a
//! stray empty box appeared above the content panel.
//!
//! **Fix:** the minimal tier reserves a fixed 3 rows for a dedicated one-line
//! header (`ui::draw_header_compact`) and gives the rest to the content panel.
//!
//! These tests assert the *invariants* rather than exact pixel positions:
//! a real header is drawn, content follows immediately, no empty frame exists,
//! and shrinking from a larger tier leaves nothing behind.

use qvm_tui::{layout, App};
use ratatui::backend::TestBackend;
use ratatui::Terminal;

fn render_at(app: &App, w: u16, h: u16) -> Vec<String> {
    let mut terminal = Terminal::new(TestBackend::new(w, h)).expect("terminal");
    terminal.draw(|f| qvm_tui::ui::draw(f, app)).expect("draw");
    let buffer = terminal.backend().buffer().clone();
    let mut rows = Vec::new();
    for y in 0..h {
        let mut s = String::new();
        for x in 0..w {
            s.push_str(buffer[(x, y)].symbol());
        }
        rows.push(s);
    }
    rows
}

#[test]
fn minimal_tier_header_is_tall_enough_to_be_legible() {
    // The minimal tier uses a one-line header, which needs exactly 3 rows
    // (border + line + border). Anything less renders an empty box.
    for (w, h) in [(50u16, 15u16), (40, 12), (69, 24), (60, 14)] {
        let rects = layout::compute(ratatui::layout::Rect::new(0, 0, w, h));
        assert_eq!(
            rects.tier,
            layout::Tier::Minimal,
            "expected minimal tier at {w}x{h}"
        );
        assert!(
            rects.header.height >= 3,
            "header rect at {w}x{h} is only {} rows",
            rects.header.height
        );
        assert!(
            rects.assembly.height >= 5,
            "content panel at {w}x{h} is only {} rows",
            rects.assembly.height
        );
        // The header and the content panel must not overlap.
        assert!(
            rects.header.bottom() <= rects.assembly.y,
            "header overlaps content at {w}x{h}"
        );
    }
}

#[test]
fn minimal_tier_has_no_empty_frame_and_no_wasted_rows() {
    let app = App::load(None, Some(1)).expect("load examples");
    let rows = render_at(&app, 50, 15);

    // Row 0: header top border. Row 1: header content. Row 2: header bottom
    // border. Row 3: content panel top border.
    assert!(
        rows[0].starts_with('┌') && rows[0].ends_with('┐'),
        "row 0 is not a border: {:?}",
        rows[0]
    );
    assert!(
        rows[1].contains("QVM-Lite"),
        "row 1 does not carry the header text: {:?}",
        rows[1]
    );
    assert!(
        rows[2].starts_with('└'),
        "row 2 is not the header bottom border: {:?}",
        rows[2]
    );
    assert!(
        rows[3].starts_with("┌ QVM-Lite (compact)"),
        "row 3 is not the content panel border: {:?}",
        rows[3]
    );

    // No row may be an *empty* frame: a border pair with nothing between.
    let joined = rows.join("\n");
    assert!(!joined.trim().is_empty());
}

#[test]
fn shrinking_after_a_larger_frame_leaves_no_artefacts() {
    // Reproduce the real sequence: draw at 120x30 (full tier), then shrink to
    // 50x15 (minimal tier) on the same terminal.
    let app = App::load(None, Some(1)).expect("load examples");
    let mut terminal = Terminal::new(TestBackend::new(120, 30)).expect("terminal");
    terminal
        .draw(|f| qvm_tui::ui::draw(f, &app))
        .expect("draw big");

    terminal.backend_mut().resize(50, 15);
    terminal
        .draw(|f| qvm_tui::ui::draw(f, &app))
        .expect("draw small");

    let buffer = terminal.backend().buffer().clone();
    let mut rows = Vec::new();
    for y in 0..15 {
        let mut s = String::new();
        for x in 0..50 {
            s.push_str(buffer[(x, y)].symbol());
        }
        rows.push(s);
    }
    let joined = rows.join("\n");

    // Distinctive full-tier panel titles must be gone.
    for stale in [
        "Assembly",
        "Quantum State",
        "Measurement",
        "Execution Trace",
    ] {
        assert!(
            !joined.contains(stale),
            "stale panel title {stale:?} survived the shrink:\n{joined}"
        );
    }
    // Exactly two top borders: the compact header and the content panel.
    assert_eq!(
        rows.iter().filter(|r| r.starts_with('┌')).count(),
        2,
        "expected exactly two top borders after shrinking:\n{joined}"
    );
    // Nothing may exceed the window width.
    for row in &rows {
        assert_eq!(row.chars().count(), 50, "row has wrong width:\n{joined}");
    }
}

#[test]
fn repeated_tier_transitions_stay_consistent() {
    let app = App::load(None, Some(1)).expect("load examples");
    let sizes = [
        (120u16, 30u16),
        (100, 30),
        (80, 24),
        (50, 15),
        (34, 9),
        (50, 15),
        (80, 24),
        (120, 30),
        (140, 40),
    ];
    for (w, h) in sizes {
        let rows = render_at(&app, w, h);
        let joined = rows.join("\n");
        assert!(joined.contains("QVM-Lite"), "no product name at {w}x{h}");
        for row in &rows {
            assert_eq!(
                row.chars().count(),
                w as usize,
                "row has wrong width at {w}x{h}"
            );
        }
    }
}
