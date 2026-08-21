//! Measure content: notes, chords, rests, stems/flags, ledger lines and
//! accidentals, placed on the onset columns `spacing.rs` computes (Verovio
//! `src/view_element.cpp`, `src/note.cpp`). Ties are resolved afterwards
//! over the whole score in `ties.rs`.
//!
//! No beaming: Verovio builds beams only from encoded `<beam>` elements
//! (`src/iomusxml.cpp` `ReadMusicXmlBeamStart`, see `docs/porting.md`
//! fact 1), so `<beam>`-less input — the whole v0 subset — engraves every
//! eighth as a flagged note. `<beam>` import is a roadmap item.

use std::collections::HashMap;

use crate::score::{Duration, Event, Measure, Note};
use crate::smufl;

use super::engraver::Engraver;
use super::spacing::MeasureSpacing;
use super::ties::MeasurePlacement;
use super::{ElementKind, Primitive};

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
        self.measure_placements.push(MeasurePlacement {
            // The system being filled is pushed when it closes.
            system: self.out.systems.len(),
            x_start,
            staff_tops: self.staves.iter().map(|s| s.top).collect(),
            column_x,
        });
        right
    }

    fn draw_voice(&mut self, voice: &[Event], staff_index: usize, column_x: &HashMap<i32, f64>) {
        for event in voice {
            let x = column_x[&event.onset_units];
            if event.is_rest() {
                self.draw_rest(event, staff_index, x);
            } else {
                self.draw_event(event, staff_index, x);
            }
        }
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
            // Rests sit on a line (middle line; the whole rest hangs from
            // the line above), so the dot moves up into the space above
            // (`CalcDotsFunctor::VisitRest`, `src/calcdotsfunctor.cpp`
            // 147–150: an even loc gets +1).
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

    /// Engrave one note/chord event: ledger lines, noteheads, dots,
    /// accidentals, stem and flag.
    fn draw_event(&mut self, event: &Event, staff_index: usize, x: f64) {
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
                // `Note::CalcDotLocations` (`src/note.cpp` 1012–1025): the
                // dot takes the note's staff location, shifted into the
                // space above when the note sits on a line (one layer →
                // always upward); in a space it stays at the note's y.
                // v0: chord dots are placed per note by the same rule
                // (Verovio's chord-wide collision pass is a later step).
                let dot_y = if self.staves[staff_index].on_line(note.pitch) {
                    y - 0.5 * self.sp
                } else {
                    y
                };
                self.glyph(
                    ElementKind::Dot,
                    Some(note.id.clone()),
                    smufl::AUGMENTATION_DOT,
                    x + head_w + 0.35 * self.sp,
                    dot_y,
                );
            }
            self.draw_accidental(note, x, y);
        }

        // Stem + flag (whole notes have none).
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
            let note_id = event.notes.first().map(|n| n.id.clone());
            self.push(
                ElementKind::Stem,
                note_id.clone(),
                Primitive::Line { x1, y1, x2: x1, y2, thickness },
                (x1 - thickness / 2.0, y1.min(y2), thickness, (y2 - y1).abs()),
            );
            if event.duration.base_units == 1 {
                let flag = if stem_up {
                    smufl::FLAG_8TH_UP
                } else {
                    smufl::FLAG_8TH_DOWN
                };
                self.glyph(ElementKind::Flag, note_id, flag, x1, y2);
            }
        }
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

    /// The accidental glyph a note prints, if any: only an explicit
    /// `<accidental>` draws one. Verovio's importer writes `@accid` only
    /// from `<accidental>`; a note without it carries `@accid.ges` alone
    /// (from the key signature / measure carry) and `DrawAccid` returns
    /// early without `@accid` (`src/iomusxml.cpp` 3120–3190,
    /// `src/view_element.cpp` 255–259; `docs/porting.md` fact 2). The
    /// glyph follows the spelled `<alter>` — v0 simplification of reading
    /// the `<accidental>` text, identical for well-formed input.
    pub(super) fn accidental_glyph(&self, note: &Note) -> Option<char> {
        if !note.explicit_accidental {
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
}
