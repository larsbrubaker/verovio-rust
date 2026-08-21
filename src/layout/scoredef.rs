//! The opening scoreDef of a system — brace, clefs, key signature and (on
//! the first system) time signature — laid out the way Verovio's
//! `AdjustXPosFunctor` chains them (`src/adjustxposfunctor.cpp`
//! `VisitMeasure` 205–245, `VisitLayerElement` 93–215,
//! `CalculateXPosOffset` 325–345): every element's bounding box starts
//! `leftMargin<Element>` units past the previous element's bounding-box
//! right plus its `rightMargin<Element>`; the chain starts at the system's
//! left barline width when the system has a start line (grand staff,
//! `hasSystemStartLine` → `m_upcomingMinPos = GetDrawingBarLineWidth`,
//! 228–230) and at zero otherwise. An alignment is shared by all staves,
//! so its x is the maximum the staves need (the bass clef's wider box
//! pushes the key signature of both staves).
//!
//! The measure's left barline has no ink, so it sits exactly at the last
//! scoreDef element's right margin (empty box → `selfLeft = xRel`, no left
//! margin, 325–330) and the first onset column follows from there
//! (`spacing.rs`).
//!
//! Drawing: clefs per `View::DrawClef` (origin at the alignment x, glyph
//! on its staff line); key signatures per `View::DrawKeySig`
//! (`src/view_element.cpp` 1039–1074: one glyph advance plus
//! `TEMP_KEYSIG_STEP` units per accidental); meter signatures per
//! `View::DrawMeterSigFigures` (2049–2110: digits centred on the alignment
//! x plus half the numerator advance, numerator a double unit above the
//! middle line, denominator a double unit below).

use crate::score::Clef;
use crate::smufl;

use super::engraver::Engraver;
use super::{signature_positions, ElementKind, Primitive};

/// The x positions of one system's opening scoreDef.
pub(super) struct ScoreDefLayout {
    /// Glyph origin x of the clefs (shared alignment).
    clef_x: f64,
    /// Origin x of the first key-signature accidental (`None` for C major).
    key_sig_x: Option<f64>,
    /// Centre x of the time-signature digits (`None` after the first
    /// system).
    meter_sig_center: Option<f64>,
    /// Where the first measure starts: the left barline alignment.
    x_start: f64,
}

impl Engraver<'_> {
    /// Key-signature accidental glyph and count.
    fn key_sig_glyph(&self) -> Option<(char, usize)> {
        let fifths = self.score.fifths;
        if fifths == 0 {
            return None;
        }
        let ch = if fifths > 0 { smufl::ACCIDENTAL_SHARP } else { smufl::ACCIDENTAL_FLAT };
        Some((ch, fifths.unsigned_abs() as usize))
    }

    /// Advance from one key-signature accidental to the next: the glyph
    /// advance plus `TEMP_KEYSIG_STEP` units (`View::DrawKeyAccid` +
    /// `DrawKeySig`, `src/view_element.cpp` 1039–1074, 1129–1143).
    fn key_sig_step(&self, ch: char) -> f64 {
        self.glyph_box(ch).advance + self.units(self.defaults.key_sig_step)
    }

    /// The time-signature digits: (numerator, denominator).
    fn meter_sig_digits(&self) -> (char, char) {
        // v0 subset: beats ≤ 9 (single digit), denominator 4.
        let beats = (self.score.beats_per_measure as u32).min(9);
        (smufl::time_sig_digit(beats), smufl::time_sig_digit(4))
    }

    /// Lay out the scoreDef chain for a system (`first`: with the time
    /// signature).
    pub(super) fn score_def_layout(&self, first: bool) -> ScoreDefLayout {
        let d = self.defaults;
        // `hasSystemStartLine`: a grand staff draws a system start line;
        // the clef clears its width.
        let mut min_pos = self.system_left;
        if self.score.staves == 2 {
            min_pos += self.barline_thickness();
        }

        // Clefs: one alignment, the origin the farthest any staff needs.
        let clef_boxes: Vec<_> = self
            .staves
            .iter()
            .map(|s| self.glyph_box(Self::clef_glyph(s.clef).0))
            .collect();
        let clef_x = clef_boxes
            .iter()
            .map(|b| min_pos + self.units(d.left_margin_clef) - b.left)
            .fold(f64::NEG_INFINITY, f64::max);
        let clef_right = clef_boxes
            .iter()
            .map(|b| clef_x + b.right)
            .fold(f64::NEG_INFINITY, f64::max);
        min_pos = clef_right + self.units(d.right_margin_clef);

        // Key signature.
        let key_sig_x = self.key_sig_glyph().map(|(ch, count)| {
            let glyph = self.glyph_box(ch);
            let x = min_pos + self.units(d.left_margin_key_sig) - glyph.left;
            let right = x + (count - 1) as f64 * self.key_sig_step(ch) + glyph.right;
            min_pos = right + self.units(d.right_margin_key_sig);
            x
        });

        // Time signature (first system only).
        let meter_sig_center = first.then(|| {
            let (num, den) = self.meter_sig_digits();
            let (num_box, den_box) = (self.glyph_box(num), self.glyph_box(den));
            let bbox_left = min_pos + self.units(d.left_margin_meter_sig);
            // Each digit is centred on the same x; the union box's left
            // edge is the leftmost of the two.
            let left_reach = [num_box, den_box]
                .iter()
                .map(|b| b.advance / 2.0 - b.left)
                .fold(f64::NEG_INFINITY, f64::max);
            let center = bbox_left + left_reach;
            let right = [num_box, den_box]
                .iter()
                .map(|b| center - b.advance / 2.0 + b.right)
                .fold(f64::NEG_INFINITY, f64::max);
            min_pos = right + self.units(d.right_margin_meter_sig);
            center
        });

        ScoreDefLayout { clef_x, key_sig_x, meter_sig_center, x_start: min_pos }
    }

    /// Where the first measure of a system starts (the x `begin_system`
    /// returns), computed without drawing.
    pub(super) fn system_start_x(&self, first: bool) -> f64 {
        self.score_def_layout(first).x_start
    }

    /// Clef glyph and the staff line (from the top) its origin sits on:
    /// the G clef on the G line, the F clef on the F line
    /// (`View::DrawClef`, `src/view_element.cpp`; `src/clef.cpp`).
    fn clef_glyph(clef: Clef) -> (char, i32) {
        match clef {
            Clef::Treble => (smufl::G_CLEF, 3),
            Clef::Bass => (smufl::F_CLEF, 1),
        }
    }

    /// Open a system at the left margin: clefs, key signature — and the
    /// time signature on the first system only (engraving convention).
    /// Returns the x where the first measure starts (`system_start_x`).
    /// The brace is drawn when the system closes (its height follows the
    /// final staff positions).
    pub(super) fn begin_system(&mut self, first: bool) -> f64 {
        let layout = self.score_def_layout(first);
        for i in 0..self.staves.len() {
            self.drawing_staff = Some(i);
            let (ch, line) = Self::clef_glyph(self.staves[i].clef);
            let y = self.staves[i].line_y(line);
            self.glyph(ElementKind::Clef, None, ch, layout.clef_x, y);
            if let Some(x) = layout.key_sig_x {
                self.draw_key_signature(i, x);
            }
            if let Some(center) = layout.meter_sig_center {
                self.draw_time_signature(i, center);
            }
        }
        self.drawing_staff = None;
        layout.x_start
    }

    fn draw_key_signature(&mut self, staff: usize, x: f64) {
        let Some((ch, count)) = self.key_sig_glyph() else {
            return;
        };
        let sharp = ch == smufl::ACCIDENTAL_SHARP;
        let step = self.key_sig_step(ch);
        let positions = signature_positions(self.staves[staff].clef, sharp);
        for (k, (_step, half_steps_below_top)) in positions.iter().take(count).enumerate() {
            let y = self.staves[staff].top + *half_steps_below_top as f64 * self.sp * 0.5;
            self.glyph(ElementKind::KeySignature, None, ch, x + k as f64 * step, y);
        }
    }

    /// Numerator on the second line from the top, denominator on the
    /// fourth; each digit centred on `center` (SMuFL time-signature digits
    /// are centred vertically on their origin).
    fn draw_time_signature(&mut self, staff: usize, center: f64) {
        let (num, den) = self.meter_sig_digits();
        let num_y = self.staves[staff].line_y(1);
        let den_y = self.staves[staff].line_y(3);
        for (ch, y) in [(num, num_y), (den, den_y)] {
            let x = center - self.glyph_box(ch).advance / 2.0;
            self.glyph(ElementKind::TimeSignature, None, ch, x, y);
        }
    }

    /// The brace of a grand staff, hanging in the left margin: its right
    /// edge one unit left of the staff lines (`View::DrawBrace`,
    /// `src/view_page.cpp` 592–594). Verovio draws a two-unit-wide bezier
    /// by default; this port draws the Leipzig brace glyph scaled to the
    /// staff group's height (the glyph is one em tall, `data/Leipzig.xml`
    /// 389), so its width follows the glyph's aspect ratio.
    pub(super) fn draw_brace(&mut self, staff_left: f64) {
        let top = self.staves[0].top;
        let bottom = self.staves[1].bottom();
        let size = bottom - top;
        let metrics = self.metrics.get(smufl::BRACE);
        // Scale the em-sized box to the brace's own size.
        let k = size / self.metrics.em();
        let width = metrics.width() * k;
        let x = staff_left - self.units(self.defaults.brace_gap) - metrics.right * k;
        self.push(
            ElementKind::Brace,
            None,
            Primitive::Glyph { ch: smufl::BRACE, x, y: bottom, size },
            (x + metrics.left * k, bottom - metrics.above * k, width, metrics.height() * k),
        );
    }
}
