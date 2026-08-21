//! Acceptance tests for horizontal justification (Verovio `JustifyX`,
//! `src/justifyfunctor.cpp`): systems stretch/compress to
//! `LayoutOptions::system_width`, the last system follows Verovio's
//! `minLastJustification` rule, ink never overlaps under compression, and
//! layouts without a system width are untouched.

use verovio_rust::{Breaks, ElementKind, Layout, LayoutOptions, Toolkit};

const BARLINE_ADVANCE: f64 = 4.0; // 0.4 staff spaces at the default 10 px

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
    // system carries the time signature (2.4 staff spaces), which Verovio
    // likewise takes out of its justifiable width: its barline sits that
    // half-share further right.
    let mid: Vec<f64> = layout.systems.iter().map(|s| s.barline_x[1]).collect();
    for &x in &mid[2..] {
        assert!((x - mid[1]).abs() < 1e-6, "mid barlines {mid:?}");
    }
    assert!(
        (mid[0] - mid[1] - 24.0 / 2.0).abs() < 1e-6,
        "mid barlines {mid:?}"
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
    // Its single measure keeps the unjustified measure width.
    let unjustified = toolkit.layout(&LayoutOptions::default()).systems[0]
        .barline_x
        .clone();
    let unjustified_measure = unjustified[2] - unjustified[1];
    let layout = toolkit.layout(&options);
    let last = layout.systems.last().unwrap();
    // A later system's first measure starts at margin + clef + gap = 68 px.
    let last_measure = last.right - BARLINE_ADVANCE - 68.0;
    assert!(
        (last_measure - (unjustified_measure - BARLINE_ADVANCE)).abs() < 1e-6,
        "last measure width {last_measure} vs unjustified {unjustified_measure}"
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

#[test]
fn compression_never_overlaps_ink() {
    let mut toolkit = Toolkit::new();
    toolkit.load_music_xml(&busy_xml(6, &[4])).unwrap();
    let unjustified_width = toolkit
        .layout(&LayoutOptions {
            breaks: Breaks::Encoded,
            ..LayoutOptions::default()
        })
        .width;
    assert!(unjustified_width > 500.0);

    // Tight but feasible: the ink floors bind on some segments, the rest
    // absorb, and the row still lands exactly on the width.
    let feasible = LayoutOptions {
        breaks: Breaks::Encoded,
        system_width: Some(400.0),
        ..LayoutOptions::default()
    };
    let layout = toolkit.layout(&feasible);
    for system in &layout.systems {
        assert!(
            (system.right - (400.0 - feasible.margin)).abs() < 1e-6,
            "{}",
            system.right
        );
    }
    assert_no_ink_overlap(layout);
    // The dotted quarter → sharp eighth advance sits on its ink floor:
    // notehead + dot, the one-unit margin, then the sharp and its gap.
    let dotted = layout.bounds_by_id["note-0"];
    let sharp_note = layout.bounds_by_id["note-1"];
    let floor = (11.8 + 3.5 + 4.0) + 5.0 + (10.0 + 2.5);
    assert!(
        (sharp_note.0 - dotted.0 - floor).abs() < 1e-6,
        "advance {} vs ink floor {floor}",
        sharp_note.0 - dotted.0
    );

    // Tighter than the ink allows: the row keeps its ink minimum and
    // overflows the width rather than overlapping.
    let overflow = LayoutOptions {
        system_width: Some(200.0),
        ..feasible
    };
    let layout = toolkit.layout(&overflow);
    for system in &layout.systems {
        assert!(system.right > 200.0 - overflow.margin, "{}", system.right);
    }
    assert!(layout.width > 200.0);
    assert_no_ink_overlap(layout);
}

/// Without a system width nothing is justified: positions pinned from
/// the pre-justification engraver (commit 9ad565e).
#[test]
fn no_system_width_keeps_the_unjustified_positions() {
    let mut toolkit = Toolkit::new();
    toolkit.load_music_xml(&busy_xml(6, &[4])).unwrap();

    let close = |a: f64, b: f64| (a - b).abs() < 1e-9;

    let layout = toolkit.layout(&LayoutOptions::default());
    assert!(close(layout.width, 1018.1142948620987));
    assert_eq!(layout.systems.len(), 1);
    let expected = [
        24.0,
        252.51904914368316,
        400.0380982873663,
        547.5571474310494,
        695.0761965747325,
        842.5952457184156,
        990.1142948620987,
    ];
    for (x, e) in layout.systems[0].barline_x.iter().zip(expected) {
        assert!(close(*x, e), "{x} vs {e}");
    }
    for (id, x) in [
        ("note-0", 119.0),
        ("note-1", 168.3476229982871),
        ("note-2", 193.87425310933233),
        ("note-5", 341.39330225301546),
        ("note-9", 561.5571474310494),
        ("note-17", 931.4694988277479),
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
    assert!(close(layout.width, 575.5571474310494));
    let second = &layout.systems[1];
    for (x, e) in second.barline_x.iter().zip([
        24.0,
        228.51904914368316,
        376.0380982873663,
        523.5571474310494,
    ]) {
        assert!(close(*x, e), "{x} vs {e}");
    }
    assert!(close(layout.bounds_by_id["note-9"].0, 95.0));
    assert!(close(layout.bounds_by_id["note-9"].1, 204.0));
    assert!(close(layout.bounds_by_id["note-17"].0, 464.9123513966986));

    let layout = toolkit.layout(&LayoutOptions {
        spacing_linear: 0.3,
        spacing_non_linear: 1.0,
        ..LayoutOptions::default()
    });
    assert!(close(layout.width, 10457.0));
    for (x, e) in layout.systems[0].barline_x.iter().zip([
        24.0,
        1825.6666666666667,
        3546.333333333334,
        5267.0,
        6987.666666666666,
        8708.333333333332,
        10429.0,
    ]) {
        assert!(close(*x, e), "{x} vs {e}");
    }
    assert!(close(layout.bounds_by_id["note-1"].0, 759.0));
    assert!(close(layout.bounds_by_id["note-5"].0, 2693.0000000000005));
    assert!(close(layout.bounds_by_id["note-17"].0, 9575.666666666666));
}
