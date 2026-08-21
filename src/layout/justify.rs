//! Horizontal justification — the port of Verovio's `JustifyXFunctor`
//! (`src/justifyfunctor.cpp`) with the width bookkeeping of
//! `AlignMeasuresFunctor` (`src/alignfunctor.cpp`) and the
//! `minLastJustification` option (`src/options.cpp`).
//!
//! Verovio splits a system's width into a **non-justifiable** part (system
//! margins, the opening scoreDef — clefs, key/time signatures — and the
//! barlines' own widths) and a **justifiable** part (the sum of every
//! measure's left-barline → right-barline span). The ratio
//!
//! ```text
//! ratio = (systemFullWidth − nonJustifiableWidth) / justifiableWidth
//! ```
//!
//! then scales every alignment's offset from its measure's left barline,
//! so the right edge lands exactly on the full width. Two refinements of
//! the literal functor:
//!
//! * Verovio pre-scales the duration spacing by an *estimated* ratio
//!   (`CalcAlignmentXPosFunctor`) so the bounding-box minimum pass can
//!   keep ink apart, then forces the exact ratio. This port solves the
//!   exact scale directly against the ink floors (`spacing.rs`
//!   `Segment::floor`): segments that would drop below their floor stay
//!   at the floor and the others absorb the difference. When even the
//!   floors overflow the width the system keeps its ink minimum and runs
//!   past the width — Verovio would overlap ink (it only logs
//!   "Justification is highly compressed" below ratio 0.8).
//! * The last system of the score is left unjustified when it would have
//!   to stretch more than `1 / minLastJustification` (default 0.8, i.e.
//!   a ratio above 1.25: the option's doc reads "the last system is only
//!   justified if the unjustified width is greater than this percent").
//!   `JustifyXFunctor::VisitSystem` applies this regardless of the breaks
//!   mode, so an `Encoded` last system is fully justified only when its
//!   ratio is within the threshold — which it is whenever it carries the
//!   same content as its siblings and those are justified within 1.25.
//!   `min_last_justification = 0.0` disables the rule (Verovio: the check
//!   is skipped for a zero value) and justifies every system.

use super::spacing::Segment;

/// The justification scale for one system whose justifiable segments are
/// `segments`, whose non-justifiable width is `non_justifiable`, and whose
/// right edge must land on `target` (both in layout px from the same
/// origin). 1.0 means "unjustified"; the caller applies the scale through
/// [`Segment::advance`].
pub(super) fn justification_scale(segments: &[Segment], non_justifiable: f64, target: f64) -> f64 {
    let justifiable: f64 = segments.iter().map(|s| s.base).sum();
    if justifiable <= 0.0 {
        return 1.0;
    }
    // `JustifyXFunctor::VisitSystem`: m_justifiableRatio.
    let ratio = (target - non_justifiable) / justifiable;
    if ratio >= 1.0 {
        // Pure stretch: no floor can bind (base >= floor), so the literal
        // Verovio ratio is exact.
        return ratio;
    }
    // Compression: W(s) = non_justifiable + Σ max(base·s, floor) is
    // continuous and non-decreasing in s, piecewise linear with a
    // breakpoint at floor/base per segment. Walk the breakpoints from the
    // largest down, pinning segments to their floor one at a time until the
    // remaining elastic ones solve to a scale that keeps them elastic.
    let mut by_threshold: Vec<Segment> = segments.to_vec();
    by_threshold.sort_by(|a, b| {
        let ta = a.floor / a.base;
        let tb = b.floor / b.base;
        tb.partial_cmp(&ta).unwrap_or(std::cmp::Ordering::Equal)
    });
    let mut pinned_floor = 0.0;
    let mut elastic_base = justifiable;
    for segment in &by_threshold {
        if elastic_base > 0.0 {
            let scale = (target - non_justifiable - pinned_floor) / elastic_base;
            if scale * segment.base >= segment.floor {
                return scale;
            }
        }
        pinned_floor += segment.floor;
        elastic_base -= segment.base;
    }
    // Every segment sits on its ink floor: the system overflows `target`.
    0.0
}

/// Verovio's last-system rule (`JustifyXFunctor::VisitSystem`): the last
/// system of the score is not justified when its ratio exceeds
/// `1 / minLastJustification`; a zero option disables the rule.
pub(super) fn last_system_is_justified(scale: f64, min_last_justification: f64) -> bool {
    min_last_justification <= 0.0 || scale <= 1.0 / min_last_justification
}

#[cfg(test)]
mod tests {
    use super::*;

    fn seg(base: f64, floor: f64) -> Segment {
        Segment { base, floor }
    }

    #[test]
    fn stretch_uses_the_literal_ratio() {
        let segments = [seg(100.0, 20.0), seg(300.0, 30.0)];
        let scale = justification_scale(&segments, 50.0, 850.0);
        assert!((scale - 2.0).abs() < 1e-12);
        let width: f64 = 50.0 + segments.iter().map(|s| s.advance(scale)).sum::<f64>();
        assert!((width - 850.0).abs() < 1e-9);
    }

    #[test]
    fn compression_respects_floors_and_lands_on_target() {
        // Thresholds 0.5 and 0.1: at the naive ratio (0.3) the first segment
        // would drop below its floor, so it pins and the second absorbs.
        let segments = [seg(100.0, 50.0), seg(300.0, 30.0)];
        let target = 50.0 + 120.0;
        let scale = justification_scale(&segments, 50.0, target);
        assert!(scale < 0.5 && scale > 0.1, "{scale}");
        let width: f64 = 50.0 + segments.iter().map(|s| s.advance(scale)).sum::<f64>();
        assert!((width - target).abs() < 1e-9, "{width}");
        assert!((segments[0].advance(scale) - 50.0).abs() < 1e-12);
    }

    #[test]
    fn overflowing_floors_keep_the_ink_minimum() {
        let segments = [seg(100.0, 50.0), seg(300.0, 30.0)];
        let scale = justification_scale(&segments, 50.0, 100.0);
        assert_eq!(scale, 0.0);
        let width: f64 = 50.0 + segments.iter().map(|s| s.advance(scale)).sum::<f64>();
        assert!((width - 130.0).abs() < 1e-12);
    }

    #[test]
    fn last_system_rule_matches_verovio_threshold() {
        assert!(last_system_is_justified(1.25, 0.8));
        assert!(!last_system_is_justified(1.26, 0.8));
        assert!(last_system_is_justified(0.3, 0.8));
        assert!(last_system_is_justified(10.0, 0.0));
    }
}
