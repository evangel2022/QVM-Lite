//! Terminal lifecycle: setup, event loop and guaranteed restoration.
//!
//! The terminal is restored in three ways:
//!
//! 1. normal exit (the event loop returns and `TerminalSession` is dropped);
//! 2. a panic, via the panic hook installed by [`TerminalSession::enter`];
//! 3. errors, which are propagated after restoring the terminal.
//!
//! Restoration is idempotent and best-effort (errors from `disable_raw_mode`
//! are ignored) so a broken terminal can never make the process hang in raw
//! mode.

use std::io::{self, Stdout};
use std::path::Path;

use crossterm::cursor::{Hide, Show};
use crossterm::event::{self, Event, KeyEventKind};
use crossterm::execute;
use crossterm::terminal::{
    disable_raw_mode, enable_raw_mode, EnterAlternateScreen, LeaveAlternateScreen,
};
use ratatui::backend::CrosstermBackend;
use ratatui::Terminal;

use crate::app::{App, KeyAction};
use crate::ui;

/// An active terminal session that restores the terminal when dropped.
pub struct TerminalSession {
    terminal: Terminal<CrosstermBackend<Stdout>>,
    restored: bool,
}

impl TerminalSession {
    /// Enter raw mode and the alternate screen.
    ///
    /// # Errors
    ///
    /// Returns the I/O error when the terminal cannot be configured.
    pub fn enter() -> io::Result<Self> {
        install_panic_hook();
        enable_raw_mode()?;
        let mut stdout = io::stdout();
        if let Err(e) = execute!(stdout, EnterAlternateScreen, Hide) {
            let _ = disable_raw_mode();
            return Err(e);
        }
        let backend = CrosstermBackend::new(stdout);
        let terminal = match Terminal::new(backend) {
            Ok(t) => t,
            Err(e) => {
                restore_terminal();
                return Err(e);
            }
        };
        Ok(Self {
            terminal,
            restored: false,
        })
    }

    /// Access the underlying terminal (tests and rendering).
    pub fn terminal(&mut self) -> &mut Terminal<CrosstermBackend<Stdout>> {
        &mut self.terminal
    }

    /// Draw one frame.
    ///
    /// # Errors
    ///
    /// Propagates terminal I/O errors.
    pub fn draw(&mut self, app: &mut App) -> io::Result<()> {
        let size = self.terminal.size()?;
        app.note_frame(size.width, size.height);
        self.terminal.draw(|frame| ui::draw(frame, app))?;
        Ok(())
    }

    /// Restore the terminal exactly once.
    pub fn restore(&mut self) {
        if self.restored {
            return;
        }
        self.restored = true;
        let _ = self.terminal.show_cursor();
        restore_terminal();
    }
}

impl Drop for TerminalSession {
    fn drop(&mut self) {
        self.restore();
    }
}

/// Best-effort terminal restoration (safe to call from a panic hook).
pub fn restore_terminal() {
    // Ignore errors: there is nothing useful to do if the tty has gone away.
    let _ = disable_raw_mode();
    let _ = execute!(io::stdout(), LeaveAlternateScreen, Show);
}

fn install_panic_hook() {
    // Chain to the previous hook so the panic message is still printed.
    let previous = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        restore_terminal();
        previous(info);
    }));
}

/// Run the TUI until the user quits.
///
/// # Errors
///
/// Returns an error when the terminal cannot be configured or a draw fails.
/// In both cases the terminal has already been restored.
pub fn run(mut app: App) -> io::Result<()> {
    let mut session = TerminalSession::enter()?;
    let result = event_loop(&mut session, &mut app);
    session.restore();
    result
}

fn event_loop(session: &mut TerminalSession, app: &mut App) -> io::Result<()> {
    loop {
        app.tick();
        session.draw(app)?;
        if event::poll(std::time::Duration::from_millis(16))? {
            match event::read()? {
                Event::Key(key) if key.kind == KeyEventKind::Press => {
                    let logical = App::translate_key(&key);
                    if app.handle_key(logical) == KeyAction::Quit {
                        return Ok(());
                    }
                }
                // Resize events need no special handling: `draw` reads the new
                // size on every frame. Other events are irrelevant here.
                _ => {}
            }
        }
    }
}

/// Entry point used by `qvm tui`.
///
/// # Errors
///
/// Returns a message describing why the TUI could not run (terminal problems,
/// unreadable program, assembly errors).
pub fn run_cli(path: Option<&Path>, seed: Option<u64>) -> Result<(), String> {
    let app = App::load(path, seed)?;
    run(app).map_err(|e| format!("terminal error: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;
    use ratatui::backend::TestBackend;

    #[test]
    fn restoration_is_idempotent() {
        // Exercised without a real terminal: `restore_terminal` must not panic
        // even when no session was entered.
        restore_terminal();
        restore_terminal();
    }

    #[test]
    fn session_with_test_backend_draws() {
        // Construct a session-like harness around TestBackend to prove the draw
        // path works headlessly.
        let app = App::load(None, Some(1)).unwrap();
        let mut terminal = Terminal::new(TestBackend::new(100, 30)).unwrap();
        terminal.draw(|f| ui::draw(f, &app)).unwrap();
        terminal.draw(|f| ui::draw(f, &app)).unwrap();
        assert_eq!(app.frames, 0); // note_frame is only called by TerminalSession
    }
}
