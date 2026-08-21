//! The Leipzig glyph metrics table (`smufl::metrics`, transcribed from
//! Verovio's `data/Leipzig.xml`) against the bundled TrueType font, read
//! through agg-gui's parser — the same font the rasterizer draws with. The
//! two must agree on every glyph's vertical extents and advance, or the
//! engraving would space by one shape and paint another.

use verovio_rust::smufl::metrics::{glyph_metrics, GlyphBox, ScaledMetrics, TABLE, UNITS_PER_EM};
use verovio_rust::{leipzig_font, smufl};

/// Tolerance in 1/1000 em: the XML carries the outline boxes rounded to
/// the font's design grid, the TTF reports integer font units.
const TOLERANCE: f64 = 2.0;

#[test]
fn every_table_glyph_matches_the_font_outline() {
    let font = leipzig_font();
    // One em in px; agg-gui reports px at this size.
    let size = UNITS_PER_EM;
    for (ch, metrics) in TABLE {
        let (y_min, y_max) = font
            .glyph_visual_bounds(*ch, size)
            .unwrap_or_else(|| panic!("U+{:04X} has no outline in Leipzig.ttf", *ch as u32));
        let bottom = metrics.y;
        let top = metrics.y + metrics.h;
        assert!(
            (y_min - bottom).abs() <= TOLERANCE,
            "U+{:04X}: bottom {bottom} (table) vs {y_min} (font)",
            *ch as u32
        );
        assert!(
            (y_max - top).abs() <= TOLERANCE,
            "U+{:04X}: top {top} (table) vs {y_max} (font)",
            *ch as u32
        );
        let mut buf = [0u8; 4];
        let advance = agg_gui::text::measure_advance(&font, ch.encode_utf8(&mut buf), size);
        assert!(
            (advance - metrics.advance).abs() <= TOLERANCE,
            "U+{:04X}: advance {} (table) vs {advance} (font)",
            *ch as u32,
            metrics.advance
        );
    }
}

#[test]
fn table_covers_the_engraving_subset() {
    for ch in [
        smufl::BRACE,
        smufl::G_CLEF,
        smufl::F_CLEF,
        smufl::NOTEHEAD_WHOLE,
        smufl::NOTEHEAD_HALF,
        smufl::NOTEHEAD_BLACK,
        smufl::ACCIDENTAL_FLAT,
        smufl::ACCIDENTAL_NATURAL,
        smufl::ACCIDENTAL_SHARP,
        smufl::FLAG_8TH_UP,
        smufl::FLAG_8TH_DOWN,
        smufl::REST_WHOLE,
        smufl::REST_HALF,
        smufl::REST_QUARTER,
        smufl::REST_8TH,
        smufl::AUGMENTATION_DOT,
    ] {
        assert!(glyph_metrics(ch).is_some(), "U+{:04X} missing", ch as u32);
    }
    for digit in 0..=9 {
        assert!(glyph_metrics(smufl::time_sig_digit(digit)).is_some(), "timeSig{digit}");
    }
    assert!(glyph_metrics('A').is_none());
}

/// The scaling contract: an em is four staff spaces (Verovio's music font
/// size of 8 units), so the black notehead is 0.314 em = 1.256 staff
/// spaces wide and 0.266 em = 1.064 spaces tall — a notehead, not an em.
#[test]
fn boxes_scale_by_four_staff_spaces_per_em() {
    let metrics = ScaledMetrics::new(10.0);
    assert_eq!(metrics.em(), 40.0);
    let head = metrics.get(smufl::NOTEHEAD_BLACK);
    assert!((head.width() - 12.56).abs() < 1e-9, "{}", head.width());
    assert!((head.height() - 10.64).abs() < 1e-9, "{}", head.height());
    assert!((head.above - 5.32).abs() < 1e-9);
    assert!((head.below - 5.32).abs() < 1e-9);
    // Bounds at an origin: y-down, the box straddles the baseline.
    assert_eq!(head.bounds_at(100.0, 50.0), (100.0, 50.0 - 5.32, 12.56, 10.64));
    // The G clef hangs well below its origin line and rises above the staff.
    let clef = metrics.get(smufl::G_CLEF);
    assert!((clef.below - 26.2).abs() < 1e-9);
    assert!((clef.above - 43.32).abs() < 1e-9);
    assert!((clef.left - -0.04).abs() < 1e-9);
    // The same box through `GlyphBox::at`.
    assert_eq!(GlyphBox::at(glyph_metrics(smufl::G_CLEF).unwrap(), 10.0), clef);
}
