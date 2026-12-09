//! Output formatting: human tables, JSON and histograms.
//!
//! All presentation lives here so that every command renders results the same
//! way, and so that the JSON schema is defined in exactly one place.

use std::fmt::Write as _;

use qvm_core::{ExecutionSummary, OutcomeCounts, Snapshot};

/// One measurement outcome with its count and frequency.
#[derive(Debug, Clone, PartialEq)]
pub struct OutcomeRow {
    /// Bit string (highest register first, so `r0` is the rightmost bit).
    pub bits: String,
    /// Absolute count.
    pub count: u64,
    /// Relative frequency.
    pub frequency: f64,
}

/// Rows of the outcome histogram, most frequent first.
#[must_use]
pub fn outcome_rows(counts: &OutcomeCounts) -> Vec<OutcomeRow> {
    counts
        .sorted()
        .into_iter()
        .map(|(bits, count, frequency)| OutcomeRow {
            bits,
            count,
            frequency,
        })
        .collect()
}

/// Render a text histogram of the outcomes.
///
/// Long bit strings are kept verbatim; the bar width scales with the maximum
/// frequency so the most likely outcome always fills the bar.
#[must_use]
pub fn render_histogram(summary: &ExecutionSummary, width: usize) -> String {
    let rows = outcome_rows(&summary.counts);
    if rows.is_empty() {
        return "  (no measurements were performed)\n".to_string();
    }
    let max = rows
        .iter()
        .map(|r| r.frequency)
        .fold(0.0_f64, f64::max)
        .max(1e-12);
    let mut out = String::new();
    let _ = writeln!(
        out,
        "  {:<10} {:>12} {:>10}  histogram",
        "state", "count", "frequency"
    );
    let _ = writeln!(
        out,
        "  {:-<10} {:-<12} {:-<10}  {:-<width$}",
        "",
        "",
        "",
        "",
        width = width
    );
    for row in &rows {
        let bar_len = bar_length(row.frequency, max, width);
        let bar = "█".repeat(bar_len.clamp(1, width));
        let _ = writeln!(
            out,
            "  {:<10} {:>12} {:>9.2}%  {}",
            row.bits,
            row.count,
            row.frequency * 100.0,
            bar
        );
    }
    out
}

/// Length of a histogram bar, in cells, for `value` relative to `max`.
///
/// Returns at least one cell so every outcome stays visible.
#[must_use]
#[allow(clippy::cast_possible_truncation, clippy::cast_sign_loss)]
pub fn bar_length(value: f64, max: f64, width: usize) -> usize {
    let ratio = (value / max).clamp(0.0, 1.0);
    let max_cells = u32::try_from(width).unwrap_or(u32::MAX);
    let scaled = (ratio * f64::from(max_cells)).round();
    let len = if scaled.is_finite() && scaled >= 0.0 {
        // `scaled` is bounded by `max_cells`, so the cast cannot truncate.
        usize::try_from(u64::from(scaled as u32)).unwrap_or(width)
    } else {
        width
    };
    len.clamp(1, width.max(1))
}

/// Render the execution summary block.
#[must_use]
pub fn render_summary(summary: &ExecutionSummary) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "Execution summary");
    let _ = writeln!(out, "  qubits          : {}", summary.qubits);
    let _ = writeln!(out, "  shots           : {}", summary.shots.len());
    let _ = writeln!(out, "  successful      : {}", summary.successful_shots);
    let _ = writeln!(out, "  instructions    : {}", summary.total_steps);
    let _ = writeln!(
        out,
        "  seed            : {}",
        summary
            .seed
            .map_or_else(|| "entropy".to_string(), |s| s.to_string())
    );
    let _ = writeln!(
        out,
        "  elapsed         : {:.3} ms",
        summary.duration.as_secs_f64() * 1000.0
    );
    let _ = writeln!(
        out,
        "  throughput      : {:.0} shots/s",
        summary.shots_per_second()
    );
    out
}

/// Render the final state vector of a snapshot (non-zero amplitudes only).
#[must_use]
pub fn render_state(snapshot: &Snapshot, threshold: f64, max_rows: usize) -> String {
    if snapshot.qubits == 0 {
        return "  (no qubits allocated)\n".to_string();
    }
    let mut out = String::new();
    let _ = writeln!(out, "Final state vector ({} qubits)", snapshot.qubits);
    let mut shown = 0usize;
    for (index, (amp, prob)) in snapshot
        .amplitudes
        .iter()
        .zip(snapshot.probabilities.iter())
        .enumerate()
    {
        if *prob <= threshold {
            continue;
        }
        if shown >= max_rows {
            let _ = writeln!(
                out,
                "  … {} more basis states above the threshold",
                snapshot
                    .probabilities
                    .iter()
                    .filter(|p| **p > threshold)
                    .count()
                    .saturating_sub(max_rows)
            );
            break;
        }
        let bits = qvm_core::StateVector::format_basis(index, snapshot.qubits);
        let _ = writeln!(
            out,
            "  |{bits}⟩  {:>9.5} {:+9.5}i   |a|² = {:.6}",
            amp.re, amp.im, prob
        );
        shown += 1;
    }
    out
}

/// Render one trace record line.
#[must_use]
pub fn render_trace(summary: &ExecutionSummary, _max: usize) -> String {
    let _ = summary;
    String::new()
}

/// Escape a string for JSON output.
#[must_use]
pub fn json_escape(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 => {
                let _ = write!(out, "\\u{:04x}", c as u32);
            }
            c => out.push(c),
        }
    }
    out
}

/// JSON form of an execution summary.
#[must_use]
pub fn summary_to_json(summary: &ExecutionSummary) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "{{");
    let _ = writeln!(out, "  \"qubits\": {},", summary.qubits);
    let _ = writeln!(out, "  \"shots\": {},", summary.shots.len());
    let _ = writeln!(out, "  \"successful_shots\": {},", summary.successful_shots);
    let _ = writeln!(out, "  \"instructions\": {},", summary.total_steps);
    let _ = writeln!(
        out,
        "  \"seed\": {},",
        summary
            .seed
            .map_or_else(|| "null".to_string(), |s| s.to_string())
    );
    let _ = writeln!(
        out,
        "  \"elapsed_ms\": {:.6},",
        summary.duration.as_secs_f64() * 1000.0
    );
    let _ = writeln!(
        out,
        "  \"shots_per_second\": {:.3},",
        summary.shots_per_second()
    );
    let _ = writeln!(out, "  \"counts\": {{");
    let rows = outcome_rows(&summary.counts);
    for (i, row) in rows.iter().enumerate() {
        let comma = if i + 1 == rows.len() { "" } else { "," };
        let _ = writeln!(
            out,
            "    \"{}\": {{ \"count\": {}, \"frequency\": {:.12} }}{comma}",
            json_escape(&row.bits),
            row.count,
            row.frequency
        );
    }
    let _ = writeln!(out, "  }}");
    let _ = writeln!(out, "}}");
    out
}

/// JSON form of a snapshot's probabilities.
#[must_use]
pub fn snapshot_to_json(snapshot: &Snapshot) -> String {
    let mut out = String::new();
    let _ = writeln!(out, "{{");
    let _ = writeln!(out, "  \"qubits\": {},", snapshot.qubits);
    let _ = writeln!(out, "  \"state\": \"{}\",", snapshot.state.name());
    let _ = writeln!(out, "  \"probabilities\": [");
    for (i, p) in snapshot.probabilities.iter().enumerate() {
        let comma = if i + 1 == snapshot.probabilities.len() {
            ""
        } else {
            ","
        };
        let _ = writeln!(out, "    {p:.12}{comma}");
    }
    let _ = writeln!(out, "  ],");
    let _ = writeln!(out, "  \"classical\": {{");
    let entries: Vec<(u8, u8)> = snapshot
        .classical
        .bits
        .iter()
        .map(|(r, v)| (*r, *v))
        .collect();
    for (i, (r, v)) in entries.iter().enumerate() {
        let comma = if i + 1 == entries.len() { "" } else { "," };
        let _ = writeln!(out, "    \"r{r}\": {v}{comma}");
    }
    let _ = writeln!(out, "  }}");
    let _ = writeln!(out, "}}");
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    fn summary() -> ExecutionSummary {
        let mut counts = OutcomeCounts::default();
        for _ in 0..750 {
            counts.add("00");
        }
        for _ in 0..250 {
            counts.add("11");
        }
        ExecutionSummary {
            counts,
            shots: Vec::new(),
            total_steps: 50,
            successful_shots: 1000,
            duration: std::time::Duration::from_millis(10),
            overhead: std::time::Duration::ZERO,
            seed: Some(42),
            qubits: 2,
        }
    }

    #[test]
    fn histogram_contains_both_outcomes() {
        let h = render_histogram(&summary(), 20);
        assert!(h.contains("00"));
        assert!(h.contains("11"));
        assert!(h.contains("75.00%"));
        assert!(h.contains('█'));
    }

    #[test]
    fn json_is_well_formed_enough() {
        let json = summary_to_json(&summary());
        assert!(json.starts_with('{'));
        assert!(json.trim_end().ends_with('}'));
        assert!(json.contains("\"counts\""));
        assert!(json.contains("\"00\""));
        assert_eq!(json.matches('{').count(), json.matches('}').count());
    }

    #[test]
    fn json_escape_handles_specials() {
        assert_eq!(json_escape("a\"b\\c\nd"), "a\\\"b\\\\c\\nd");
    }

    #[test]
    fn empty_histogram_is_explicit() {
        let empty = ExecutionSummary::default();
        assert!(render_histogram(&empty, 10).contains("no measurements"));
    }
}
