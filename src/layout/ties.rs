//! Ties — the v0 slice of Verovio's time-spanning control elements.
//!
//! A tie is a `ControlElement` living at system level, not inside the
//! measure: the importer pairs a `tie@type="start"` note with the earliest
//! later note of identical MIDI pitch in the same layer, across measure
//! boundaries (`src/iomusxml.cpp` `MatchTies`, 2023–2047;
//! `Note::IsEnharmonicWith`, `src/note.cpp` 806). The view then draws it
//! once when both ends share a system, or as two half-ties when a system
//! break falls between them (`src/view_control.cpp`
//! `DrawTimeSpanningElement`, 230–262: `SPANNING_START` runs to the last
//! measure's right barline, `SPANNING_END` starts at the first measure's
//! left barline; endpoints per `Tie::CalculatePosition`, `src/tie.cpp`
//! 363–474).
//!
//! This pass therefore runs after every system is drawn, over the
//! recorded [`MeasurePlacement`]s.

use std::collections::HashMap;

use crate::score::{Event, Note};

use super::engraver::Engraver;
use super::{ElementKind, Primitive, StaffGeometry};

/// Where a measure landed on the page: enough to place a tie endpoint on
/// it after the fact.
pub(super) struct MeasurePlacement {
    /// Index into `Layout::systems`.
    pub(super) system: usize,
    /// x of the measure's left edge (its left barline position).
    pub(super) x_start: f64,
    /// y of each staff's top line on this measure's system.
    pub(super) staff_tops: Vec<f64>,
    /// Onset column x per onset unit.
    pub(super) column_x: HashMap<i32, f64>,
}

/// The two ends of a resolved tie, as (measure index, event).
struct TieEnds<'a> {
    start_measure: usize,
    start: &'a Event,
    stop_measure: usize,
    stop: &'a Event,
}

impl Engraver<'_> {
    /// Resolve and draw every tie of the score (`MatchTies` + the
    /// system-level tie drawing). Voice `v` engraves on staff `v`.
    pub(super) fn draw_ties(&mut self) {
        let score = self.score;
        for voice_index in 0..self.staves.len() {
            // The voice's events in score order, tagged with their measure.
            let events: Vec<(usize, &Event)> = score
                .measures
                .iter()
                .enumerate()
                .flat_map(|(m, measure)| measure.voices[voice_index].iter().map(move |e| (m, e)))
                .collect();
            for (i, &(start_measure, start)) in events.iter().enumerate() {
                for note in &start.notes {
                    if !note.tie_start {
                        continue;
                    }
                    // The earliest later note of identical pitch closing a
                    // tie — across measures (`MatchTies`). An unmatched
                    // start draws nothing, as upstream.
                    let stop = events[i + 1..].iter().find(|(_, e)| {
                        e.onset_units > start.onset_units
                            && e.notes
                                .iter()
                                .any(|n| n.tie_stop && n.pitch.midi() == note.pitch.midi())
                    });
                    let Some(&(stop_measure, stop)) = stop else {
                        continue;
                    };
                    self.draw_tie(
                        voice_index,
                        note,
                        TieEnds {
                            start_measure,
                            start,
                            stop_measure,
                            stop,
                        },
                    );
                }
            }
        }
    }

    fn draw_tie(&mut self, staff_index: usize, note: &Note, ends: TieEnds<'_>) {
        let sp = self.sp;
        let clef = self.staves[staff_index].clef;
        let head_w = self.glyph_width(Self::notehead_char(ends.start.duration));
        let start_place = &self.measure_placements[ends.start_measure];
        let stop_place = &self.measure_placements[ends.stop_measure];
        let start_staff = StaffGeometry {
            top: start_place.staff_tops[staff_index],
            space: sp,
            clef,
        };
        let stop_staff = StaffGeometry {
            top: stop_place.staff_tops[staff_index],
            space: sp,
            clef,
        };
        let (y_start, middle_start) = (start_staff.note_y(note.pitch), start_staff.middle());
        let (y_stop, middle_stop) = (stop_staff.note_y(note.pitch), stop_staff.middle());
        // Endpoints clear the noteheads (`Tie::CalculatePosition`:
        // start + radius + unit/2, end − radius − unit/2; v0 keeps the
        // port's established gap).
        let x_start = start_place.column_x[&ends.start.onset_units] + head_w + 0.15 * sp;
        let x_stop = stop_place.column_x[&ends.stop.onset_units] - 0.15 * sp;
        let (start_system, stop_system) = (start_place.system, stop_place.system);
        let id = note.id.clone();

        if start_system == stop_system {
            // SPANNING_START_END
            self.push_tie(&id, x_start, x_stop, y_start, middle_start);
            return;
        }
        // SPANNING_START: to the right barline of the start system's last
        // measure, stopping short of it by (unit + barline width) / 2
        // (`src/tie.cpp` 449).
        let last_barline = *self.out.systems[start_system]
            .barline_x
            .last()
            .expect("a closed system has its barlines");
        let x_break_right = last_barline - (0.5 * sp + self.barline_thickness()) / 2.0;
        // SPANNING_END: from the left barline of the stop system's first
        // measure to the stop note.
        let first_measure = self.out.systems[stop_system].measures.start;
        let x_break_left = self.measure_placements[first_measure].x_start;
        self.push_tie(&id, x_start, x_break_right, y_start, middle_start);
        self.push_tie(&id, x_break_left, x_stop, y_stop, middle_stop);
    }

    /// One tie curve from `x1` to `x2` at notehead height `y`, bulging away
    /// from the staff middle (v0: direction by staff position; Verovio's
    /// stem/chord-aware `GetPreferredCurveDirection` is a later step).
    fn push_tie(&mut self, id: &str, x1: f64, x2: f64, y: f64, middle: f64) {
        let sp = self.sp;
        let bulge = if y > middle { 0.9 * sp } else { -0.9 * sp };
        let y_edge = y + bulge.signum() * 0.55 * sp;
        self.push(
            ElementKind::Tie,
            Some(id.to_string()),
            Primitive::Tie {
                x1,
                y1: y_edge,
                x2,
                y2: y_edge,
                bulge,
            },
            (x1, y_edge.min(y_edge + bulge), x2 - x1, bulge.abs()),
        );
    }
}
