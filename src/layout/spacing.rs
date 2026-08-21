//! Horizontal spacing of a measure's onset columns — the port of Verovio's
//! `CalcAlignmentXPosFunctor` (`src/calcalignmentxposfunctor.cpp`) with the
//! duration law from `Alignment::HorizontalSpaceForDuration`
//! (`src/horizontalaligner.cpp`) and the bounding-box minimum-distance pass
//! of `AdjustXPosFunctor` (`src/adjustxposfunctor.cpp`) reduced to the
//! subset's per-column extents. The columns are kept as elastic segments
//! so `justify.rs` can stretch/compress them (Verovio `JustifyX`).

use std::collections::HashMap;

use crate::score::Measure;
use crate::smufl;

use super::engraver::Engraver;

/// Verovio's default MEI unit in px at scale 100 (`DEFAULT_UNIT`,
/// `include/vrv/vrvdef.h`): half a staff space. The spacing law is defined
/// in those px; this port rescales it to the caller's staff space so the
/// engraving keeps its proportions at any size.
const VEROVIO_DEFAULT_UNIT_PX: f64 = 9.0;

/// Horizontal extent of an onset column around its alignment x: how far
/// ink reaches to the left (accidentals) and to the right (notehead/rest
/// glyph plus an augmentation dot).
#[derive(Debug, Clone, Copy, Default)]
struct ColumnExtent {
    left: f64,
    right: f64,
}

impl Engraver<'_> {
    /// Distance for a time interval of `units` eighth notes —
    /// `Alignment::HorizontalSpaceForDuration`:
    /// `pow(intervalTime * 1024, spacingNonLinear) * spacingLinear * 10`
    /// px at Verovio's default unit, where `intervalTime` is in whole
    /// notes. (The `maxActualDur` rescale only applies to durations longer
    /// than a whole note, which the subset never carries.)
    pub(super) fn duration_space(&self, units: i32) -> f64 {
        let interval_time = units as f64 / 8.0;
        let unit = self.sp / 2.0;
        (interval_time * 1024.0).powf(self.spacing_non_linear)
            * self.spacing_linear
            * 10.0
            * (unit / VEROVIO_DEFAULT_UNIT_PX)
    }

    /// Ink extents of every event at `onset` across both voices.
    fn column_extent(&self, measure: &Measure, onset: i32) -> ColumnExtent {
        let mut extent = ColumnExtent::default();
        let events = measure
            .voices
            .iter()
            .flat_map(|v| v.iter())
            .filter(|e| e.onset_units == onset);
        for event in events {
            let (glyph, dot_gap) = if event.is_rest() {
                (Self::rest_char(event.duration), 0.3 * self.sp)
            } else {
                (Self::notehead_char(event.duration), 0.35 * self.sp)
            };
            let mut right = self.glyph_width(glyph);
            if event.duration.dotted {
                right += dot_gap + self.glyph_width(smufl::AUGMENTATION_DOT);
            }
            extent.right = extent.right.max(right);
            for note in &event.notes {
                if let Some(accidental) = self.accidental_glyph(note) {
                    // Mirrors `draw_accidental`: glyph width + its gap.
                    let left = self.glyph_width(accidental) + 0.25 * self.sp;
                    extent.left = extent.left.max(left);
                }
            }
        }
        extent
    }

    /// The spacing model of one measure: its onset columns as a chain of
    /// elastic segments (leading gap, one per column-to-column advance, and
    /// the trailing gap to the right barline). Each segment has the advance
    /// it takes unjustified (`base`, the duration law never less than the
    /// ink) and the ink floor it can never be compressed below. Columns
    /// advance from the previous one by the duration law for the elapsed
    /// time, never less than the ink needs: the previous column's right
    /// extent, Verovio's one-unit note left margin (`m_leftMarginNote`,
    /// `src/options.cpp`), and this column's accidental.
    pub(super) fn measure_spacing(&self, measure: &Measure) -> MeasureSpacing {
        let mut onsets: Vec<i32> = measure
            .voices
            .iter()
            .flat_map(|v| v.iter().map(|e| e.onset_units))
            .collect();
        onsets.sort_unstable();
        onsets.dedup();
        let extents: Vec<ColumnExtent> = onsets
            .iter()
            .map(|&onset| self.column_extent(measure, onset))
            .collect();
        let left_margin = 0.5 * self.sp; // one MEI unit

        let mut segments = Vec::with_capacity(onsets.len() + 1);
        // `CalcAlignmentXPosFunctor::VisitMeasure`: the first alignment sits
        // after the left barline, and the accidental pass then pushes it
        // right of the barline's ink. Here the base is 1.0·sp (two MEI
        // units — a unit is half a staff space), kept at that value to
        // preserve the pre-existing first-column position; justification
        // may squeeze the gap to 0.5·sp (one unit) plus the accidental,
        // never further.
        let first_left = extents.first().map_or(0.0, |e| e.left);
        segments.push(Segment {
            base: 1.0 * self.sp + first_left,
            floor: 0.5 * self.sp + first_left,
        });
        for i in 1..onsets.len() {
            let delta_units = onsets[i] - onsets[i - 1];
            let by_duration = self.duration_space(delta_units);
            let by_ink = extents[i - 1].right + left_margin + extents[i].left;
            segments.push(Segment {
                base: by_duration.max(by_ink),
                floor: by_ink,
            });
        }
        // Measure right edge: the right barline alignment sits at the end of
        // the last event's duration, never inside its ink.
        let last_onset = onsets.last().copied().unwrap_or(0);
        let longest_last: i32 = measure
            .voices
            .iter()
            .flat_map(|v| v.iter())
            .filter(|e| e.onset_units == last_onset)
            .map(|e| e.duration.total_units())
            .max()
            .unwrap_or(2);
        let last_right = extents.last().map_or(0.0, |e| e.right);
        let trailing_floor = last_right + left_margin;
        segments.push(Segment {
            base: self.duration_space(longest_last).max(trailing_floor),
            floor: trailing_floor,
        });
        MeasureSpacing { onsets, segments }
    }
}

/// One elastic stretch of a measure — see [`Engraver::measure_spacing`].
#[derive(Debug, Clone, Copy, PartialEq)]
pub(super) struct Segment {
    /// Unjustified advance (always `>= floor`).
    pub(super) base: f64,
    /// Ink minimum the advance never drops below under compression.
    pub(super) floor: f64,
}

impl Segment {
    /// The advance at a justification `scale` — Verovio's `JustifyX`
    /// scales every alignment's offset from the left barline by the
    /// ratio; this port additionally refuses to compress below the ink
    /// minimum (`AdjustXPos` bounding-box distance).
    pub(super) fn advance(self, scale: f64) -> f64 {
        (self.base * scale).max(self.floor)
    }
}

/// The onset columns of one measure as elastic segments.
#[derive(Debug, Clone, PartialEq)]
pub(super) struct MeasureSpacing {
    /// Distinct onsets, ascending.
    pub(super) onsets: Vec<i32>,
    /// `onsets.len() + 1` segments: leading gap, inter-column advances,
    /// trailing gap to the right barline.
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
