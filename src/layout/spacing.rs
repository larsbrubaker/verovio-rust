//! Horizontal spacing of a measure's onset columns — the port of Verovio's
//! `CalcAlignmentXPosFunctor` (`src/calcalignmentxposfunctor.cpp`) with the
//! duration law from `Alignment::HorizontalSpaceForDuration`
//! (`src/horizontalaligner.cpp`) and the bounding-box minimum-distance pass
//! of `AdjustXPosFunctor` (`src/adjustxposfunctor.cpp`) over the ink boxes
//! of `geometry.rs`. The columns are kept as elastic segments so
//! `justify.rs` can stretch/compress them linearly (Verovio `JustifyX`).
//!
//! The duration law is multiplied by the system's estimated justification
//! ratio (`CalcAlignmentXPosFunctor::VisitAlignment`,
//! `src/calcalignmentxposfunctor.cpp` 53, `intervalXRel` times
//! `DEFINITION_FACTOR` times `m_estimatedJustificationRatio`;
//! `Engraver::estimated_ratio`) — the ink minimums are not, so a justified
//! system's first column and its collisions keep their natural distances.
//!
//! `AdjustXPosFunctor::VisitLayerElement` (93–215) keeps two invariants
//! between an element of a column and the elements of the previous column
//! on the same staff:
//!
//! 1. the column's alignment x never precedes the previous column's
//!    `m_upcomingMinPos` — the largest bounding-box right (plus
//!    `rightMargin<Element>`) of anything drawn there (146–154, 176–186,
//!    then `offset = min(offset, selfLeft - m_minPos)` at 137 with
//!    `selfLeft` the alignment x, 340–345);
//! 2. boxes nest (`CalculateXPosOffset`, 325–415): a box is pushed past a
//!    previous box plus `rightMargin(previous) + leftMargin(this)` only when
//!    the two overlap vertically (`BoundingBox::HorizontalRightOverlap` →
//!    `RectRightOverlap`, `src/boundingbox.cpp` 1176–1180) — except
//!    notehead against notehead, which always keeps the full distance
//!    (357–360).
//!
//! v0 simplifications: the SMuFL cut-out rectangles of noteheads
//! (`GetRectangles`, cut-out anchors) are not carved out of the boxes, the
//! accidental-specific vertical margins (363–378) and the tie-length rule
//! (190–205) are not applied, and only the immediately previous column is
//! compared (Verovio does the same: `m_boundingBoxes` holds one column).

use std::collections::HashMap;

use crate::score::{Event, Measure};

use super::engraver::Engraver;
use super::geometry::{BoxKind, InkBox};

/// Verovio's default MEI unit in px at scale 100 (`DEFAULT_UNIT`,
/// `include/vrv/vrvdef.h`): half a staff space. The spacing law is defined
/// in those px; this port rescales it to the caller's staff space so the
/// engraving keeps its proportions at any size.
const VEROVIO_DEFAULT_UNIT_PX: f64 = 9.0;

/// The ink boxes of one onset column, per staff.
struct ColumnBoxes {
    per_staff: Vec<Vec<InkBox>>,
}

impl Engraver<'_> {
    /// Distance for a time interval of `units` grid units —
    /// `Alignment::HorizontalSpaceForDuration` (`src/horizontalaligner.cpp`
    /// 759–768): `pow(intervalTime * 1024, spacingNonLinear) *
    /// spacingLinear * 10` px at Verovio's default unit, where
    /// `intervalTime` is in whole notes, **returned as an `int`** (the
    /// fraction is dropped) and then scaled by `DEFINITION_FACTOR`
    /// (`CalcAlignmentXPosFunctor::VisitAlignment`,
    /// `src/calcalignmentxposfunctor.cpp` 47–53). This port keeps the
    /// truncation — it is visible in the reference's note positions — and
    /// rescales the result to the caller's staff space. (The
    /// `maxActualDur` rescale only applies to durations longer than a whole
    /// note, which the subset never carries.)
    pub(super) fn duration_space(&self, units: i32) -> f64 {
        let interval_time = units as f64 / 48.0;
        let unit = self.sp / 2.0;
        let px_at_default_unit =
            ((interval_time * 1024.0).powf(self.spacing_non_linear) * self.spacing_linear * 10.0)
                .floor();
        px_at_default_unit * (unit / VEROVIO_DEFAULT_UNIT_PX)
    }

    /// The ink boxes of every event at `onset`, per staff (voice `v` is
    /// staff `v`).
    fn column_boxes_at(&self, measure: &Measure, onset: i32) -> ColumnBoxes {
        let per_staff = measure
            .voices
            .iter()
            .enumerate()
            .take(self.staves.len())
            .map(|(staff, voice)| {
                let events: Vec<&Event> =
                    voice.iter().filter(|e| e.onset_units == onset).collect();
                self.column_boxes(&events, staff)
            })
            .collect();
        ColumnBoxes { per_staff }
    }

    /// How far a column's alignment must sit past the previous column's
    /// alignment for their ink to clear (invariants 1 and 2 above), over
    /// every staff.
    fn ink_advance(&self, previous: &ColumnBoxes, current: &ColumnBoxes) -> f64 {
        let mut advance = 0.0f64;
        for (prev_boxes, cur_boxes) in previous.per_staff.iter().zip(&current.per_staff) {
            for p in prev_boxes {
                // 1. the alignment clears every previous box.
                advance = advance.max(p.right + self.right_margin(p.kind));
                for c in cur_boxes {
                    // 2. nesting: the full distance for noteheads, otherwise
                    // only on vertical overlap.
                    let always = p.kind == BoxKind::Note && c.kind == BoxKind::Note;
                    if always || p.overlaps_vertically(c) {
                        let margin = self.right_margin(p.kind) + self.left_margin(c.kind);
                        advance = advance.max(p.right + margin - c.left);
                    }
                }
            }
        }
        advance
    }

    /// The spacing model of one measure: its onset columns as a chain of
    /// elastic segments (leading gap, one per column-to-column advance, and
    /// the trailing gap to the right barline), each the advance it takes
    /// unjustified: the duration law, never less than the ink.
    pub(super) fn measure_spacing(&self, measure: &Measure) -> MeasureSpacing {
        let mut onsets: Vec<i32> = measure
            .voices
            .iter()
            .flat_map(|v| v.iter().map(|e| e.onset_units))
            .collect();
        onsets.sort_unstable();
        onsets.dedup();
        let columns: Vec<ColumnBoxes> = onsets
            .iter()
            .map(|&onset| self.column_boxes_at(measure, onset))
            .collect();
        let d = self.defaults;

        let mut segments = Vec::with_capacity(onsets.len() + 1);
        // The measure's left barline has no ink: the first column clears
        // `rightMarginLeftBarLine` past it (the barline's `selfRight`,
        // 146–151), and each of its boxes additionally its own left margin
        // (the barline alignment does not nest, so `selfLeft` is the box's
        // left minus its margin, 336–340): a notehead lands two units in,
        // an accidental one unit plus its glyph further.
        // A measure without events has no column: only the trailing gap.
        if let Some(first) = columns.first() {
            let first_reach = first
                .per_staff
                .iter()
                .flatten()
                .map(|b| self.left_margin(b.kind) - b.left)
                .fold(0.0, f64::max);
            segments.push(Segment { base: self.units(d.right_margin_left_bar_line) + first_reach });
        }
        for i in 1..onsets.len() {
            let delta_units = onsets[i] - onsets[i - 1];
            let by_duration = self.duration_space(delta_units) * self.estimated_ratio;
            let by_ink = self.ink_advance(&columns[i - 1], &columns[i]);
            segments.push(Segment { base: by_duration.max(by_ink) });
        }
        // Measure right edge: the right barline alignment sits at the end of
        // the last event's duration, never inside its ink — its line
        // (centred on the alignment) clears every last-column box plus
        // `leftMarginRightBarLine`.
        let last_onset = onsets.last().copied().unwrap_or(0);
        let longest_last: i32 = measure
            .voices
            .iter()
            .flat_map(|v| v.iter())
            .filter(|e| e.onset_units == last_onset)
            .map(|e| e.duration.total_units())
            .max()
            .unwrap_or(crate::score::Duration::UNITS_PER_QUARTER);
        let last_right = columns.last().map_or(0.0, |c| {
            c.per_staff
                .iter()
                .flatten()
                .map(|b| b.right + self.right_margin(b.kind))
                .fold(0.0, f64::max)
        });
        let trailing_ink = last_right
            + self.units(d.left_margin_right_bar_line)
            + self.barline_thickness() / 2.0;
        segments.push(Segment {
            base: (self.duration_space(longest_last) * self.estimated_ratio).max(trailing_ink),
        });
        MeasureSpacing { onsets, segments }
    }
}

/// One elastic stretch of a measure — see [`Engraver::measure_spacing`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Segment {
    /// Unjustified advance.
    pub(super) base: f64,
}

impl Segment {
    /// The advance at a justification `scale` — Verovio's `JustifyX`
    /// scales every alignment's offset from the left barline by the ratio,
    /// compression included (`justify.rs`).
    pub(super) fn advance(self, scale: f64) -> f64 {
        self.base * scale
    }
}

/// The onset columns of one measure as elastic segments.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct MeasureSpacing {
    /// Distinct onsets, ascending.
    pub(super) onsets: Vec<i32>,
    /// `onsets.len() + 1` segments: leading gap, inter-column advances,
    /// trailing gap to the right barline (a measure without events has
    /// the trailing gap only).
    pub(super) segments: Vec<Segment>,
}

impl MeasureSpacing {
    /// Unjustified width from the measure's start to its right barline.
    pub(super) fn width(&self) -> f64 {
        self.segments.iter().map(|s| s.base).sum()
    }

    /// Column x per onset and the right-barline x, from `x_start` at a
    /// justification `scale`.
    pub(super) fn columns(&self, x_start: f64, scale: f64) -> (HashMap<i32, f64>, f64) {
        let mut column_x: HashMap<i32, f64> = HashMap::with_capacity(self.onsets.len());
        let mut x = x_start;
        for (onset, segment) in self.onsets.iter().zip(&self.segments) {
            x += segment.advance(scale);
            column_x.insert(*onset, x);
        }
        x += self.segments.last().map_or(0.0, |s| s.advance(scale));
        (column_x, x)
    }
}

#[cfg(test)]
mod tests {
    use crate::layout::engraver::Engraver;
    use crate::layout::LayoutOptions;
    use crate::score::{Clef, Measure, Score};

    /// A measure without events has a single segment, so its width and the
    /// advance `columns` makes agree (the leading gap belongs to a first
    /// column, which it has none of).
    #[test]
    fn empty_measure_width_matches_its_column_advance() {
        let score = Score {
            staves: 1,
            clef: Clef::Treble,
            fifths: 0,
            beats_per_measure: 4,
            measures: vec![Measure::default()],
            title: None,
        };
        let engraver = Engraver::new(&score, &LayoutOptions::default());
        let spacing = engraver.measure_spacing(&score.measures[0]);
        assert_eq!(spacing.segments.len(), 1);
        let (columns, right) = spacing.columns(100.0, 1.0);
        assert!(columns.is_empty());
        assert!((right - 100.0 - spacing.width()).abs() < 1e-9, "{right} vs {}", spacing.width());
    }
}
