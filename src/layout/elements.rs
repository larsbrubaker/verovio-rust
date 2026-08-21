//! Measure content: notes, chords, rests, stems/flags/beams, ledger lines,
//! accidentals and ties, placed on the onset columns `spacing.rs` computes
//! (Verovio `src/view_element.cpp`, `src/note.cpp`, `src/beam.cpp`).

use std::collections::HashMap;

use crate::score::{Duration, Event, Measure, Note};
use crate::smufl;

use super::engraver::Engraver;
use super::spacing::MeasureSpacing;
use super::{key_alteration, ElementKind, Primitive};

impl Engraver<'_> {
    /// Engrave one measure: merge both voices' onsets into shared columns
    /// (chords across staves align, `spacing` is the measure's model at
    /// justification `scale`), then place each voice's events.
    pub(super) fn draw_measure(
        &mut self,
        measure: &Measure,
        spacing: &MeasureSpacing,
        x_start: f64,
        scale: f64,
    ) -> f64 {
        let (column_x, right) = spacing.columns(x_start, scale);
        for (staff_index, voice) in measure.voices.iter().enumerate() {
            if staff_index >= self.staves.len() {
                continue;
            }
            self.draw_voice(voice, staff_index, &column_x);
        }
        right
    }

    fn draw_voice(&mut self, voice: &[Event], staff_index: usize, column_x: &HashMap<i32, f64>) {
        let mut i = 0;
        while i < voice.len() {
            let event = &voice[i];
            let x = column_x[&event.onset_units];
            if event.is_rest() {
                self.draw_rest(event, staff_index, x);
                i += 1;
                continue;
            }
            // Simple pair beaming (`src/beam.cpp` reduced to the exercise
            // rule): two adjacent eighths beam when the first starts the
            // pair (even eighth index).
            let beam_pair = event.duration.base_units == 1
                && !event.duration.dotted
                && event.onset_units % 2 == 0
                && i + 1 < voice.len()
                && !voice[i + 1].is_rest()
                && voice[i + 1].duration.base_units == 1
                && !voice[i + 1].duration.dotted
                && voice[i + 1].onset_units == event.onset_units + 1;
            if beam_pair {
                let next_x = column_x[&voice[i + 1].onset_units];
                self.draw_beamed_pair(event, &voice[i + 1], staff_index, x, next_x);
                i += 2;
            } else {
                self.draw_event(event, staff_index, x, true);
                i += 1;
            }
        }
        self.draw_voice_ties(voice, staff_index, column_x);
    }

    /// Rest glyph for a duration.
    pub(super) fn rest_char(duration: Duration) -> char {
        match duration.base_units {
            1 => smufl::REST_8TH,
            2 => smufl::REST_QUARTER,
            4 => smufl::REST_HALF,
            _ => smufl::REST_WHOLE,
        }
    }

    fn draw_rest(&mut self, event: &Event, staff_index: usize, x: f64) {
        let ch = Self::rest_char(event.duration);
        // Whole rests hang under the 2nd line; half rests sit on the middle
        // line; others center on the middle line.
        let y = match ch {
            smufl::REST_WHOLE => self.staves[staff_index].line_y(1),
            _ => self.staves[staff_index].middle(),
        };
        let id = event.rest_id.clone();
        self.glyph(ElementKind::Rest, id.clone(), ch, x, y);
        if event.duration.dotted {
            let w = self.glyph_width(ch);
            self.glyph(
                ElementKind::Dot,
                id,
                smufl::AUGMENTATION_DOT,
                x + w + 0.3 * self.sp,
                y - 0.5 * self.sp,
            );
        }
    }

    /// Notehead glyph for a duration.
    pub(super) fn notehead_char(duration: Duration) -> char {
        match duration.base_units {
            8 => smufl::NOTEHEAD_WHOLE,
            4 => smufl::NOTEHEAD_HALF,
            _ => smufl::NOTEHEAD_BLACK,
        }
    }

    /// Engrave one note/chord event; returns (stem_x, stem_tip_y, stem_up)
    /// so beaming can attach.
    fn draw_event(
        &mut self,
        event: &Event,
        staff_index: usize,
        x: f64,
        with_flag: bool,
    ) -> (f64, f64, bool) {
        let staff_middle = self.staves[staff_index].middle();
        let head = Self::notehead_char(event.duration);
        let head_w = self.glyph_width(head);

        // Stem direction from the note farthest from the middle line
        // (Verovio `src/note.cpp::CalcStemDirection`).
        let ys: Vec<f64> = event
            .notes
            .iter()
            .map(|n| self.staves[staff_index].note_y(n.pitch))
            .collect();
        let farthest = ys
            .iter()
            .cloned()
            .max_by(|a, b| {
                (a - staff_middle)
                    .abs()
                    .partial_cmp(&(b - staff_middle).abs())
                    .unwrap()
            })
            .unwrap_or(staff_middle);
        let stem_up = farthest > staff_middle;

        // Ledger lines, noteheads, dots, accidentals.
        for (note, &y) in event.notes.iter().zip(&ys) {
            self.draw_ledger_lines(staff_index, x, y, head_w);
            self.glyph(ElementKind::Notehead, Some(note.id.clone()), head, x, y);
            if event.duration.dotted {
                self.glyph(
                    ElementKind::Dot,
                    Some(note.id.clone()),
                    smufl::AUGMENTATION_DOT,
                    x + head_w + 0.35 * self.sp,
                    y - 0.5 * self.sp,
                );
            }
            self.draw_accidental(note, x, y);
        }

        // Stem + flag (whole notes have none).
        let mut stem_x = x;
        let mut tip_y = farthest;
        if event.duration.base_units < 8 {
            let top_y = ys.iter().cloned().fold(f64::INFINITY, f64::min);
            let bottom_y = ys.iter().cloned().fold(f64::NEG_INFINITY, f64::max);
            let stem_len = 3.5 * self.sp;
            let thickness = (self.sp * 0.12).max(1.0);
            let (x1, y1, y2) = if stem_up {
                (x + head_w - thickness / 2.0, bottom_y, top_y - stem_len)
            } else {
                (x + thickness / 2.0, top_y, bottom_y + stem_len)
            };
            stem_x = x1;
            tip_y = y2;
            let note_id = event.notes.first().map(|n| n.id.clone());
            self.push(
                ElementKind::Stem,
                note_id.clone(),
                Primitive::Line { x1, y1, x2: x1, y2, thickness },
                (x1 - thickness / 2.0, y1.min(y2), thickness, (y2 - y1).abs()),
            );
            if with_flag && event.duration.base_units == 1 {
                let flag = if stem_up {
                    smufl::FLAG_8TH_UP
                } else {
                    smufl::FLAG_8TH_DOWN
                };
                self.glyph(ElementKind::Flag, note_id, flag, x1, y2);
            }
        }
        (stem_x, tip_y, stem_up)
    }

    fn draw_beamed_pair(&mut self, a: &Event, b: &Event, staff_index: usize, xa: f64, xb: f64) {
        let (sxa, tya, up_a) = self.draw_event(a, staff_index, xa, false);
        let (sxb, tyb, _up_b) = self.draw_event(b, staff_index, xb, false);
        // v0: the pair beams at the first stem's direction; a level beam at
        // the more extreme tip keeps both stems >= minimum length.
        let beam_y = if up_a { tya.min(tyb) } else { tya.max(tyb) };
        let thickness = 0.5 * self.sp;
        let id = a.notes.first().map(|n| n.id.clone());
        self.push(
            ElementKind::Beam,
            id,
            Primitive::Line { x1: sxa, y1: beam_y, x2: sxb, y2: beam_y, thickness },
            (sxa, beam_y - thickness / 2.0, sxb - sxa, thickness),
        );
    }

    fn draw_ledger_lines(&mut self, staff_index: usize, x: f64, y: f64, head_w: f64) {
        let staff = &self.staves[staff_index];
        let top = staff.top;
        let bottom = staff.bottom();
        let thickness = (self.sp * 0.1).max(1.0);
        let overhang = 0.35 * self.sp;
        let mut line_y = top - self.sp;
        while line_y > y - 0.25 * self.sp {
            self.push(
                ElementKind::LedgerLine,
                None,
                Primitive::Line {
                    x1: x - overhang,
                    y1: line_y,
                    x2: x + head_w + overhang,
                    y2: line_y,
                    thickness,
                },
                (x - overhang, line_y - thickness / 2.0, head_w + 2.0 * overhang, thickness),
            );
            line_y -= self.sp;
        }
        let mut line_y = bottom + self.sp;
        while line_y < y + 0.25 * self.sp {
            self.push(
                ElementKind::LedgerLine,
                None,
                Primitive::Line {
                    x1: x - overhang,
                    y1: line_y,
                    x2: x + head_w + overhang,
                    y2: line_y,
                    thickness,
                },
                (x - overhang, line_y - thickness / 2.0, head_w + 2.0 * overhang, thickness),
            );
            line_y += self.sp;
        }
    }

    /// The accidental glyph a note prints, if any. A glyph appears when the
    /// encoding says so, or when the pitch contradicts the key signature
    /// (ties never re-print — matches the importer subset where tied notes
    /// carry no accidental).
    pub(super) fn accidental_glyph(&self, note: &Note) -> Option<char> {
        let needed = note.explicit_accidental
            || (!note.tie_stop
                && note.pitch.alter != key_alteration(note.pitch.step, self.score.fifths));
        if !needed {
            return None;
        }
        Some(match note.pitch.alter {
            -1 => smufl::ACCIDENTAL_FLAT,
            0 => smufl::ACCIDENTAL_NATURAL,
            _ => smufl::ACCIDENTAL_SHARP,
        })
    }

    fn draw_accidental(&mut self, note: &Note, x: f64, y: f64) {
        let Some(ch) = self.accidental_glyph(note) else {
            return;
        };
        let w = self.glyph_width(ch);
        self.glyph(
            ElementKind::Accidental,
            Some(note.id.clone()),
            ch,
            x - w - 0.25 * self.sp,
            y,
        );
    }

    fn draw_voice_ties(&mut self, voice: &[Event], staff_index: usize, column_x: &HashMap<i32, f64>) {
        for (i, event) in voice.iter().enumerate() {
            for note in &event.notes {
                if !note.tie_start {
                    continue;
                }
                // Find the same pitch in the next event (the tie stop).
                let Some(next) = voice.get(i + 1) else { continue };
                if !next
                    .notes
                    .iter()
                    .any(|n| n.tie_stop && n.pitch.midi() == note.pitch.midi())
                {
                    continue;
                }
                let y = self.staves[staff_index].note_y(note.pitch);
                let head_w = self.glyph_width(Self::notehead_char(event.duration));
                let x1 = column_x[&event.onset_units] + head_w + 0.15 * self.sp;
                let x2 = column_x[&next.onset_units] - 0.15 * self.sp;
                // Bulge away from the staff middle.
                let bulge = if y > self.staves[staff_index].middle() {
                    0.9 * self.sp
                } else {
                    -0.9 * self.sp
                };
                let y_edge = y + bulge.signum() * 0.55 * self.sp;
                self.push(
                    ElementKind::Tie,
                    Some(note.id.clone()),
                    Primitive::Tie { x1, y1: y_edge, x2, y2: y_edge, bulge },
                    (x1, y_edge.min(y_edge + bulge), x2 - x1, bulge.abs()),
                );
            }
        }
    }
}
