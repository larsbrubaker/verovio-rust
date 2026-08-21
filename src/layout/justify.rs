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
//! (`JustifyXFunctor::VisitSystem`, 108–135) then scales every alignment's
//! offset from its measure's left barline (`VisitAlignment`, 38–62:
//! `(xRel - leftBarLineX) * ratio + leftBarLineX`), so the right edge
//! lands exactly on the full width. The scaling is purely linear — under
//! compression Verovio squeezes the ink minimums of `AdjustXPos` along
//! with everything else (it only logs "Justification is highly
//! compressed" below ratio 0.8); the harness goldens of the feed layout
//! (`breaks: encoded`, `spacingLinear` 0.3 / `spacingNonLinear` 1.0,
//! ratio ≈ 0.23) show the first column of a measure at a sixth of its
//! unjustified two units, so this port scales linearly too and keeps no
//! floor. The duration spacing it scales was already pre-scaled by the
//! *estimated* ratio (`CalcAlignmentXPosFunctor`, see `spacing.rs`), so
//! the exact ratio is usually close to 1.
//!
//! The last system of the score is left unjustified when it would have to
//! stretch more than `1 / minLastJustification` (default 0.8, i.e. a ratio
//! above 1.25: the option's doc reads "the last system is only justified
//! if the unjustified width is greater than this percent").
//! `JustifyXFunctor::VisitSystem` applies this regardless of the breaks
//! mode, so an `Encoded` last system is fully justified only when its
//! ratio is within the threshold — which it is whenever it carries the
//! same content as its siblings and those are justified within 1.25.
//! `min_last_justification = 0.0` disables the rule (Verovio: the check
//! is skipped for a zero value) and justifies every system.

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
    (target - non_justifiable) / justifiable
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

    fn seg(base: f64) -> Segment {
        Segment { base }
    }

    #[test]
    fn stretch_is_the_verovio_ratio() {
        let segments = [seg(100.0), seg(300.0)];
        let scale = justification_scale(&segments, 50.0, 850.0);
        assert!((scale - 2.0).abs() < 1e-12);
        let width: f64 = 50.0 + segments.iter().map(|s| s.advance(scale)).sum::<f64>();
        assert!((width - 850.0).abs() < 1e-9);
    }

    #[test]
    fn compression_is_linear_and_lands_on_target() {
        let segments = [seg(100.0), seg(300.0)];
        let scale = justification_scale(&segments, 50.0, 250.0);
        assert!((scale - 0.5).abs() < 1e-12);
        let width: f64 = 50.0 + segments.iter().map(|s| s.advance(scale)).sum::<f64>();
        assert!((width - 250.0).abs() < 1e-9);
        // No floor: every segment shrinks by the same ratio.
        assert!((segments[0].advance(scale) - 50.0).abs() < 1e-12);
        assert!((segments[1].advance(scale) - 150.0).abs() < 1e-12);
    }

    #[test]
    fn no_justifiable_width_means_no_scaling() {
        assert_eq!(justification_scale(&[], 50.0, 250.0), 1.0);
    }

    #[test]
    fn last_system_rule_matches_verovio_threshold() {
        assert!(last_system_is_justified(1.25, 0.8));
        assert!(!last_system_is_justified(1.26, 0.8));
        assert!(last_system_is_justified(0.3, 0.8));
        assert!(last_system_is_justified(10.0, 0.0));
    }
}
