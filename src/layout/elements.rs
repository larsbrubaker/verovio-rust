//! Measure content: notes, chords, rests, stems/flags, ledger lines,
//! dots and accidentals, placed on the onset columns `spacing.rs` computes
//! from the geometry in `geometry.rs` (Verovio `src/view_element.cpp`,
//! `src/note.cpp`). Ties are resolved afterwards over the whole score in
//! `ties.rs`.
//!
//! No beaming: Verovio builds beams only from encoded `<beam>` elements
//! (`src/iomusxml.cpp` `ReadMusicXmlBeamStart`, see `docs/porting.md`
//! fact 1), so `<beam>`-less input — the whole v0 subset — engraves every
//! eighth as a flagged note. `<beam>` import is a roadmap item.

use std::collections::HashMap;

use crate::score::{Event, Measure};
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
            self.drawing_staff = Some(staff_index);
            self.draw_voice(voice, staff_index, &column_x);
        }
        self.drawing_staff = None;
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

    fn draw_rest(&mut self, event: &Event, staff_index: usize, x: f64) {
        let rest = self.rest_geometry(event, staff_index);
        let id = event.rest_id.clone();
        self.glyph(ElementKind::Rest, id.clone(), rest.glyph, x, rest.y);
        if let Some((cx, cy)) = rest.dot {
            self.draw_dot(id, x + cx, cy);
        }
    }

    /// An augmentation dot centred at `(center_x, y)`. Verovio draws a
    /// filled circle of `dot_radius` (`View::DrawDot`, `src/view_graph.cpp`
    /// 203–210); this port draws the SMuFL dot glyph centred on the same
    /// point.
    fn draw_dot(&mut self, id: Option<String>, center_x: f64, y: f64) {
        let dot = self.glyph_box(smufl::AUGMENTATION_DOT);
        let x = center_x - (dot.left + dot.right) / 2.0;
        self.glyph(ElementKind::Dot, id, smufl::AUGMENTATION_DOT, x, y);
    }

    /// Engrave one note/chord event: ledger lines, noteheads, dots,
    /// accidentals, stem and flag.
    fn draw_event(&mut self, event: &Event, staff_index: usize, x: f64) {
        let geometry = self.event_geometry(event, staff_index);
        let head_w = geometry.head_w;
        for head in &geometry.heads {
            let id = head.note.id.clone();
            self.draw_ledger_lines(staff_index, x, head.y, head_w);
            self.glyph(ElementKind::Notehead, Some(id.clone()), geometry.head, x, head.y);
            if let Some((cx, cy)) = head.dot {
                self.draw_dot(Some(id.clone()), x + cx, cy);
            }
            if let Some((ch, ax)) = head.accidental {
                self.glyph(ElementKind::Accidental, Some(id), ch, x + ax, head.y);
            }
        }
        if let Some(stem) = &geometry.stem {
            let thickness = self.stem_thickness();
            let x1 = x + stem.x;
            let note_id = event.notes.first().map(|n| n.id.clone());
            self.push(
                ElementKind::Stem,
                note_id.clone(),
                Primitive::Line { x1, y1: stem.y_head, x2: x1, y2: stem.y_tip, thickness },
                (
                    x1 - thickness / 2.0,
                    stem.y_head.min(stem.y_tip),
                    thickness,
                    (stem.y_tip - stem.y_head).abs(),
                ),
            );
            if let Some(flag) = geometry.flag {
                // The flag's origin sits on the stem's left edge
                // (`View::DrawFlag`, `src/view_element.cpp` 925).
                self.glyph(ElementKind::Flag, note_id, flag, x1 - thickness / 2.0, stem.y_tip);
            }
        }
    }

    /// Ledger lines for a note at `y`: `ledgerLineThickness` 0.25 unit
    /// thick, extending `ledgerLineExtension` 0.54 unit past the notehead
    /// on both sides (`CalcLedgerLinesFunctor::CalcForLayerElement`,
    /// `src/calcledgerlinesfunctor.cpp` 75–77: `x - extension` to
    /// `x + 2 * radius + extension`; `View::DrawLedgerLines`,
    /// `src/view_page.cpp` 1407–1450).
    fn draw_ledger_lines(&mut self, staff_index: usize, x: f64, y: f64, head_w: f64) {
        let staff = &self.staves[staff_index];
        let top = staff.top;
        let bottom = staff.bottom();
        let thickness = self.units(self.defaults.ledger_line_thickness).max(1.0);
        let overhang = self.units(self.defaults.ledger_line_extension);
        let mut lines = Vec::new();
        let mut line_y = top - self.sp;
        while line_y > y - 0.25 * self.sp {
            lines.push(line_y);
            line_y -= self.sp;
        }
        let mut line_y = bottom + self.sp;
        while line_y < y + 0.25 * self.sp {
            lines.push(line_y);
            line_y += self.sp;
        }
        for line_y in lines {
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
        }
    }
}
