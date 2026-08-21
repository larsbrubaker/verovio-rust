//! The system-level engraver: walks the measures, casts them off into
//! systems (greedy width or encoded breaks), justifies each system to the
//! system width, and draws the staff furniture (staff lines, barlines).
//! The opening scoreDef (brace, clefs, signatures) is in `scoredef.rs`,
//! the vertical staff spacing in `vertical.rs`, measure content in
//! `spacing.rs` (onset columns), `justify.rs` (the justification scale)
//! and `elements.rs` (notes, rests), ties in `ties.rs`.
//!
//! Each system goes through Verovio's three horizontal phases in order:
//! cast-off on unjustified widths (`CastOffSystemsFunctor` /
//! `CastOffEncodingFunctor`), the justification ratio
//! (`JustifyXFunctor::VisitSystem`), then the measures are drawn with their
//! columns scaled (`JustifyXFunctor::VisitAlignment`). Vertically each
//! system is first laid on the minimum staff spacing, then its staves are
//! pushed apart by the overflow of what was drawn (`AdjustYPosFunctor`,
//! `vertical.rs`) before the staff lines and barlines close it.

use std::ops::Range;

use crate::score::{BarlineStyle, Clef, Measure, Score};
use crate::smufl::metrics::{GlyphBox, ScaledMetrics};

use super::defaults::{EngravingDefaults, VEROVIO};
use super::justify::{justification_scale, last_system_is_justified};
use super::spacing::{MeasureSpacing, Segment};
use super::ties::MeasurePlacement;
use super::{
    Breaks, ElementKind, LaidOutElement, Layout, LayoutOptions, Primitive, StaffGeometry,
    SystemInfo,
};

pub(super) struct Engraver<'a> {
    pub(super) score: &'a Score,
    pub(super) sp: f64,
    pub(super) margin: f64,
    pub(super) staves: Vec<StaffGeometry>,
    pub(super) out: Layout,
    /// Font size of every glyph: one em = four staff spaces.
    pub(super) glyph_size: f64,
    /// Leipzig glyph boxes at this staff space.
    pub(super) metrics: ScaledMetrics,
    /// Verovio's engraving constants (MEI units).
    pub(super) defaults: EngravingDefaults,
    /// Wrap threshold and justification width (see
    /// [`LayoutOptions::system_width`]).
    system_width: Option<f64>,
    min_last_justification: f64,
    breaks: Breaks,
    pub(super) spacing_linear: f64,
    pub(super) spacing_non_linear: f64,
    /// Pre-scale of the duration spacing for the system being laid out
    /// (`m_estimatedJustificationRatio`, see [`Self::estimated_ratios`]);
    /// 1.0 during cast-off.
    pub(super) estimated_ratio: f64,
    /// Staff-line left edge of every system (the page margin — the brace
    /// of a grand staff hangs left of it, in the margin, as in Verovio).
    pub(super) system_left: f64,
    /// Score index of the first measure on the system being filled.
    system_first_measure: usize,
    /// The measure barlines of the system being filled (x, style); drawn
    /// when the system closes, once the staves have their final y.
    system_barlines: Vec<(f64, BarlineStyle)>,
    /// Index into `out.elements` where the system being filled starts.
    pub(super) system_first_element: usize,
    /// The staff each element of `out.elements` was drawn on (parallel
    /// vector; `None` for system furniture) — the vertical pass reads it.
    pub(super) element_staff: Vec<Option<usize>>,
    /// Staff the measure content currently being drawn belongs to.
    pub(super) drawing_staff: Option<usize>,
    /// y of the top of the system row being filled (the page top margin
    /// for the first system, the previous system's bottom aligner plus
    /// `spacingSystem` after).
    pub(super) row_top: f64,
    /// y of the bottom aligner of the last closed system.
    pub(super) system_bottom: f64,
    /// Where every measure landed (system, column x, staff tops), indexed
    /// by score measure — the system-level tie pass (`ties.rs`) reads it
    /// once all systems are drawn.
    pub(super) measure_placements: Vec<MeasurePlacement>,
}

impl<'a> Engraver<'a> {
    pub(super) fn new(score: &'a Score, options: &LayoutOptions) -> Self {
        let sp = options.staff_space;
        let margin = options.margin;
        let mut staves = vec![StaffGeometry { top: margin, space: sp, clef: score.clef }];
        if score.staves == 2 {
            staves.push(StaffGeometry { top: margin, space: sp, clef: Clef::Bass });
        }
        let mut engraver = Self {
            score,
            sp,
            margin,
            staves,
            out: Layout::default(),
            glyph_size: sp * crate::smufl::metrics::EM_IN_STAFF_SPACES,
            metrics: ScaledMetrics::new(sp),
            defaults: VEROVIO,
            system_width: options.system_width,
            min_last_justification: options.min_last_justification,
            breaks: options.breaks,
            spacing_linear: options.spacing_linear,
            spacing_non_linear: options.spacing_non_linear,
            estimated_ratio: 1.0,
            system_left: margin,
            system_first_measure: 0,
            system_barlines: Vec::new(),
            system_first_element: 0,
            element_staff: Vec::new(),
            drawing_staff: None,
            row_top: margin,
            system_bottom: margin,
            measure_placements: Vec::new(),
        };
        engraver.place_staves_default();
        engraver
    }

    /// A length in MEI units (half staff spaces) as layout px.
    pub(super) fn units(&self, units: f64) -> f64 {
        self.defaults.px(units, self.sp)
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
        self.out.elements.push(LaidOutElement { kind, id, primitive, bounds });
        self.element_staff.push(self.drawing_staff);
    }

    /// Draw a glyph with its origin at `(x, y)`; its bounds are the real
    /// Leipzig bounding box at that origin.
    pub(super) fn glyph(
        &mut self,
        kind: ElementKind,
        id: Option<String>,
        ch: char,
        x: f64,
        y: f64,
    ) {
        let size = self.glyph_size;
        let bounds = self.metrics.get(ch).bounds_at(x, y);
        self.push(kind, id, Primitive::Glyph { ch, x, y, size }, bounds);
    }

    /// Bounding-box width of a glyph at the current size (Verovio
    /// `Doc::GetGlyphWidth`): for noteheads this is `2 * radius`.
    pub(super) fn glyph_width(&self, ch: char) -> f64 {
        self.metrics.width(ch)
    }

    /// The scaled box of a glyph.
    pub(super) fn glyph_box(&self, ch: char) -> GlyphBox {
        self.metrics.get(ch)
    }

    pub(super) fn run(mut self) -> Layout {
        let measures = &self.score.measures;

        // Pass 1 — cast-off on the unjustified widths (`CastOffSystems` /
        // `CastOffEncoding` run on the content laid out at ratio 1). A
        // break happens BEFORE a measure (never mid-measure — ties and
        // beams stay intact).
        let mut systems: Vec<(usize, usize, Vec<MeasureSpacing>)> = Vec::new();
        let mut index = 0;
        loop {
            let (end, spacings) = self.cast_off_system(index, systems.is_empty());
            systems.push((index, end, spacings));
            index = end;
            if index >= measures.len() {
                break;
            }
        }
        let estimates = self.estimated_ratios(&systems);

        // Pass 2 — the page's horizontal layout proper: duration spacing
        // pre-scaled by the estimated ratio, then exact justification.
        let mut widest = 0.0f64;
        for (s, (index, end, _)) in systems.into_iter().enumerate() {
            let first = s == 0;
            self.estimated_ratio = estimates[s];
            let spacings: Vec<MeasureSpacing> =
                measures[index..end].iter().map(|m| self.measure_spacing(m)).collect();
            let justified =
                self.system_scale(first, &measures[index..end], &spacings, end == measures.len());
            let scale = justified.map_or(1.0, |(scale, _)| scale);

            if !first {
                self.row_top = self.system_bottom + self.units(self.defaults.spacing_system);
                self.place_staves_default();
            }
            self.system_first_element = self.out.elements.len();
            self.system_barlines.clear();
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
                self.system_barlines.push((x, measure.right_barline));
                x += advance;
            }
            self.adjust_staff_spacing();
            self.end_system(x, end);
            widest = widest.max(x);
        }
        // Ties are control elements resolved over the whole score, after
        // every system has its geometry (Verovio draws them in the
        // system's control-element pass, `View::DrawSystem`).
        self.draw_ties();
        self.finish(widest)
    }


    /// The estimated justification ratio every system's duration spacing
    /// is pre-scaled by before the exact justification
    /// (`CalcAlignmentXPosFunctor::VisitSystem`,
    /// `src/calcalignmentxposfunctor.cpp` 116–124, and
    /// `System::EstimateJustificationRatio`, `src/system.cpp` 425–444):
    /// `(pageContentWidth - nonJustifiable) / justifiable`, dampened by
    /// 0.95 and never below 0.8, from the cast-off widths
    /// (`AlignMeasuresFunctor` with `StoreCastOffSystemWidths`,
    /// `src/doc.cpp` 1104–1107 — at that point only the score's first
    /// measure carries a scoreDef, so a later system's non-justifiable
    /// width is just its barlines). Each system takes its own estimate;
    /// the last system of the score keeps the previous one unless its own
    /// is smaller (a lone system stays at 1.0 unless compressed). Without
    /// a system width nothing is justified and the ratio is 1.
    fn estimated_ratios(&self, systems: &[(usize, usize, Vec<MeasureSpacing>)]) -> Vec<f64> {
        let Some(width) = self.system_width else {
            return vec![1.0; systems.len()];
        };
        let content_width = width - 2.0 * self.margin;
        let mut current = 1.0f64;
        let mut out = Vec::with_capacity(systems.len());
        for (s, (start, end, spacings)) in systems.iter().enumerate() {
            let is_last = s + 1 == systems.len();
            let justifiable: f64 = spacings.iter().map(MeasureSpacing::width).sum();
            let opening = if s == 0 { self.system_start_x(true) - self.margin } else { 0.0 };
            let non_justifiable = opening
                + self.score.measures[*start..*end]
                    .iter()
                    .map(|m| self.measure_barline_advance(m))
                    .sum::<f64>();
            let ratio = if justifiable > 0.0 {
                ((content_width - non_justifiable) / justifiable * 0.95).max(0.8)
            } else {
                1.0
            };
            if !is_last || ratio < current {
                current = ratio;
            }
            out.push(current);
        }
        out
    }

    /// Thin barline stroke width — `barLineWidth` 0.30 unit, never under
    /// one device pixel so the line stays visible at small sizes.
    pub(super) fn barline_thickness(&self) -> f64 {
        self.units(self.defaults.bar_line_width).max(1.0)
    }

    /// Thick barline stroke width — `thickBarlineThickness` 1.0 unit.
    fn thick_barline_thickness(&self) -> f64 {
        self.units(self.defaults.thick_barline_thickness)
    }

    /// Gap between the lines of a compound barline — `barLineSeparation`
    /// 0.8 unit.
    fn barline_separation(&self) -> f64 {
        self.units(self.defaults.bar_line_separation)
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

    /// Staff-line advance past a measure's barline: the measure ends at
    /// the barline's right edge (`ALIGNMENT_MEASURE_END` sits at the
    /// barline's bounding-box right plus `rightMarginRightBarLine` 0,
    /// `AdjustXPosFunctor::VisitLayerElement`, `src/adjustxposfunctor.cpp`
    /// 146–154), and the next measure starts there. For the end barline
    /// the staff lines run to the thick line's right edge.
    fn measure_barline_advance(&self, measure: &Measure) -> f64 {
        match measure.right_barline {
            BarlineStyle::Single => self.barline_advance(),
            BarlineStyle::End => {
                let (thin, thick) = (self.barline_thickness(), self.thick_barline_thickness());
                self.barline_separation() + (thick + thin) / 2.0 + thick / 2.0
            }
        }
    }

    /// Staff-line gap after a thin barline before the next measure: half
    /// the barline's width (its bounding-box right edge).
    fn barline_advance(&self) -> f64 {
        self.barline_thickness() / 2.0
    }

    /// Decide which measures from `start` fill the next system, without
    /// drawing anything: returns the score index one past the system's last
    /// measure and the measures' spacing models. Never breaks before the
    /// first measure of a system: a break flag on the very first measure
    /// would otherwise open an empty system
    /// (`CastOffEncodingFunctor::VisitSb`).
    ///
    /// Width rule (`CastOffSystemsFunctor::VisitMeasure`,
    /// `src/castofffunctor.cpp` 117): a measure breaks the system when
    /// `drawingXRel + width - m_shift + m_currentScoreDefWidth` exceeds
    /// the page content width, where the measures' x and widths are those
    /// of the single un-cast-off content system (`m_shift` is the x of the
    /// system's first measure there). Two consequences the goldens
    /// confirm:
    ///
    /// * only the first measure of the score carries a scoreDef (clef, key
    ///   and time signature) in that content system, so the first system's
    ///   budget includes its opening furniture while every later system is
    ///   filled as if it had none — its clef and key signature are paid
    ///   for by justification (compression) afterwards;
    /// * `m_currentScoreDefWidth` is zero for MusicXML input in 6.2.1: it
    ///   is read from the *target* page's drawing scoreDef (`VisitSystem`,
    ///   217–221), a page created just before the cast-off whose scoreDef
    ///   has no drawing width yet (`View::SetScoreDefDrawingWidth` runs
    ///   when a page is drawn); only a mid-score `<scoreDef>`
    ///   (`VisitScoreDef`, 205) would set it.
    fn cast_off_system(&self, start: usize, first: bool) -> (usize, Vec<MeasureSpacing>) {
        // The content-system x of the first measure: the opening scoreDef
        // sits inside the score's first measure only.
        let mut x = if first { self.system_start_x(true) } else { self.margin };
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

    /// Close the system being filled: brace, staff lines, opening barline,
    /// measure barlines, and record its [`SystemInfo`]. `measure_end` is
    /// the score index one past the system's last measure.
    fn end_system(&mut self, right: f64, measure_end: usize) {
        let left = self.system_left;
        if self.score.staves == 2 {
            self.draw_brace(left);
        }
        self.draw_staff_lines(left, right);
        let barlines = std::mem::take(&mut self.system_barlines);
        let mut barline_x = Vec::with_capacity(barlines.len() + 1);
        barline_x.push(left);
        for (x, style) in barlines {
            self.draw_barline(x, style);
            barline_x.push(x);
        }
        let measures: Range<usize> = self.system_first_measure..measure_end;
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

    fn finish(mut self, right: f64) -> Layout {
        self.out.width = right + self.margin;
        // The last system's bottom aligner (half a staff spacing below the
        // last staff, or its overflow) closes the page content.
        self.out.height = self.system_bottom + self.margin;
        self.out
    }

    fn draw_staff_lines(&mut self, left: f64, right: f64) {
        // `staffLineWidth` 0.15 unit, never under one device pixel.
        let thickness = self.units(self.defaults.staff_line_width).max(1.0);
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
}
