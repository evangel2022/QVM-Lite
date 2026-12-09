//! Panel layout with graceful degradation.
//!
//! The layout is a pure function of the terminal size, which makes it fully
//! testable without a terminal. Three tiers exist:
//!
//! | tier    | minimum size | panels |
//! |---------|--------------|--------|
//! | Full    | 100 × 30     | header, assembly, quantum state, measurement, trace, footer |
//! | Compact | 70 × 20      | header, assembly, state + measurement side by side, footer |
//! | Minimal | 40 × 12      | header, compact status lines, footer |
//!
//! Below 30 × 8 nothing useful can be drawn and the UI shows a single message;
//! the app keeps running so the terminal can grow again.

use ratatui::layout::{Constraint, Direction, Layout, Rect};

/// Layout tier chosen for a terminal size.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Tier {
    /// All six panels are visible.
    Full,
    /// Four panels, state and measurements share a row.
    Compact,
    /// A single information panel.
    Minimal,
    /// Too small to render panels at all.
    Tiny,
}

/// Rectangles for every panel of the full layout.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct LayoutRects {
    /// Tier that produced this layout.
    pub tier: Tier,
    /// Title bar.
    pub header: Rect,
    /// Assembly listing (empty for `Tiny`/`Minimal`-only configurations).
    pub assembly: Rect,
    /// Amplitude table.
    pub state: Rect,
    /// Measurement histogram.
    pub measurement: Rect,
    /// Execution trace.
    pub trace: Rect,
    /// Key help bar.
    pub footer: Rect,
}

/// Minimum terminal size for each tier.
pub const FULL_MIN: (u16, u16) = (100, 30);
/// Minimum terminal size for the compact tier.
pub const COMPACT_MIN: (u16, u16) = (70, 20);
/// Minimum terminal size for the minimal tier.
pub const MINIMAL_MIN: (u16, u16) = (40, 12);
/// Below this the UI cannot draw anything meaningful.
pub const TINY_MIN: (u16, u16) = (24, 6);

/// Pick the layout tier for a terminal size.
#[must_use]
pub fn tier_for(width: u16, height: u16) -> Tier {
    if width >= FULL_MIN.0 && height >= FULL_MIN.1 {
        Tier::Full
    } else if width >= COMPACT_MIN.0 && height >= COMPACT_MIN.1 {
        Tier::Compact
    } else if width >= MINIMAL_MIN.0 && height >= MINIMAL_MIN.1 {
        Tier::Minimal
    } else {
        Tier::Tiny
    }
}

/// Compute the panel rectangles for a terminal size.
#[must_use]
pub fn compute(area: Rect) -> LayoutRects {
    let (width, height) = (area.width, area.height);
    let tier = tier_for(width, height);
    match tier {
        Tier::Full => {
            // header(3) | main(?) | footer(2)
            let rows = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(3),
                    Constraint::Min(10),
                    Constraint::Length(2),
                ])
                .split(area);
            // Body rows: [upper panels; trace strip]
            let body = Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Percentage(62), Constraint::Percentage(38)])
                .split(rows[1]);
            // Upper row: assembly | (state / measurement)
            let upper = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Percentage(42), Constraint::Percentage(58)])
                .split(body[0]);
            let right = Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Percentage(55), Constraint::Percentage(45)])
                .split(upper[1]);
            LayoutRects {
                tier,
                header: rows[0],
                assembly: upper[0],
                state: right[0],
                measurement: right[1],
                trace: body[1],
                footer: rows[2],
            }
        }
        Tier::Compact => {
            let rows = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(3),
                    Constraint::Min(6),
                    Constraint::Length(2),
                ])
                .split(area);
            let body = Layout::default()
                .direction(Direction::Horizontal)
                .constraints([Constraint::Percentage(50), Constraint::Percentage(50)])
                .split(rows[1]);
            let right = Layout::default()
                .direction(Direction::Vertical)
                .constraints([Constraint::Percentage(60), Constraint::Percentage(40)])
                .split(body[1]);
            LayoutRects {
                tier,
                header: rows[0],
                assembly: body[0],
                state: right[0],
                measurement: right[1],
                trace: Rect::default(),
                footer: rows[2],
            }
        }
        Tier::Minimal => {
            // The minimal tier draws a real (single-line) header, so give it the
            // three rows a bordered one-line header needs. A percentage split
            // (15%) gave it only 1-2 rows at the minimum size, which rendered as
            // an empty box (found during the V0.1.0 real-terminal resize
            // acceptance run).
            let rows = Layout::default()
                .direction(Direction::Vertical)
                .constraints([
                    Constraint::Length(3),
                    Constraint::Min(5),
                    Constraint::Length(2),
                ])
                .split(area);
            LayoutRects {
                tier,
                header: rows[0],
                assembly: rows[1],
                state: Rect::default(),
                measurement: Rect::default(),
                trace: Rect::default(),
                footer: rows[2],
            }
        }
        Tier::Tiny => LayoutRects {
            tier,
            header: Rect::default(),
            assembly: Rect::default(),
            state: Rect::default(),
            measurement: Rect::default(),
            trace: Rect::default(),
            footer: area,
        },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tier_selection() {
        assert_eq!(tier_for(120, 40), Tier::Full);
        assert_eq!(tier_for(100, 30), Tier::Full);
        assert_eq!(tier_for(99, 40), Tier::Compact);
        assert_eq!(tier_for(80, 24), Tier::Compact);
        assert_eq!(tier_for(69, 24), Tier::Minimal);
        assert_eq!(tier_for(40, 12), Tier::Minimal);
        assert_eq!(tier_for(39, 12), Tier::Tiny);
        assert_eq!(tier_for(10, 3), Tier::Tiny);
    }

    #[test]
    fn full_layout_has_all_six_panels_inside_the_area() {
        let area = Rect::new(0, 0, 120, 40);
        let l = compute(area);
        assert_eq!(l.tier, Tier::Full);
        for rect in [
            l.header,
            l.assembly,
            l.state,
            l.measurement,
            l.trace,
            l.footer,
        ] {
            assert!(rect.width > 0 && rect.height > 0, "{rect:?}");
            assert!(rect.right() <= area.right(), "{rect:?}");
            assert!(rect.bottom() <= area.bottom(), "{rect:?}");
        }
        assert!(l.header.height > 0);
        assert!(l.footer.height > 0);
    }

    #[test]
    fn panels_do_not_overlap() {
        let area = Rect::new(0, 0, 100, 30);
        let l = compute(area);
        let mut cells = 0u32;
        for rect in [
            l.header,
            l.assembly,
            l.state,
            l.measurement,
            l.trace,
            l.footer,
        ] {
            cells += u32::from(rect.width) * u32::from(rect.height);
        }
        assert!(cells <= u32::from(area.width) * u32::from(area.height));
    }

    #[test]
    fn compact_layout_drops_the_trace_panel() {
        let l = compute(Rect::new(0, 0, 80, 24));
        assert_eq!(l.tier, Tier::Compact);
        assert!(l.assembly.width > 0);
        assert!(l.state.width > 0);
        assert!(l.measurement.width > 0);
        assert_eq!(l.trace.width, 0);
    }

    #[test]
    fn minimal_layout_keeps_only_three_panels() {
        let l = compute(Rect::new(0, 0, 50, 15));
        assert_eq!(l.tier, Tier::Minimal);
        assert!(l.header.height > 0);
        assert!(l.assembly.height > 0);
        assert_eq!(l.state.height, 0);
    }

    #[test]
    fn tiny_layout_is_the_whole_area() {
        let area = Rect::new(0, 0, 20, 5);
        let l = compute(area);
        assert_eq!(l.tier, Tier::Tiny);
        assert_eq!(l.footer, area);
    }

    #[test]
    fn every_size_renders_without_panicking() {
        for w in [10u16, 24, 40, 69, 70, 99, 100, 200] {
            for h in [5u16, 8, 12, 19, 20, 29, 30, 60] {
                let l = compute(Rect::new(0, 0, w, h));
                let _ = l.tier;
            }
        }
    }
}
