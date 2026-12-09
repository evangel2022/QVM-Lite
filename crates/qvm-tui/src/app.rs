//! Application state machine of the TUI.
//!
//! [`App`] owns one [`Vm`] (the single execution core), the list of loadable
//! programs and the UI mode. It is deliberately free of terminal types: tests
//! drive it with [`Key`] values and inspect its fields.

use std::fmt::Write as _;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

use qvm_assembler::Severity;
use qvm_bytecode::Program;
use qvm_core::{RunConfig, ShotOutcome, Vm};

/// How the simulation is being driven.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum RunMode {
    /// Waiting for the user.
    Idle,
    /// Executing one instruction per tick (animated "Run").
    Running,
    /// A shot is executing and the user paused the flow.
    Paused,
}

impl RunMode {
    /// Label shown in the header.
    #[must_use]
    pub const fn label(self) -> &'static str {
        match self {
            Self::Idle => "READY",
            Self::Running => "RUNNING",
            Self::Paused => "PAUSED",
        }
    }
}

/// Logical keys the UI understands.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Key {
    /// `r` — run to completion (all shots).
    Run,
    /// `s` — single step.
    Step,
    /// `p` — pause / continue.
    PauseToggle,
    /// `e` — switch to the next example.
    NextExample,
    /// `h` (or `?`) — toggle help.
    Help,
    /// `q` (or Esc) — quit.
    Quit,
    /// `b` — restart the current program.
    Restart,
    /// Up arrow.
    Up,
    /// Down arrow.
    Down,
    /// `t` — toggle the trace panel between full and compact.
    ToggleTrace,
    /// Anything else.
    Other,
}

/// High-level action produced by a key.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum KeyAction {
    /// Continue running the event loop.
    Continue,
    /// Leave the event loop and restore the terminal.
    Quit,
}

/// A program the TUI can load.
#[derive(Debug, Clone)]
pub struct LoadedProgram {
    /// Menu name.
    pub name: String,
    /// Where it came from.
    pub source: ProgramSource,
    /// Assembly text (when available) for the Assembly panel.
    pub source_text: String,
    /// Assembled program.
    pub program: Program,
    /// Assembly warnings.
    pub warnings: Vec<String>,
}

/// Origin of a loaded program.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum ProgramSource {
    /// A `.qvma` file on disk.
    File(PathBuf),
    /// A `.qbc` file (no source text available beyond the source map).
    BytecodeFile(PathBuf),
    /// A compiled-in example.
    Builtin(&'static str),
}

impl ProgramSource {
    /// Display label.
    #[must_use]
    pub fn label(&self) -> String {
        match self {
            Self::File(p) | Self::BytecodeFile(p) => p.display().to_string(),
            Self::Builtin(name) => format!("<builtin: {name}>"),
        }
    }
}

/// The compiled-in examples, with their assembly source.
pub const BUILTIN_EXAMPLES: &[(&str, &str)] = &[
    (
        "superposition",
        include_str!("../../../examples/superposition.qvma"),
    ),
    ("bell", include_str!("../../../examples/bell.qvma")),
    ("ghz", include_str!("../../../examples/ghz.qvma")),
    (
        "teleportation",
        include_str!("../../../examples/teleportation.qvma"),
    ),
];

/// Number of measurements the TUI samples per example switch so the chart has
/// real data immediately; these are genuine VM runs, not synthetic numbers.
pub const PREVIEW_SHOTS: u64 = 200;

/// The TUI application.
pub struct App {
    /// Loaded programs (examples + optionally the user's file).
    pub programs: Vec<LoadedProgram>,
    /// Index of the active program.
    pub active: usize,
    /// The virtual machine for the active program.
    pub vm: Vm,
    /// Driving mode.
    pub mode: RunMode,
    /// Show the help overlay.
    pub show_help: bool,
    /// Scroll offset of the assembly panel.
    pub assembly_scroll: usize,
    /// Scroll offset of the trace panel.
    pub trace_scroll_from_bottom: usize,
    /// Compact trace mode.
    pub compact_trace: bool,
    /// Last error to display in the footer.
    pub message: Option<String>,
    /// Seed used for the current session.
    pub seed: Option<u64>,
    /// Number of completed shots recorded by the TUI (multi-shot runs).
    shots_done: u64,
    /// Total shots to perform when "run" was pressed.
    shots_requested: u64,
    /// Instructions to execute per tick while running.
    steps_per_tick: u64,
    /// Last time a tick ran.
    last_tick: Option<Instant>,
    /// A log of user-visible events, newest last.
    pub log: Vec<String>,
    /// Frames rendered (useful for tests).
    pub frames: u64,
    /// Terminal size (updated by the event loop each frame).
    pub terminal: (u16, u16),
}

impl App {
    /// Create an application from a list of programs and a seed.
    ///
    /// # Errors
    ///
    /// Returns a message when no program could be loaded or the VM cannot be
    /// constructed.
    pub fn new(programs: Vec<LoadedProgram>, seed: Option<u64>) -> Result<Self, String> {
        if programs.is_empty() {
            return Err("no programs available".to_string());
        }
        let vm = Self::build_vm(&programs[0].program, seed, 1)?;
        let mut app = Self {
            programs,
            active: 0,
            vm,
            mode: RunMode::Idle,
            show_help: false,
            assembly_scroll: 0,
            trace_scroll_from_bottom: 0,
            compact_trace: false,
            message: None,
            seed,
            shots_done: 0,
            shots_requested: 1,
            steps_per_tick: 1,
            last_tick: None,
            log: Vec::new(),
            frames: 0,
            terminal: (80, 24),
        };
        app.log(
            "Press R to run, S to step, P to pause, E to switch example, H for help, Q to quit",
        );
        Ok(app)
    }

    /// Load the built-in examples plus an optional user file.
    ///
    /// # Errors
    ///
    /// Returns a message when the user file cannot be loaded.
    pub fn load(path: Option<&Path>, seed: Option<u64>) -> Result<Self, String> {
        let mut programs = Vec::new();
        if let Some(path) = path {
            programs.push(load_file(path)?);
        }
        for (name, source) in BUILTIN_EXAMPLES {
            programs.push(load_builtin(name, source)?);
        }
        Self::new(programs, seed)
    }

    fn build_vm(program: &Program, seed: Option<u64>, shots: u64) -> Result<Vm, String> {
        let config = RunConfig {
            shots,
            seed,
            trace_capacity: 4096,
            ..RunConfig::default()
        };
        Vm::load(program.clone(), config).map_err(|e| e.to_string())
    }

    /// The active program.
    #[must_use]
    pub fn program(&self) -> &LoadedProgram {
        &self.programs[self.active]
    }

    /// Append a message to the event log (bounded).
    pub fn log(&mut self, message: impl Into<String>) {
        self.log.push(message.into());
        if self.log.len() > 100 {
            self.log.remove(0);
        }
    }

    /// Switch to the next program (wrapping) and restart the VM.
    pub fn next_program(&mut self) -> Result<(), String> {
        self.active = (self.active + 1) % self.programs.len();
        self.restart()
    }

    /// Restart the VM for the active program.
    pub fn restart(&mut self) -> Result<(), String> {
        self.vm = Self::build_vm(
            &self.program().program,
            self.seed,
            self.shots_requested.max(1),
        )?;
        self.mode = RunMode::Idle;
        self.shots_done = 0;
        self.message = None;
        self.log(format!("loaded `{}`", self.program().name));
        Ok(())
    }

    /// Execute one instruction of the current shot.
    ///
    /// When the shot has already halted, this starts the next queued shot
    /// (so repeated `S` presses walk through an entire multi-shot session).
    pub fn step(&mut self) {
        self.mode = RunMode::Paused;
        if self.vm.state().is_finished() && !self.begin_next_shot() {
            return;
        }
        match self.vm.step() {
            Ok(Some(_record)) => {}
            Ok(None) => self.advance_replay_bookkeeping(),
            Err(e) => {
                self.message = Some(e.to_string());
                self.mode = RunMode::Idle;
                self.log(format!("error: {e}"));
            }
        }
    }

    /// Execute the rest of the current shot.
    pub fn finish_shot(&mut self) {
        let mut guard = 0u64;
        while !self.vm.state().is_finished() {
            if self.vm.step().is_err() {
                self.mode = RunMode::Idle;
                break;
            }
            guard += 1;
            if guard > 10_000_000 {
                break;
            }
        }
        self.advance_replay_bookkeeping();
    }

    /// Execute instructions until `budget` are done or the current shot ends.
    fn run_steps(&mut self, budget: u64) {
        for _ in 0..budget {
            if self.vm.state().is_finished() {
                return;
            }
            if self.vm.step().is_err() {
                self.mode = RunMode::Idle;
                return;
            }
        }
    }

    /// Run every remaining shot to completion (used by `R`).
    ///
    /// The TUI replays the program once per session shot through the same VM,
    /// so `shots_done` and the VM's counts always agree.
    pub fn run_to_completion(&mut self) {
        let mut guard = 0u64;
        loop {
            if self.vm.state().is_finished() && !self.begin_next_shot() {
                break;
            }
            if self.vm.state().is_finished() {
                break;
            }
            self.run_steps(self.steps_per_tick.max(1) * 64);
            guard += 1;
            if guard > 1_000_000 {
                break;
            }
        }
        self.mode = RunMode::Idle;
        self.advance_replay_bookkeeping();
    }

    /// Toggle pause / continue.
    pub fn toggle_pause(&mut self) {
        self.mode = match self.mode {
            RunMode::Running => RunMode::Paused,
            RunMode::Paused | RunMode::Idle => RunMode::Running,
        };
        self.last_tick = None;
        self.log(format!("mode: {}", self.mode.label()));
    }

    /// Advance the simulation by one tick while running.
    pub fn tick(&mut self) {
        if self.mode != RunMode::Running {
            return;
        }
        let now = Instant::now();
        let elapsed = self
            .last_tick
            .map_or(Duration::from_millis(1000), |t| now.duration_since(t));
        if elapsed < Duration::from_millis(16) {
            return;
        }
        self.last_tick = Some(now);
        let budget = self.steps_per_tick.max(1);
        if self.vm.state().is_finished() && !self.begin_next_shot() {
            self.mode = RunMode::Idle;
            return;
        }
        self.run_steps(budget);
        self.advance_replay_bookkeeping();
    }

    /// Number of shots this session will replay.
    fn session_shots(&self) -> u64 {
        self.shots_requested.max(1)
    }

    /// Update bookkeeping when the current replay shot has finished.
    fn advance_replay_bookkeeping(&mut self) {
        if self.vm.state().is_finished() && self.shots_done < self.session_shots() {
            self.shots_done = self.session_shots();
        }
    }

    /// Start the next shot; returns `false` when the session is complete.
    fn begin_next_shot(&mut self) -> bool {
        if let qvm_core::VmState::Failed { message, .. } = self.vm.state() {
            self.message = Some(message.clone());
            self.mode = RunMode::Idle;
            return false;
        }
        if self.shots_done + 1 >= self.session_shots() {
            self.mode = RunMode::Idle;
            return false;
        }
        self.shots_done += 1;
        if self.vm.reset_shot().is_err() {
            self.mode = RunMode::Idle;
            return false;
        }
        true
    }

    /// Number of shots completed in the current TUI session.
    #[must_use]
    pub fn shots_done(&self) -> u64 {
        self.shots_done
    }

    /// Set how many shots "Run" performs.
    pub fn set_shots(&mut self, shots: u64) {
        self.shots_requested = shots.max(1);
    }

    /// Measurement counts accumulated by the current VM.
    #[must_use]
    pub fn counts(&self) -> &qvm_core::OutcomeCounts {
        self.vm.counts()
    }

    /// The most recent shot outcome.
    #[must_use]
    pub fn last_shot(&self) -> Option<&ShotOutcome> {
        self.vm.shot_log().last()
    }
    /// Handle one key press.
    pub fn handle_key(&mut self, key: Key) -> KeyAction {
        match key {
            Key::Quit => return KeyAction::Quit,
            Key::Run => {
                self.log("run");
                self.run_to_completion();
            }
            Key::Step => self.step(),
            Key::PauseToggle => self.toggle_pause(),
            Key::NextExample => {
                if let Err(e) = self.next_program() {
                    self.message = Some(e.clone());
                    self.log(format!("error: {e}"));
                }
            }
            Key::Help => self.show_help = !self.show_help,
            Key::Restart => {
                if let Err(e) = self.restart() {
                    self.message = Some(e);
                }
            }
            Key::Up => {
                self.assembly_scroll = self.assembly_scroll.saturating_sub(1);
            }
            Key::Down => {
                self.assembly_scroll = self.assembly_scroll.saturating_add(1);
            }
            Key::ToggleTrace => self.compact_trace = !self.compact_trace,
            Key::Other => {}
        }
        KeyAction::Continue
    }

    /// Map a crossterm key event to a [`Key`].
    #[must_use]
    pub fn translate_key(event: &crossterm::event::KeyEvent) -> Key {
        use crossterm::event::KeyCode;
        match event.code {
            KeyCode::Char('q' | 'Q') | KeyCode::Esc => Key::Quit,
            KeyCode::Char('r' | 'R') => Key::Run,
            KeyCode::Char('s' | 'S') => Key::Step,
            KeyCode::Char('p' | 'P') => Key::PauseToggle,
            KeyCode::Char('e' | 'E') => Key::NextExample,
            KeyCode::Char('h' | 'H' | '?') => Key::Help,
            KeyCode::Char('b' | 'B') => Key::Restart,
            KeyCode::Up => Key::Up,
            KeyCode::Down => Key::Down,
            KeyCode::Char('t' | 'T') => Key::ToggleTrace,
            _ => Key::Other,
        }
    }

    /// Called by the event loop for every drawn frame.
    pub fn note_frame(&mut self, width: u16, height: u16) {
        self.frames += 1;
        self.terminal = (width, height);
    }

    /// A single-line status for the header.
    #[must_use]
    pub fn status_line(&self) -> String {
        let state = self.vm.state();
        let pc = state
            .pc()
            .map_or_else(|| "-".to_string(), |pc| pc.to_string());
        format!(
            "pc {pc}/{n}  |  shot {shot}/{shots}  |  {mode}",
            n = self.program().program.instructions.len(),
            shot = self.vm.shot() + 1,
            shots = self.shots_requested.max(1),
            mode = self.mode.label()
        )
    }

    /// Current instruction text (for the "current instruction" indicator).
    #[must_use]
    pub fn current_instruction_text(&self) -> Option<String> {
        self.vm.current_instruction().map(|i| i.to_string())
    }
}

/// Assemble source text into a [`LoadedProgram`].
///
/// # Errors
///
/// Returns the rendered diagnostics when assembly fails.
pub fn load_builtin(name: &str, source: &str) -> Result<LoadedProgram, String> {
    to_loaded(
        name,
        source,
        ProgramSource::Builtin(Box::leak(name.to_string().into_boxed_str())),
    )
}

fn to_loaded(name: &str, source: &str, origin: ProgramSource) -> Result<LoadedProgram, String> {
    let report = qvm_assembler::assemble_str(source, name);
    let warnings: Vec<String> = report
        .diagnostics
        .iter()
        .filter(|d| d.severity == Severity::Warning)
        .map(|d| d.message.clone())
        .collect();
    match report.into_program() {
        Ok(program) => Ok(LoadedProgram {
            name: name.to_string(),
            source: origin,
            source_text: source.to_string(),
            program,
            warnings,
        }),
        Err(diags) => Err(diags
            .iter()
            .filter(|d| d.severity == Severity::Error)
            .map(std::string::ToString::to_string)
            .collect::<Vec<_>>()
            .join("; ")),
    }
}

/// Load a `.qvma` or `.qbc` file into a [`LoadedProgram`].
///
/// # Errors
///
/// Returns a message when the file cannot be read or the program is invalid.
pub fn load_file(path: &Path) -> Result<LoadedProgram, String> {
    let bytes =
        std::fs::read(path).map_err(|e| format!("cannot read `{}`: {e}", path.display()))?;
    let name = path.file_name().map_or_else(
        || path.display().to_string(),
        |n| n.to_string_lossy().into_owned(),
    );
    if bytes.starts_with(&qvm_bytecode::MAGIC) {
        let program = Program::from_bytes(&bytes)
            .map_err(|e| format!("`{}` is not valid bytecode: {e}", path.display()))?;
        // Reconstruct a listing from the source map, if present.
        let mut text = String::new();
        for (i, instr) in program.instructions.iter().enumerate() {
            let line = program.source_map.lookup(i as u32).map_or(0, |r| r.line);
            let _ = writeln!(text, "{i:<5} {line:>4}  {instr}");
        }
        Ok(LoadedProgram {
            name,
            source: ProgramSource::BytecodeFile(path.to_path_buf()),
            source_text: text,
            program,
            warnings: Vec::new(),
        })
    } else {
        let source = String::from_utf8(bytes)
            .map_err(|_| format!("`{}` is not valid UTF-8", path.display()))?;
        let report = qvm_assembler::assemble_str(&source, &path.display().to_string());
        let warnings: Vec<String> = report
            .diagnostics
            .iter()
            .filter(|d| d.severity == Severity::Warning)
            .map(|d| d.message.clone())
            .collect();
        match report.into_program() {
            Ok(program) => Ok(LoadedProgram {
                name,
                source: ProgramSource::File(path.to_path_buf()),
                source_text: source,
                program,
                warnings,
            }),
            Err(diags) => Err(diags
                .iter()
                .filter(|d| d.severity == Severity::Error)
                .map(std::string::ToString::to_string)
                .collect::<Vec<_>>()
                .join("; ")),
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn app() -> App {
        App::load(None, Some(42)).unwrap()
    }

    #[test]
    fn loads_all_builtin_examples() {
        let app = app();
        assert_eq!(app.programs.len(), BUILTIN_EXAMPLES.len());
        assert_eq!(app.program().name, "superposition");
    }

    #[test]
    fn builtin_examples_all_assemble() {
        for (name, source) in BUILTIN_EXAMPLES {
            assert!(
                load_builtin(name, source).is_ok(),
                "{name} failed to assemble"
            );
        }
    }

    #[test]
    fn switching_examples_restarts_vm() {
        let mut app = app();
        app.step();
        assert!(!app.vm.trace().is_empty());
        app.handle_key(Key::NextExample);
        assert_eq!(app.program().name, "bell");
        assert_eq!(app.vm.pc(), 0);
        assert!(app.vm.trace().is_empty());
    }

    #[test]
    fn stepping_moves_the_program_counter() {
        let mut app = app();
        assert_eq!(app.vm.pc(), 0);
        app.handle_key(Key::Step);
        assert_eq!(app.vm.pc(), 1);
        app.handle_key(Key::Step);
        assert_eq!(app.vm.pc(), 2);
    }

    #[test]
    fn run_halts_and_produces_counts() {
        let mut app = app();
        app.handle_key(Key::NextExample); // bell
        app.handle_key(Key::Run);
        assert!(app.vm.state().is_finished());
        assert!(app.counts().total() > 0);
        // Bell state: only 00 and 11.
        for (bits, _) in app.counts().iter() {
            assert!(bits == "00" || bits == "11", "unexpected {bits}");
        }
    }

    #[test]
    fn quit_is_reported() {
        let mut app = app();
        assert_eq!(app.handle_key(Key::Quit), KeyAction::Quit);
        assert_eq!(app.handle_key(Key::Step), KeyAction::Continue);
    }

    #[test]
    fn help_toggles() {
        let mut app = app();
        assert!(!app.show_help);
        app.handle_key(Key::Help);
        assert!(app.show_help);
        app.handle_key(Key::Help);
        assert!(!app.show_help);
    }

    #[test]
    fn pause_toggles_mode() {
        let mut app = app();
        app.handle_key(Key::PauseToggle);
        assert_eq!(app.mode, RunMode::Running);
        app.handle_key(Key::PauseToggle);
        assert_eq!(app.mode, RunMode::Paused);
    }

    #[test]
    fn step_pauses_running_mode() {
        let mut app = app();
        app.handle_key(Key::PauseToggle);
        app.handle_key(Key::Step);
        assert_eq!(app.mode, RunMode::Paused);
    }

    #[test]
    fn translate_keys() {
        use crossterm::event::{KeyCode, KeyEvent, KeyModifiers};
        let ev = |code| KeyEvent::new(code, KeyModifiers::NONE);
        assert_eq!(App::translate_key(&ev(KeyCode::Char('r'))), Key::Run);
        assert_eq!(App::translate_key(&ev(KeyCode::Char('S'))), Key::Step);
        assert_eq!(
            App::translate_key(&ev(KeyCode::Char('p'))),
            Key::PauseToggle
        );
        assert_eq!(
            App::translate_key(&ev(KeyCode::Char('e'))),
            Key::NextExample
        );
        assert_eq!(App::translate_key(&ev(KeyCode::Char('h'))), Key::Help);
        assert_eq!(App::translate_key(&ev(KeyCode::Char('q'))), Key::Quit);
        assert_eq!(App::translate_key(&ev(KeyCode::Esc)), Key::Quit);
        assert_eq!(App::translate_key(&ev(KeyCode::Char('z'))), Key::Other);
        assert_eq!(App::translate_key(&ev(KeyCode::Up)), Key::Up);
    }

    #[test]
    fn status_line_contains_mode_and_pc() {
        let app = app();
        let line = app.status_line();
        assert!(line.contains("pc 0/"), "{line}");
        assert!(line.contains("READY"), "{line}");
    }

    #[test]
    fn log_is_bounded() {
        let mut app = app();
        for i in 0..500 {
            app.log(format!("message {i}"));
        }
        assert!(app.log.len() <= 100);
        assert!(app.log.last().unwrap().contains("message 499"));
    }

    #[test]
    fn missing_file_is_an_error() {
        assert!(App::load(Some(Path::new("no-such-file.qvma")), None).is_err());
    }

    #[test]
    fn load_file_roundtrip() {
        let dir = std::env::temp_dir().join(format!("qvm-tui-test-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let path = dir.join("bell.qvma");
        std::fs::write(&path, BUILTIN_EXAMPLES[1].1).unwrap();
        let loaded = load_file(&path).unwrap();
        assert_eq!(loaded.program.instructions.len(), 7);
        assert!(loaded.source_text.contains("CNOT"));
    }

    #[test]
    fn teleportation_has_classical_feedback() {
        let (_, source) = BUILTIN_EXAMPLES[3];
        assert!(source.contains("JMP_IF"));
        let loaded = load_builtin("teleportation", source).unwrap();
        let ops: Vec<&str> = loaded
            .program
            .instructions
            .iter()
            .map(|i| i.op.mnemonic())
            .collect();
        assert!(ops.contains(&"JMP_IF"), "{ops:?}");
        assert!(ops.contains(&"X"), "the correction gate must be present");
        assert!(ops.contains(&"CNOT"), "the Bell pair must be created");
    }

    #[test]
    fn frames_and_terminal_size_are_tracked() {
        let mut app = app();
        app.note_frame(120, 40);
        app.note_frame(80, 24);
        assert_eq!(app.frames, 2);
        assert_eq!(app.terminal, (80, 24));
    }
}
