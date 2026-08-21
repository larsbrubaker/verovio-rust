//! Horizontal spacing of a measure's onset columns — the port of Verovio's
//! `CalcAlignmentXPosFunctor` (`src/calcalignmentxposfunctor.cpp`) with the
//! duration law from `Alignment::HorizontalSpaceForDuration`
//! (`src/horizontalaligner.cpp`) and the bounding-box minimum-distance pass
//! of `AdjustXPosFunctor` (`src/adjustxposfunctor.cpp`) reduced to the
//! subset's per-column extents.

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

    /// Column x per onset for one measure. Each column advances from the
    /// previous one by the duration law for the elapsed time, never less
    /// than the ink needs: the previous column's right extent, Verovio's
    /// one-unit note left margin (`m_leftMarginNote`, `src/options.cpp`),
    /// and this column's accidental. Returns the columns and the measure's
    /// right edge.
    pub(super) fn measure_columns(
        &self,
        measure: &Measure,
        x_start: f64,
    ) -> (HashMap<i32, f64>, f64) {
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

        let mut column_x: HashMap<i32, f64> = HashMap::new();
        // `CalcAlignmentXPosFunctor::VisitMeasure`: the first alignment sits
        // one unit after the left barline; the accidental pass then pushes
        // it right of the barline's ink.
        let mut x = x_start + 1.0 * self.sp + extents.first().map_or(0.0, |e| e.left);
        for (i, onset) in onsets.iter().enumerate() {
            if i > 0 {
                let delta_units = onset - onsets[i - 1];
                let by_duration = self.duration_space(delta_units);
                let by_ink = extents[i - 1].right + left_margin + extents[i].left;
                x += by_duration.max(by_ink);
            }
            column_x.insert(*onset, x);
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
        let last_x = column_x.get(&last_onset).copied().unwrap_or(x_start);
        let last_right = extents.last().map_or(0.0, |e| e.right);
        let right = last_x + self.duration_space(longest_last).max(last_right + left_margin);
        (column_x, right)
    }

    /// A measure's width, for cast-off decisions before drawing it.
    pub(super) fn measure_width(&self, measure: &Measure) -> f64 {
        self.measure_columns(measure, 0.0).1
    }
}
