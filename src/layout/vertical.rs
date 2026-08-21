//! Vertical placement of a system's staves — the port of Verovio's
//! `StaffAlignment::GetMinimumSpacing` / `CalcMinimumRequiredSpacing`
//! (`src/verticalaligner.cpp` 578–689) and `AdjustYPosFunctor::
//! VisitStaffAlignment` (`src/adjustyposfunctor.cpp` 38–51), with the
//! overflow bookkeeping of `CalcBBoxOverflowsFunctor::VisitLayerElement`
//! (`src/calcbboxoverflowsfunctor.cpp` 100–170).
//!
//! Every staff alignment has a *default* spacing above it — half of
//! `spacingStaff` for the first staff of the system, `spacingStaff` for a
//! staff below another (a brace group without `spacingBraceGroup` set
//! takes the same), and half again for the bottom aligner that closes the
//! system — and a *required* spacing from the ink that overflows the
//! staves' own five lines: for the first staff its overflow above (or the
//! scoreDef clef's, kept apart), for the others the larger of the
//! previous staff's overflow below and this staff's overflow above plus
//! the staff bottom margin, for the bottom aligner the last staff's
//! overflow below. Where the requirement exceeds the default the staff
//! and everything after it shift down by the difference (cumulative).
//! Systems then follow each other at `spacingSystem` below the previous
//! bottom aligner (`AlignSystemsFunctor::VisitSystem`,
//! `src/alignfunctor.cpp` 824–839).
//!
//! v0: the horizontal-overlap refinement (`AdjustStaffOverlap`, which only
//! pushes when the overflowing boxes actually overlap in x) and the
//! floating positioners (ties) are not part of the overflow.

use super::engraver::Engraver;
use super::{ElementKind, Primitive};

impl Engraver<'_> {
    /// Put the staves of the system being opened on their default spacing
    /// from `row_top`: half `spacingStaff` above the first, `spacingStaff`
    /// between staves.
    pub(super) fn place_staves_default(&mut self) {
        let half = self.units(self.defaults.spacing_staff / 2.0);
        let staff_gap = self.units(self.defaults.spacing_staff);
        let mut top = self.row_top + half;
        for staff in &mut self.staves {
            staff.top = top;
            top = staff.bottom() + staff_gap;
        }
        self.system_bottom = self.staves.last().unwrap().bottom() + half;
    }

    /// After the system's content is drawn: measure each staff's overflow,
    /// push staves apart where the ink needs more than the default
    /// spacing, and settle the bottom aligner.
    pub(super) fn adjust_staff_spacing(&mut self) {
        let n = self.staves.len();
        let mut above = vec![0.0f64; n];
        let mut below = vec![0.0f64; n];
        let mut clef_above = vec![0.0f64; n];
        // Overflow only counts past half a staff line's width
        // (`CalcBBoxOverflowsFunctor`, 144 / 158).
        let threshold = self.units(self.defaults.staff_line_width) / 2.0;
        for (element, staff) in self.out.elements[self.system_first_element..]
            .iter()
            .zip(&self.element_staff[self.system_first_element..])
        {
            let Some(s) = *staff else { continue };
            let (_, top, _, h) = element.bounds;
            let over_above = self.staves[s].top - top;
            let over_below = top + h - self.staves[s].bottom();
            if element.kind == ElementKind::Clef {
                // The scoreDef clef is kept out of the general overflow
                // (`isScoreDefClef`, 138–141).
                if over_above > threshold {
                    clef_above[s] = clef_above[s].max(over_above);
                }
                continue;
            }
            if over_above > threshold {
                above[s] = above[s].max(over_above);
            }
            if over_below > threshold {
                below[s] = below[s].max(over_below);
            }
        }

        let half = self.units(self.defaults.spacing_staff / 2.0);
        let staff_gap = self.units(self.defaults.spacing_staff);
        let bottom_margin = self.units(self.defaults.default_bottom_margin);
        let mut shift = 0.0;
        for s in 0..n {
            let (default, required) = if s == 0 {
                (half, above[0].max(clef_above[0]))
            } else {
                (staff_gap, below[s - 1].max(above[s]) + bottom_margin)
            };
            if required > default {
                shift += required - default;
            }
            if shift > 0.0 {
                self.shift_staff(s, shift);
            }
        }
        // The bottom aligner: half a staff spacing, or the last staff's
        // overflow below (no margin, `CalcMinimumRequiredSpacing` 686).
        let last = &self.staves[n - 1];
        self.system_bottom = last.bottom() + half.max(below[n - 1]);
    }

    /// Move staff `s` of the system being filled, and everything drawn on
    /// it, down by `dy`.
    fn shift_staff(&mut self, s: usize, dy: f64) {
        self.staves[s].top += dy;
        for (element, staff) in self.out.elements[self.system_first_element..]
            .iter_mut()
            .zip(&self.element_staff[self.system_first_element..])
        {
            if *staff != Some(s) {
                continue;
            }
            match &mut element.primitive {
                Primitive::Line { y1, y2, .. } => {
                    *y1 += dy;
                    *y2 += dy;
                }
                Primitive::Glyph { y, .. } => *y += dy,
                Primitive::Tie { y1, y2, .. } => {
                    *y1 += dy;
                    *y2 += dy;
                }
            }
            element.bounds.1 += dy;
            if let Some(id) = &element.id {
                if let Some(bounds) = self.out.bounds_by_id.get_mut(id) {
                    if *bounds == (element.bounds.0, element.bounds.1 - dy, element.bounds.2, element.bounds.3) {
                        bounds.1 += dy;
                    }
                }
            }
        }
        // The measures of this system record their staff tops for the tie
        // pass.
        let system = self.out.systems.len();
        for placement in self.measure_placements.iter_mut().filter(|p| p.system == system) {
            placement.staff_tops[s] += dy;
        }
    }
}
