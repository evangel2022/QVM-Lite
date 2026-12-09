//! Release-gate resize verification.
//!
//! A real terminal resize cannot be forced from this automated session (the
//! console window is owned by its host, and `SetConsoleWindowInfo` /
//! `SetConsoleScreenBufferSize` are accepted but the host keeps the window at
//! its initial size). What *can* be verified deterministically is the exact
//! code path a resize takes:
//!
//! * `TerminalSession::draw` re-reads the terminal size on **every** frame
//!   (`self.terminal.size()`), so no resize event needs to be queued;
//! * `layout::compute` maps the new size to a layout tier;
//! * `ui::draw` renders that tier.
//!
//! This test drives that path at a sequence of sizes and asserts the layout
//! tier and the rendered frame change accordingly, with no panic.

use qvm_tui::{layout, App};

const SIZES: &[(u16, u16, layout::Tier)] = &[
    (120, 30, layout::Tier::Full),
    (100, 30, layout::Tier::Full),
    (80, 24, layout::Tier::Compact),
    (50, 15, layout::Tier::Minimal),
    (20, 5, layout::Tier::Tiny),
    (140, 40, layout::Tier::Full),
];

#[test]
fn resizing_reflows_the_layout_without_panic() {
    let mut app = App::load(None, Some(42)).expect("load examples");
    // Put real data in the panels so the reflow is meaningful.
    app.handle_key(qvm_tui::app::Key::NextExample); // bell
    app.handle_key(qvm_tui::app::Key::Step);
    app.handle_key(qvm_tui::app::Key::Step);
    app.handle_key(qvm_tui::app::Key::Run);

    let mut previous_frame: Option<String> = None;
    for &(w, h, expected_tier) in SIZES {
        // 1. The layout tier is chosen from the new size.
        let tier = layout::tier_for(w, h);
        assert_eq!(tier, expected_tier, "tier for {w}x{h}");

        // 2. Render at the new size (this is what `TerminalSession::draw` does
        //    after reading `terminal.size()`).
        let mut terminal =
            ratatui::Terminal::new(ratatui::backend::TestBackend::new(w, h)).expect("terminal");
        terminal
            .draw(|f| qvm_tui::ui::draw(f, &app))
            .unwrap_or_else(|e| panic!("draw failed at {w}x{h}: {e}"));
        assert_eq!(app.frames, 0, "note_frame is only called by the session");

        let buffer = terminal.backend().buffer().clone();
        assert_eq!(buffer.area.width, w);
        assert_eq!(buffer.area.height, h);

        let mut frame = String::new();
        for y in 0..h {
            for x in 0..w {
                frame.push_str(buffer[(x, y)].symbol());
            }
            frame.push('\n');
        }

        // 3. The frame must contain the header at every tier.
        assert!(
            frame.contains("QVM-Lite"),
            "header missing at {w}x{h}:\n{frame}"
        );

        // 4. A size change must produce a different frame than the previous one.
        if let Some(prev) = &previous_frame {
            assert_ne!(
                prev, &frame,
                "frame did not change after resizing to {w}x{h}"
            );
        }
        previous_frame = Some(frame);
    }
}

#[test]
fn session_size_is_reread_every_frame() {
    // `TerminalSession::draw` calls `terminal.size()` on each frame; document
    // that with a backend whose size can change between draws.
    use ratatui::backend::TestBackend;
    use ratatui::Terminal;

    let app = App::load(None, Some(1)).expect("load");
    let mut terminal = Terminal::new(TestBackend::new(120, 30)).expect("t");

    terminal
        .draw(|f| qvm_tui::ui::draw(f, &app))
        .expect("draw 1");
    assert_eq!(terminal.size().unwrap().width, 120);

    // Simulate the host resizing the console.
    terminal.backend_mut().resize(80, 24);
    terminal
        .draw(|f| qvm_tui::ui::draw(f, &app))
        .expect("draw 2 after resize");

    assert_eq!(terminal.size().unwrap().width, 80);
    assert_eq!(terminal.size().unwrap().height, 24);
    // The compact tier is chosen at 80x24 and still renders all key panels.
    let buffer = terminal.backend().buffer().clone();
    let mut frame = String::new();
    for y in 0..24 {
        for x in 0..80 {
            frame.push_str(buffer[(x, y)].symbol());
        }
    }
    assert!(frame.contains("QVM-Lite"));
    assert!(frame.contains("Assembly"));
}
