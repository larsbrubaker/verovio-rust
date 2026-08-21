//! The system-level engraver: walks the measures, casts them off into
//! systems (greedy width or encoded breaks), justifies each system to the
//! system width, and draws the staff furniture (staff lines, brace, clefs,
//! signatures, barlines). Measure content is in `spacing.rs` (onset
//! columns), `justify.rs` (the justification scale) and `elements.rs`
//! (notes, rests, ties).
//!
//! Each system goes through Verovio's three horizontal phases in order:
//! cast-off on unjustified widths (`CastOffSystemsFunctor` /
//! `CastOffEncodingFunctor`), the justification ratio
//! (`JustifyXFunctor::VisitSystem`), then the measures are drawn with their
//! columns scaled (`JustifyXFunctor::VisitAlignment`).

use std::ops::Range;

use crate::score::{BarlineStyle, Clef, Measure, Score};
use crate::smufl;

use super::justify::{justification_scale, last_system_is_justified};
use super::spacing::{MeasureSpacing, Segment};
use super::ties::MeasurePlacement;
use super::{
    signature_positions, Breaks, ElementKind, LaidOutElement, Layout, LayoutOptions, Primitive,
    StaffGeometry, SystemInfo,
};

pub(super) struct Engraver<'a> {
    pub(super) score: &'a Score,
    pub(super) sp: f64,
    pub(super) margin: f64,
    pub(super) staves: Vec<StaffGeometry>,
    pub(super) out: Layout,
    pub(super) glyph_size: f64,
    /// Wrap threshold and justification width (see
    /// [`LayoutOptions::system_width`]).
    system_width: Option<f64>,
    min_last_justification: f64,
    breaks: Breaks,
    pub(super) spacing_linear: f64,
    pub(super) spacing_non_linear: f64,
    /// Staff-line left edge of the system being filled.
    system_left: f64,
    /// Score index of the first measure on the system being filled.
    system_first_measure: usize,
    /// Barline x positions of the system being filled (per measure; the
    /// opening barline is prepended when the system closes).
    system_barlines: Vec<f64>,
    /// Where every measure landed (system, column x, staff tops), indexed
    /// by score measure — the system-level tie pass (`ties.rs`) reads it
    /// once all systems are drawn.
    pub(super) measure_placements: Vec<MeasurePlacement>,
}

impl<'a> Engraver<'a> {
    pub(super) fn new(score: &'a Score, options: &LayoutOptions) -> Self {
        let sp = options.staff_space;
        let margin = options.margin;
        // Room for two ledger lines above the treble staff.
        let top = margin + 3.0 * sp;
        let mut staves = vec![StaffGeometry {
            top,
            space: sp,
            clef: score.clef,
        }];
        if score.staves == 2 {
            // v0: fixed staff distance of 9 spaces between staff bottoms/tops.
            staves.push(StaffGeometry {
                top: top + 4.0 * sp + 9.0 * sp,
                space: sp,
                clef: Clef::Bass,
            });
        }
        Self {
            score,
            sp,
            margin,
            staves,
            out: Layout::default(),
            // SMuFL convention: 1 em = 4 staff spaces.
            glyph_size: 4.0 * sp,
            system_width: options.system_width,
            min_last_justification: options.min_last_justification,
            breaks: options.breaks,
            spacing_linear: options.spacing_linear,
            spacing_non_linear: options.spacing_non_linear,
            system_left: margin,
            system_first_measure: 0,
            system_barlines: Vec::new(),
            measure_placements: Vec::new(),
        }
    }

    pub(super) fn push(
        &mut self,
        kind: ElementKind,
        id: Option<String>,
        primitive: Primitive,
        bounds: (f64, f64, f64, f64),
    ) {
        if let Some(id) = &id {
            // First primitive of an id (the notehead / the rest glyph) owns
            // the queryable bounds.
            self.out.bounds_by_id.entry(id.clone()).or_insert(bounds);
        }
        self.out.elements.push(LaidOutElement {
            kind,
            id,
            primitive,
            bounds,
        });
    }

    pub(super) fn glyph(
        &mut self,
        kind: ElementKind,
        id: Option<String>,
        ch: char,
        x: f64,
        y: f64,
    ) {
        // v0: bounds approximate the glyph cell from em fractions (accurate
        // metadata-driven boxes arrive with the font-metadata port).
        let w = self.glyph_width(ch);
        let h = self.glyph_size;
        let size = self.glyph_size;
        self.push(
            kind,
            id,
            Primitive::Glyph { ch, x, y, size },
            (x, y - h * 0.5, w, h),
        );
    }

    /// Advance width of a SMuFL glyph at the current size. Notehead-class
    /// glyphs in Leipzig advance ~1.18 staff spaces; clefs/rests wider.
    /// v0: fixed table (font-metadata port will replace it).
    pub(super) fn glyph_width(&self, ch: char) -> f64 {
        let spaces = match ch {
            smufl::NOTEHEAD_WHOLE => 1.7,
            smufl::NOTEHEAD_HALF | smufl::NOTEHEAD_BLACK => 1.18,
            smufl::G_CLEF | smufl::F_CLEF => 2.6,
            smufl::ACCIDENTAL_SHARP => 1.0,
            smufl::ACCIDENTAL_FLAT => 0.9,
            smufl::ACCIDENTAL_NATURAL => 0.7,
            smufl::REST_WHOLE | smufl::REST_HALF => 1.3,
            smufl::REST_QUARTER => 1.1,
            smufl::REST_8TH => 1.0,
            smufl::AUGMENTATION_DOT => 0.4,
            _ => 1.8, // time-sig digits, brace column
        };
        spaces * self.sp
    }

    pub(super) fn run(mut self) -> Layout {
        let measures = &self.score.measures;

        let mut index = 0;
        let mut first = true;
        let mut widest = 0.0f64;
        loop {
            // Cast-off happens BEFORE a measure (never mid-measure — ties and
            // beams stay intact), on unjustified widths.
            let (end, spacings) = self.cast_off_system(index, first);
            let justified =
                self.system_scale(first, &measures[index..end], &spacings, end == measures.len());
            let scale = justified.map_or(1.0, |(scale, _)| scale);

            if !first {
                self.next_system_row();
            }
            let mut x = self.begin_system(first);
            self.system_first_measure = index;
            for (i, (measure, spacing)) in measures[index..end].iter().zip(&spacings).enumerate() {
                x = self.draw_measure(measure, spacing, x, scale);
                let advance = self.measure_barline_advance(measure);
                if i + 1 == spacings.len() {
                    // A justified system lands on its target by
                    // construction; absorb the floating-point drift of the
                    // summed segments so the last barline, the system's
                    // right edge and the layout width are exact.
                    if let Some((_, target)) = justified {
                        let drift = target - advance - x;
                        if drift.abs() < 1e-6 {
                            x += drift;
                        }
                    }
                }
                self.draw_barline(x, measure.right_barline);
                self.system_barlines.push(x);
                x += advance;
            }
            self.end_system(x, end);
            widest = widest.max(x);

            index = end;
            first = false;
            if index >= measures.len() {
                break;
            }
        }
        // Ties are control elements resolved over the whole score, after
        // every system has its geometry (Verovio draws them in the
        // system's control-element pass, `View::DrawSystem`).
        self.draw_ties();
        self.finish(widest)
    }

    /// Thin barline stroke width — Verovio `barLineWidth` 0.30 unit
    /// (`src/options.cpp` 1236), a unit being half a staff space.
    pub(super) fn barline_thickness(&self) -> f64 {
        (self.sp * 0.15).max(1.0)
    }

    /// Thick barline stroke width — `thickBarlineThickness` 1.0 unit
    /// (`src/options.cpp` 1549).
    fn thick_barline_thickness(&self) -> f64 {
        0.5 * self.sp
    }

    /// Gap between the lines of a compound barline — `barLineSeparation`
    /// 0.8 unit (`src/options.cpp` 1232).
    fn barline_separation(&self) -> f64 {
        0.4 * self.sp
    }

    /// A measure's right barline at `x` (`View::DrawBarLine`,
    /// `src/view_page.cpp` 815–830, 911–913): the single form is one thin
    /// line; the end form adds the thick line `barLineSeparation` plus
    /// half of both widths to the right. Both lines are `Barline` elements;
    /// `SystemInfo::barline_x` records the thin line's x.
    fn draw_barline(&mut self, x: f64, style: BarlineStyle) {
        let top = self.staves[0].top;
        let bottom = self.staves.last().unwrap().bottom();
        let thin = self.barline_thickness();
        self.push(
            ElementKind::Barline,
            None,
            Primitive::Line { x1: x, y1: top, x2: x, y2: bottom, thickness: thin },
            (x - thin / 2.0, top, thin, bottom - top),
        );
        if style == BarlineStyle::End {
            let thick = self.thick_barline_thickness();
            let x2 = x + self.barline_separation() + (thick + thin) / 2.0;
            self.push(
                ElementKind::Barline,
                None,
                Primitive::Line { x1: x2, y1: top, x2, y2: bottom, thickness: thick },
                (x2 - thick / 2.0, top, thick, bottom - top),
            );
        }
    }

    /// Staff-line advance past a measure's barline: the plain gap for a
    /// single barline; for the end barline the staff lines run to the thick
    /// line's right edge.
    fn measure_barline_advance(&self, measure: &Measure) -> f64 {
        match measure.right_barline {
            BarlineStyle::Single => self.barline_advance(),
            BarlineStyle::End => {
                let (thin, thick) = (self.barline_thickness(), self.thick_barline_thickness());
                self.barline_separation() + (thick + thin) / 2.0 + thick / 2.0
            }
        }
    }

    /// Staff-line gap after a measure's barline before the next measure.
    fn barline_advance(&self) -> f64 {
        0.4 * self.sp
    }

    /// Decide which measures from `start` fill the next system, without
    /// drawing anything: returns the score index one past the system's last
    /// measure and the measures' spacing models. Never breaks before the
    /// first measure of a system: a break flag on the very first measure
    /// would otherwise open an empty system
    /// (`CastOffEncodingFunctor::VisitSb`).
    fn cast_off_system(&self, start: usize, first: bool) -> (usize, Vec<MeasureSpacing>) {
        let mut x = self.system_start_x(first);
        let mut end = start;
        let mut spacings = Vec::new();
        for (index, measure) in self.score.measures.iter().enumerate().skip(start) {
            let spacing = self.measure_spacing(measure);
            let barline_advance = self.measure_barline_advance(measure);
            let break_before = end > start
                && match self.breaks {
                    // Verovio `CastOffEncodingDoc`: `<sb/>` decides, width
                    // is ignored.
                    Breaks::Encoded => measure.system_break_before,
                    // Greedy width fill (`CastOffDoc`).
                    Breaks::Auto => self.system_width.is_some_and(|max_width| {
                        let projected = x + spacing.width() + barline_advance + self.margin;
                        projected > max_width
                    }),
                };
            if break_before {
                break;
            }
            x += spacing.width() + barline_advance;
            spacings.push(spacing);
            end = index + 1;
        }
        (end, spacings)
    }

    /// The justification scale of a system and the right edge it targets
    /// (`JustifyXFunctor::VisitSystem`, see `justify.rs`); `None` without a
    /// system width, or for a last system that the `minLastJustification`
    /// rule leaves ragged.
    fn system_scale(
        &self,
        first: bool,
        measures: &[Measure],
        spacings: &[MeasureSpacing],
        is_last: bool,
    ) -> Option<(f64, f64)> {
        let width = self.system_width?;
        let segments: Vec<Segment> = spacings
            .iter()
            .flat_map(|s| s.segments.iter().copied())
            .collect();
        // Non-justifiable: the left margin and opening furniture (Verovio's
        // scoreDef), plus each measure's barline gap; the right margin is
        // taken off the target instead.
        let non_justifiable = self.system_start_x(first)
            + measures
                .iter()
                .map(|m| self.measure_barline_advance(m))
                .sum::<f64>();
        let target = width - self.margin;
        let scale = justification_scale(&segments, non_justifiable, target);
        if is_last && !last_system_is_justified(scale, self.min_last_justification) {
            return None;
        }
        Some((scale, target))
    }

    /// Where the first measure of a system starts (the x `begin_system`
    /// returns), computed without drawing.
    fn system_start_x(&self, first: bool) -> f64 {
        let mut x = self.margin;
        if self.score.staves == 2 {
            x += self.brace_advance();
        }
        x += self.clef_advance();
        x += self.key_signature_width();
        if first {
            x += self.time_signature_advance();
        }
        x + self.sp // breathing room before the first note
    }

    /// Open a system at the left margin: brace, clefs, key signature — and
    /// the time signature on the first system only (engraving convention).
    /// Returns the x where the first measure starts (`system_start_x`).
    fn begin_system(&mut self, first: bool) -> f64 {
        self.system_barlines.clear();
        let mut x = self.margin;
        if self.score.staves == 2 {
            x += self.draw_brace(x);
        }
        self.system_left = x;
        x += self.draw_clefs(x);
        x += self.draw_key_signature(x);
        if first {
            x += self.draw_time_signature(x);
        }
        x + self.sp // breathing room before the first note
    }

    /// Close the system being filled: staff lines + opening barline, and
    /// record its [`SystemInfo`]. `measure_end` is the score index one past
    /// the system's last measure.
    fn end_system(&mut self, right: f64, measure_end: usize) {
        let brace_inset = if self.score.staves == 2 { 1.2 * self.sp } else { 0.0 };
        let left = self.system_left - brace_inset;
        self.draw_staff_lines(left, right);
        let measures: Range<usize> = self.system_first_measure..measure_end;
        let mut barline_x = Vec::with_capacity(self.system_barlines.len() + 1);
        barline_x.push(left);
        barline_x.append(&mut self.system_barlines);
        self.out.systems.push(SystemInfo {
            index: self.out.systems.len(),
            measure_count: measures.len(),
            measures,
            left,
            right,
            staff_top: self.staves[0].top,
            barline_x,
        });
    }

    /// Move the staff grid down one system row.
    fn next_system_row(&mut self) {
        // Below-ledger room for this row + above-ledger room for the next
        // + a two-space system gap.
        let stride =
            self.staves.last().unwrap().bottom() - self.staves[0].top + 8.0 * self.sp;
        for staff in &mut self.staves {
            staff.top += stride;
        }
    }

    fn finish(mut self, right: f64) -> Layout {
        self.out.width = right + self.margin;
        let bottom = self
            .staves
            .last()
            .map(|s| s.bottom())
            .unwrap_or(self.margin)
            // Room for two ledger lines below.
            + 3.0 * self.sp;
        self.out.height = bottom + self.margin;
        self.out
    }

    fn draw_staff_lines(&mut self, left: f64, right: f64) {
        let thickness = (self.sp * 0.08).max(1.0);
        for staff in 0..self.staves.len() {
            for line in 0..5 {
                let y = self.staves[staff].line_y(line);
                self.push(
                    ElementKind::StaffLine,
                    None,
                    Primitive::Line { x1: left, y1: y, x2: right, y2: y, thickness },
                    (left, y - thickness / 2.0, right - left, thickness),
                );
            }
        }
        // Opening barline connecting the system.
        let top = self.staves[0].top;
        let bottom = self.staves.last().unwrap().bottom();
        let bar_thickness = self.barline_thickness();
        self.push(
            ElementKind::Barline,
            None,
            Primitive::Line { x1: left, y1: top, x2: left, y2: bottom, thickness: bar_thickness },
            (left - bar_thickness / 2.0, top, bar_thickness, bottom - top),
        );
    }

    fn draw_brace(&mut self, x: f64) -> f64 {
        let top = self.staves[0].top;
        let bottom = self.staves[1].bottom();
        // The brace glyph spans one em per staff; scale to the system.
        let size = bottom - top;
        self.push(
            ElementKind::Brace,
            None,
            Primitive::Glyph { ch: smufl::BRACE, x, y: bottom, size },
            (x, top, 1.0 * self.sp, bottom - top),
        );
        self.brace_advance()
    }

    fn brace_advance(&self) -> f64 {
        1.6 * self.sp
    }

    fn draw_clefs(&mut self, x: f64) -> f64 {
        for i in 0..self.staves.len() {
            let (ch, line) = match self.staves[i].clef {
                Clef::Treble => (smufl::G_CLEF, 3), // G line, second from bottom
                Clef::Bass => (smufl::F_CLEF, 1),   // F line, second from top
            };
            let y = self.staves[i].line_y(line);
            self.glyph(ElementKind::Clef, None, ch, x + 0.3 * self.sp, y);
        }
        self.clef_advance()
    }

    fn clef_advance(&self) -> f64 {
        3.4 * self.sp
    }

    /// Width the key signature advances (zero for C major / A minor):
    /// one glyph step per accidental plus a gap.
    fn key_signature_width(&self) -> f64 {
        let fifths = self.score.fifths;
        if fifths == 0 {
            return 0.0;
        }
        let ch = if fifths > 0 {
            smufl::ACCIDENTAL_SHARP
        } else {
            smufl::ACCIDENTAL_FLAT
        };
        let step_width = self.glyph_width(ch) + 0.1 * self.sp;
        fifths.unsigned_abs() as f64 * step_width + 0.6 * self.sp
    }

    fn draw_key_signature(&mut self, x: f64) -> f64 {
        let fifths = self.score.fifths;
        if fifths == 0 {
            return 0.0;
        }
        let count = fifths.unsigned_abs() as usize;
        let sharp = fifths > 0;
        let ch = if sharp {
            smufl::ACCIDENTAL_SHARP
        } else {
            smufl::ACCIDENTAL_FLAT
        };
        let step_width = self.glyph_width(ch) + 0.1 * self.sp;
        for i in 0..self.staves.len() {
            let positions = signature_positions(self.staves[i].clef, sharp);
            for (k, (_step, half_steps_below_top)) in positions.iter().take(count).enumerate() {
                let y = self.staves[i].top + *half_steps_below_top as f64 * self.sp * 0.5;
                self.glyph(
                    ElementKind::KeySignature,
                    None,
                    ch,
                    x + k as f64 * step_width,
                    y,
                );
            }
        }
        self.key_signature_width()
    }

    fn draw_time_signature(&mut self, x: f64) -> f64 {
        let beats = self.score.beats_per_measure;
        for i in 0..self.staves.len() {
            // Numerator sits on the second line from the top, denominator on
            // the fourth (SMuFL digits are centered on the baseline point).
            let num_y = self.staves[i].line_y(1);
            let den_y = self.staves[i].line_y(3);
            for (value, y) in [(beats as u32, num_y), (4u32, den_y)] {
                // v0 subset: beats ≤ 9 (single digit).
                self.glyph(
                    ElementKind::TimeSignature,
                    None,
                    smufl::time_sig_digit(value.min(9)),
                    x,
                    y,
                );
            }
        }
        self.time_signature_advance()
    }

    fn time_signature_advance(&self) -> f64 {
        2.4 * self.sp
    }
}
