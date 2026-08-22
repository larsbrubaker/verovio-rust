//! Acceptance tests for horizontal justification (Verovio `JustifyX`,
//! `src/justifyfunctor.cpp`): systems stretch/compress to
//! `LayoutOptions::system_width`, the last system follows Verovio's
//! `minLastJustification` rule, ink never overlaps under compression, and
//! layouts without a system width are untouched.

use verovio_rust::smufl::metrics::{glyph_metrics, GlyphBox};
use verovio_rust::{smufl, Breaks, ElementKind, Layout, LayoutOptions, Toolkit};

/// Half a thin barline: the staff lines run to the barline's right edge
/// (`barLineWidth` 0.30 unit = 1.5 px at the default 10 px staff space).
const BARLINE_ADVANCE: f64 = 0.75;

/// `count` single-voice measures of four quarters, with a system break
/// encoded before every 1-based measure number in `breaks_before`.
fn quarters_xml(count: usize, breaks_before: &[usize]) -> String {
    measures_xml(
        count,
        breaks_before,
        0,
        r#"
      <note><pitch><step>C</step><octave>4</octave></pitch><duration>2</duration><type>quarter</type></note>
      <note><pitch><step>D</step><octave>4</octave></pitch><duration>2</duration><type>quarter</type></note>
      <note><pitch><step>E</step><octave>4</octave></pitch><duration>2</duration><type>quarter</type></note>
      <note><pitch><step>F</step><octave>4</octave></pitch><duration>2</duration><type>quarter</type></note>"#,
    )
}

/// Measures with a dotted quarter, an accidental eighth and a half — the
/// ink-heavy content the compression tests squeeze (G major, one sharp).
fn busy_xml(count: usize, breaks_before: &[usize]) -> String {
    measures_xml(
        count,
        breaks_before,
        1,
        r#"
      <note><pitch><step>C</step><octave>4</octave></pitch><duration>3</duration><type>quarter</type><dot/></note>
      <note><pitch><step>F</step><alter>1</alter><octave>4</octave></pitch><duration>1</duration><type>eighth</type><accidental>sharp</accidental></note>
      <note><pitch><step>E</step><octave>4</octave></pitch><duration>4</duration><type>half</type></note>"#,
    )
}

fn measures_xml(count: usize, breaks_before: &[usize], fifths: i32, notes: &str) -> String {
    let mut measures = String::new();
    for number in 1..=count {
        let print = if breaks_before.contains(&number) {
            r#"<print new-system="yes"/>"#
        } else {
            ""
        };
        let attributes = if number == 1 {
            format!(
                r#"<attributes><divisions>2</divisions><key><fifths>{fifths}</fifths></key><time><beats>4</beats><beat-type>4</beat-type></time><clef><sign>G</sign><line>2</line></clef></attributes>"#
            )
        } else {
            String::new()
        };
        measures.push_str(&format!(
            r#"<measure number="{number}">{print}{attributes}{notes}
    </measure>"#
        ));
    }
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<score-partwise version="4.0">
  <part-list><score-part id="P1"/></part-list>
  <part id="P1">{measures}</part>
</score-partwise>"#
    )
}

/// Every inked staff glyph (noteheads, dots, accidentals) in x order must
/// clear the previous one; head + dot of the same note share a column.
fn assert_no_ink_overlap(layout: &Layout) {
    let mut glyphs: Vec<(f64, f64, f64, &str)> = layout
        .elements
        .iter()
        .filter(|e| {
            matches!(
                e.kind,
                ElementKind::Notehead | ElementKind::Dot | ElementKind::Accidental
            )
        })
        .map(|e| {
            (
                e.bounds.1,
                e.bounds.0,
                e.bounds.0 + e.bounds.2,
                e.id.as_deref().unwrap_or(""),
            )
        })
        .collect();
    // Group by system row (y), then walk each row in x order.
    glyphs.sort_by(|a, b| a.partial_cmp(b).unwrap());
    let mut rows: Vec<Vec<(f64, f64, &str)>> = Vec::new();
    let mut last_y = f64::NEG_INFINITY;
    for (y, x1, x2, id) in glyphs {
        if (y - last_y).abs() > 60.0 {
            rows.push(Vec::new());
            last_y = y;
        }
        rows.last_mut().unwrap().push((x1, x2, id));
    }
    for row in &mut rows {
        row.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
        for pair in row.windows(2) {
            if pair[0].2 == pair[1].2 {
                continue;
            }
            assert!(
                pair[1].0 >= pair[0].1 - 1e-9,
                "{} (ends {}) overlaps {} (starts {})",
                pair[0].2,
                pair[0].1,
                pair[1].2,
                pair[1].0
            );
        }
    }
}

fn feed_options(system_width: f64) -> LayoutOptions {
    LayoutOptions {
        breaks: Breaks::Encoded,
        spacing_linear: 0.3,
        spacing_non_linear: 1.0,
        system_width: Some(system_width),
        ..LayoutOptions::default()
    }
}

#[test]
fn encoded_systems_justify_to_the_system_width() {
    let mut toolkit = Toolkit::new();
    toolkit
        .load_music_xml(&quarters_xml(8, &[3, 5, 7]))
        .unwrap();
    let options = feed_options(800.0);
    let layout = toolkit.layout(&options);
    let target = 800.0 - options.margin;
    assert_eq!(layout.systems.len(), 4);
    for system in &layout.systems {
        assert_eq!(system.measure_count, 2);
        assert!(
            (system.right - target).abs() < 1e-6,
            "system {} right {} vs {target}",
            system.index,
            system.right
        );
        let last_barline = *system.barline_x.last().unwrap();
        assert!(
            (last_barline - (target - BARLINE_ADVANCE)).abs() < 1e-6,
            "system {} last barline {last_barline}",
            system.index
        );
        assert_eq!(system.barline_x.len(), 3);
    }
    assert!(
        (layout.width - 800.0).abs() < 1e-6,
        "layout width {}",
        layout.width
    );

    // Systems with identical opening furniture space their measures
    // identically, so the mid-system barlines align within 1e-6. The first
    // system carries the time signature, which Verovio likewise takes out
    // of its justifiable width: its barline sits half that extra
    // non-justifiable width further right (its two measures share the
    // remaining width equally). The extra width is what the first note of
    // system 0 sits further right than the first note of system 1.
    let mid: Vec<f64> = layout.systems.iter().map(|s| s.barline_x[1]).collect();
    for &x in &mid[2..] {
        assert!((x - mid[1]).abs() < 1e-6, "mid barlines {mid:?}");
    }
    // Both systems start their first measure the same distance past their
    // first note's column once justified only up to the ratio; the
    // unjustified extra is the time signature's box plus its margins.
    let unjustified = toolkit.layout(&LayoutOptions {
        breaks: Breaks::Encoded,
        ..LayoutOptions::default()
    });
    let extra = (unjustified.bounds_by_id["note-0"].0 - unjustified.systems[0].left)
        - (unjustified.bounds_by_id["note-8"].0 - unjustified.systems[1].left);
    assert!(extra > 20.0 && extra < 30.0, "time signature share {extra}");
    assert!(
        (mid[0] - mid[1] - extra / 2.0).abs() < 1e-6,
        "mid barlines {mid:?} vs half the time-signature width {extra}"
    );

    // With a zero margin the right edge is the system width itself.
    let zero_margin = toolkit.layout(&LayoutOptions {
        margin: 0.0,
        ..feed_options(800.0)
    });
    for system in &zero_margin.systems {
        assert!((system.right - 800.0).abs() < 1e-6, "{}", system.right);
        assert!((system.barline_x.last().unwrap() - (800.0 - BARLINE_ADVANCE)).abs() < 1e-6);
    }
    assert!((zero_margin.width - 800.0).abs() < 1e-6);
    assert_no_ink_overlap(zero_margin);
}

#[test]
fn encoded_last_system_justifies_like_its_siblings_when_compressed() {
    // 0.3/1.0 spacing at the default staff space makes every measure far
    // wider than the row: every system compresses, and compression never
    // triggers Verovio's last-system exemption — so the last system lands
    // on the width too, with `min_last_justification` at its default.
    let mut toolkit = Toolkit::new();
    toolkit.load_music_xml(&quarters_xml(6, &[3, 5])).unwrap();
    let options = feed_options(600.0);
    assert_eq!(options.min_last_justification, 0.8);
    let layout = toolkit.layout(&options);
    let target = 600.0 - options.margin;
    for system in &layout.systems {
        assert!((system.right - target).abs() < 1e-6, "{}", system.right);
    }
}

/// Auto wrap: 12 four-quarter measures at the default spacing fill 800 px
/// rows with 4 measures each.
#[test]
fn auto_wrap_justifies_full_systems_and_the_last_within_threshold() {
    let mut toolkit = Toolkit::new();
    toolkit.load_music_xml(&quarters_xml(12, &[])).unwrap();
    let options = LayoutOptions {
        system_width: Some(800.0),
        ..LayoutOptions::default()
    };
    let layout = toolkit.layout(&options);
    let target = 800.0 - options.margin;
    let counts: Vec<usize> = layout.systems.iter().map(|s| s.measure_count).collect();
    assert_eq!(counts, [4, 4, 4]);
    // Every system — the full last one included (its stretch ratio is
    // below 1.25) — lands on the width.
    for system in &layout.systems {
        assert!(
            (system.right - target).abs() < 1e-6,
            "system {} right {}",
            system.index,
            system.right
        );
    }
    assert!((layout.width - 800.0).abs() < 1e-6);
    // Stretch, not compression: the measures grew against the unjustified
    // layout, and the later (furniture-identical) systems agree.
    let unjustified = toolkit.layout(&LayoutOptions::default()).systems[0]
        .barline_x
        .clone();
    let unjustified_measure = unjustified[2] - unjustified[1];
    let layout = toolkit.layout(&options);
    let justified_measure = layout.systems[1].barline_x[2] - layout.systems[1].barline_x[1];
    assert!(justified_measure > unjustified_measure);
    assert!((layout.systems[2].barline_x[2] - layout.systems[1].barline_x[2]).abs() < 1e-6);
}

#[test]
fn auto_wrap_leaves_a_short_last_system_ragged() {
    // 13 measures: 4 + 4 + 4 + 1. The lone last measure would have to
    // stretch far beyond 1.25x, so Verovio's `minLastJustification` (0.8)
    // leaves it at its natural width.
    let mut toolkit = Toolkit::new();
    toolkit.load_music_xml(&quarters_xml(13, &[])).unwrap();
    let options = LayoutOptions {
        system_width: Some(800.0),
        ..LayoutOptions::default()
    };
    let layout = toolkit.layout(&options);
    let target = 800.0 - options.margin;
    let counts: Vec<usize> = layout.systems.iter().map(|s| s.measure_count).collect();
    assert_eq!(counts, [4, 4, 4, 1]);
    for system in &layout.systems[..3] {
        assert!((system.right - target).abs() < 1e-6, "{}", system.right);
    }
    let last = layout.systems.last().unwrap();
    assert!(
        last.right < target / 2.0,
        "ragged last system: {}",
        last.right
    );
    // Its single measure is not stretched to the width, but it is not the
    // bare unjustified measure either: Verovio pre-scales every system's
    // duration spacing by the *estimated* justification ratio, and the
    // last system inherits the previous system's estimate
    // (`CalcAlignmentXPosFunctor::VisitSystem`) — so from its first note
    // to its barline the lone measure spans more than an unjustified
    // measure and less than a justified one.
    let unjustified = toolkit.layout(&LayoutOptions::default()).clone();
    let unjustified_span =
        unjustified.systems[0].barline_x[2] - unjustified.bounds_by_id["note-4"].0;
    let layout = toolkit.layout(&options);
    let last = layout.systems.last().unwrap();
    let last_span = last.barline_x[1] - layout.bounds_by_id["note-48"].0;
    let full_span = layout.systems[2].barline_x[2] - layout.bounds_by_id["note-36"].0;
    assert!(
        last_span > unjustified_span && last_span < full_span,
        "last measure span {last_span} vs unjustified {unjustified_span} and justified {full_span}"
    );
    // The layout is as wide as the justified systems.
    assert!((layout.width - 800.0).abs() < 1e-6);

    // `min_last_justification = 0` disables the rule (Verovio: a zero
    // value skips the check): the lone measure stretches to the width.
    let forced = toolkit.layout(&LayoutOptions {
        min_last_justification: 0.0,
        ..options
    });
    assert!((forced.systems.last().unwrap().right - target).abs() < 1e-6);
}

/// The exact threshold: the last system is justified iff its ratio is at
/// most `1 / min_last_justification`. Bracket the full 12-measure last
/// system's ratio (≈1.05) from both sides.
#[test]
fn last_system_threshold_is_one_over_min_last_justification() {
    let mut toolkit = Toolkit::new();
    toolkit.load_music_xml(&quarters_xml(12, &[])).unwrap();
    let base = LayoutOptions {
        system_width: Some(800.0),
        ..LayoutOptions::default()
    };
    let target = 800.0 - base.margin;
    // Ratio of the last system, measured: justified measure span over the
    // ragged one (`min_last_justification = 1.0` never stretches).
    let justified = toolkit.layout(&base).systems[2].barline_x.clone();
    let ragged = toolkit
        .layout(&LayoutOptions {
            min_last_justification: 1.0,
            ..base.clone()
        })
        .systems[2]
        .barline_x
        .clone();
    let ratio =
        (justified[2] - justified[1] - BARLINE_ADVANCE) / (ragged[2] - ragged[1] - BARLINE_ADVANCE);
    assert!(ratio > 1.0 && ratio < 1.25, "ratio {ratio}");

    // Just inside the threshold: justified.
    let inside = toolkit.layout(&LayoutOptions {
        min_last_justification: 1.0 / (ratio + 0.005),
        ..base.clone()
    });
    assert!((inside.systems[2].right - target).abs() < 1e-6);
    // Just outside: ragged.
    let outside = toolkit.layout(&LayoutOptions {
        min_last_justification: 1.0 / (ratio - 0.005),
        ..base
    });
    assert!(outside.systems[2].right < target - 1.0);
}

/// Compression is linear, like Verovio's `JustifyX` (which scales every
/// offset from the left barline by the ratio and keeps no ink floor —
/// the feed goldens show a first column squeezed to a sixth of its
/// natural two units): every system lands on the width, and the ink
/// minimums of the unjustified layout shrink with everything else. The
/// unjustified layout itself keeps the ink apart (`AdjustXPos`).
#[test]
fn compression_scales_linearly_like_verovio() {
    let mut toolkit = Toolkit::new();
    toolkit.load_music_xml(&busy_xml(6, &[4])).unwrap();
    let unjustified = toolkit
        .layout(&LayoutOptions {
            breaks: Breaks::Encoded,
            ..LayoutOptions::default()
        })
        .clone();
    assert!(unjustified.width > 500.0);
    assert_no_ink_overlap(&unjustified);
    // The dotted quarter → sharp eighth advance is on its ink minimum in
    // the unjustified layout (`AdjustXPosFunctor`): the dot (centred one
    // unit past the notehead, `dot_radius` wide) overlaps the sharp
    // vertically, so the sharp's box clears it by `leftMarginAccid`, and
    // the notehead follows the sharp by `rightMarginAccid` — except that
    // the duration law for a dotted quarter is wider still at the default
    // spacing, so the advance is the duration law here; the ink minimum
    // shows through the columns' widths under compression below.
    let sp = LayoutOptions::default().staff_space;
    let unit = sp / 2.0;
    let d = verovio_rust::ENGRAVING_DEFAULTS;
    let glyph = |ch| GlyphBox::at(glyph_metrics(ch).unwrap(), sp);
    let head_w = glyph(smufl::NOTEHEAD_BLACK).width();
    let ink_minimum = head_w
        + unit
        + d.dot_radius * unit
        + d.left_margin_accid * unit
        + glyph(smufl::ACCIDENTAL_SHARP).width()
        + d.right_margin_accid * unit;
    let natural = unjustified.bounds_by_id["note-1"].0 - unjustified.bounds_by_id["note-0"].0;
    assert!(natural > ink_minimum, "{natural} vs ink {ink_minimum}");

    // Compressed to 400 px: the row lands exactly on the width and the
    // advance is the natural one times the system's ratio.
    let feasible = LayoutOptions {
        breaks: Breaks::Encoded,
        system_width: Some(400.0),
        ..LayoutOptions::default()
    };
    let layout = toolkit.layout(&feasible).clone();
    for system in &layout.systems {
        assert!(
            (system.right - (400.0 - feasible.margin)).abs() < 1e-6,
            "{}",
            system.right
        );
    }
    let compressed = layout.bounds_by_id["note-1"].0 - layout.bounds_by_id["note-0"].0;
    assert!(compressed < natural, "compressed advance {compressed} vs natural {natural}");
    // The first column (two units past the measure start in the
    // unjustified layout, not pre-scaled by the estimated ratio) shrinks
    // by the exact ratio too.
    let opening = unjustified.bounds_by_id["note-0"].0 - unjustified.systems[0].left - 2.0 * unit;
    let first_offset = layout.bounds_by_id["note-0"].0 - layout.systems[0].left - opening;
    assert!(first_offset < 2.0 * unit && first_offset > unit, "first column {first_offset}");

    // Tighter than the ink: Verovio still lands on the width (and lets
    // the ink overlap) — so does this port, and the first column goes
    // below the one-unit base it had before `AdjustXPos`, which no ink
    // floor stops.
    let overflow = LayoutOptions {
        system_width: Some(200.0),
        ..feasible
    };
    let layout = toolkit.layout(&overflow);
    for system in &layout.systems {
        assert!((system.right - (200.0 - overflow.margin)).abs() < 1e-6, "{}", system.right);
    }
    assert!((layout.width - 200.0).abs() < 1e-6);
    let first_offset = layout.bounds_by_id["note-0"].0 - layout.systems[0].left - opening;
    assert!(first_offset < unit, "no ink floor under compression: {first_offset}");
}

/// Without a system width nothing is justified: positions pinned from
/// the engraver with Verovio's glyph metrics and engraving defaults
/// (steps 5–6 of the parity plan; the earlier pins from commit 9ad565e
/// came from the hand-tuned glyph table and scoreDef advances and were
/// not Verovio-faithful). Derivation at the default 10 px staff space
/// (unit = 5 px, em = 40 px, Leipzig boxes from `data/Leipzig.xml`):
///
/// * clef origin = margin 24 + `leftMarginClef` 5 − G-clef box left
///   (−0.04) = 29.04; clef right = 29.04 + 25.84 = 54.88; key signature
///   (one sharp) at 54.88 + 5 + 5 = 64.88, right 64.88 + 7.88 = 72.76;
///   time signature box left 72.76 + 10 = 82.76, "4" centred so its box
///   (left 0.8 at advance 17.08) starts there: right 82.76 + 15.48 =
///   98.24; measure start 98.24 + `rightMarginMeterSig` 5 = 103.24;
/// * first column `rightMarginLeftBarLine` + `leftMarginNote` = 10 past
///   it → note-0 at 113.24;
/// * dotted quarter → eighth: the duration law gives floor(pow(3/8·1024,
///   0.6)·2.5) = 88 px at unit 9 → 48.89 px at unit 5; the ink needs
///   dot right (12.56 + 5 + 2) + `leftMarginAccid` 5 + sharp 7.88 +
///   `rightMarginAccid` 2.5 = 34.94 → 48.89 wins: note-1's notehead at
///   113.24 + 48.89 = 162.12 (its sharp hangs left of that) etc.
///
/// The remaining numbers follow the same rules (`spacing.rs`,
/// `scoredef.rs`); they are pinned so any drift in the engraving
/// constants or the spacing law shows up here.
#[test]
fn no_system_width_keeps_the_unjustified_positions() {
    let mut toolkit = Toolkit::new();
    toolkit.load_music_xml(&busy_xml(6, &[4])).unwrap();

    let close = |a: f64, b: f64| (a - b).abs() < 1e-6;

    let layout = toolkit.layout(&LayoutOptions::default());
    assert!(close(layout.width, 985.0733333333335), "{}", layout.width);
    assert_eq!(layout.systems.len(), 1);
    let expected = [
        24.0,
        245.4622222222222,
        388.4344444444444,
        531.4066666666666,
        674.3788888888889,
        817.3511111111112,
        960.3233333333335,
    ];
    for (x, e) in layout.systems[0].barline_x.iter().zip(expected) {
        assert!(close(*x, e), "{x} vs {e}");
    }
    for (id, x) in [
        ("note-0", 113.24),
        ("note-1", 162.12888888888887),
        ("note-2", 187.12888888888887),
        ("note-5", 330.1011111111111),
        ("note-9", 542.1566666666666),
        ("note-17", 901.9900000000001),
    ] {
        assert!(
            close(layout.bounds_by_id[id].0, x),
            "{id}: {}",
            layout.bounds_by_id[id].0
        );
    }

    let layout = toolkit.layout(&LayoutOptions {
        breaks: Breaks::Encoded,
        ..LayoutOptions::default()
    });
    assert!(close(layout.width, 556.1566666666666), "{}", layout.width);
    let second = &layout.systems[1];
    for (x, e) in second.barline_x.iter().zip([
        24.0,
        219.98222222222222,
        362.95444444444445,
        505.9266666666667,
    ]) {
        assert!(close(*x, e), "{x} vs {e}");
    }
    // Second system: clef + key signature + `rightMarginKeySig` (72.76 +
    // 5 = 77.76), then the two-unit first column → 87.76; the notehead's
    // box top is its y (middle C, 5 spaces below the system's staff top)
    // minus the black notehead's 0.133 em rise.
    assert!(close(layout.bounds_by_id["note-9"].0, 87.76));
    assert!(close(layout.bounds_by_id["note-9"].1, 218.68));
    assert!(close(layout.bounds_by_id["note-17"].0, 447.59333333333336));

    let layout = toolkit.layout(&LayoutOptions {
        spacing_linear: 0.3,
        spacing_non_linear: 1.0,
        ..LayoutOptions::default()
    });
    assert!(close(layout.width, 10431.74), "{}", layout.width);
    for (x, e) in layout.systems[0].barline_x.iter().zip([
        24.0,
        1819.9066666666668,
        3537.3233333333337,
        5254.74,
        6972.156666666666,
        8689.573333333332,
        10406.99,
    ]) {
        assert!(close(*x, e), "{x} vs {e}");
    }
    assert!(close(layout.bounds_by_id["note-1"].0, 753.24));
    assert!(close(layout.bounds_by_id["note-5"].0, 2683.9900000000002));
    assert!(close(layout.bounds_by_id["note-17"].0, 9553.656666666666));
}
