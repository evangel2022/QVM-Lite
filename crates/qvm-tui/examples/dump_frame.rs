//! Renders the TUI to a headless buffer and prints it, so the layout can be
//! reviewed without a real terminal. Run with:
//!
//! ```sh
//! cargo run -p qvm-tui --example dump_frame
//! ```

use qvm_tui::App;

fn main() {
    let mut app = match App::load(None, Some(42)) {
        Ok(a) => a,
        Err(e) => {
            eprintln!("cannot load examples: {e}");
            return;
        }
    };
    // Step twice so the quantum-state panel has real data.
    app.handle_key(qvm_tui::app::Key::Step);
    app.handle_key(qvm_tui::app::Key::Step);
    // Run a few shots so the measurement panel has real counts.
    app.set_shots(64);
    app.handle_key(qvm_tui::app::Key::Run);

    let width = 120u16;
    let height = 38u16;
    let mut terminal = ratatui::Terminal::new(ratatui::backend::TestBackend::new(width, height))
        .expect("terminal");
    terminal
        .draw(|frame| qvm_tui::ui::draw(frame, &app))
        .expect("draw");
    let buffer = terminal.backend().buffer().clone();
    for y in 0..height {
        let mut line = String::new();
        for x in 0..width {
            line.push_str(buffer[(x, y)].symbol());
        }
        println!("{line}");
    }
}
