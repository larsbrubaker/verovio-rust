//! Acceptance tests for the "feed" layout capabilities: encoded system
//! breaks (`Breaks::Encoded`), Verovio's spacing options
//! (`spacing_linear` / `spacing_non_linear`), and per-system layout info
//! (`Layout::systems`).

use verovio_rust::{Breaks, ElementKind, LayoutOptions, Toolkit};

const HEADER: &str = r#"<attributes>
        <divisions>2</divisions>
        <key><fifths>0</fifths></key>
        <time><beats>4</beats><beat-type>4</beat-type></time>
        <clef><sign>G</sign><line>2</line></clef>
      </attributes>"#;

const FOUR_QUARTERS: &str = r#"
      <note><pitch><step>C</step><octave>4</octave></pitch><duration>2</duration><type>quarter</type></note>
      <note><pitch><step>D</step><octave>4</octave></pitch><duration>2</duration><type>quarter</type></note>
      <note><pitch><step>E</step><octave>4</octave></pitch><duration>2</duration><type>quarter</type></note>
      <note><pitch><step>F</step><octave>4</octave></pitch><duration>2</duration><type>quarter</type></note>"#;

/// A single-voice score of `count` measures (four quarters each) with a
/// `<print new-system="yes"/>` before every measure whose 1-based number
/// is in `breaks_before`. `print_children` puts layout children inside the
/// `<print>` element (it must not be required to be empty).
fn score_with_breaks(count: usize, breaks_before: &[usize], print_children: bool) -> String {
    let mut measures = String::new();
    for number in 1..=count {
        let print = if breaks_before.contains(&number) {
            if print_children {
                r#"<print new-system="yes"><system-layout><system-distance>100</system-distance></system-layout></print>"#
            } else {
                r#"<print new-system="yes"/>"#
            }
        } else {
            ""
        };
        let attributes = if number == 1 { HEADER } else { "" };
        measures.push_str(&format!(
            r#"<measure number="{number}">{print}{attributes}{FOUR_QUARTERS}
    </measure>"#
        ));
    }
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<score-partwise version="4.0">
  <part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list>
  <part id="P1">{measures}</part>
</score-partwise>"#
    )
}

fn single_measure(notes: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<score-partwise version="4.0">
  <part-list><score-part id="P1"/></part-list>
  <part id="P1">
    <measure number="1">{HEADER}{notes}
    </measure>
  </part>
</score-partwise>"#
    )
}

fn clef_count(layout: &verovio_rust::Layout) -> usize {
    layout
        .elements
        .iter()
        .filter(|e| e.kind == ElementKind::Clef)
        .count()
}

#[test]
fn importer_reads_print_new_system() {
    let mut toolkit = Toolkit::new();
    toolkit
        .load_music_xml(&score_with_breaks(4, &[3], false))
        .unwrap();
    let flags: Vec<bool> = toolkit
        .score()
        .unwrap()
        .measures
        .iter()
        .map(|m| m.system_break_before)
        .collect();
    assert_eq!(flags, [false, false, true, false]);

    // `<print>` with layout children still counts.
    toolkit
        .load_music_xml(&score_with_breaks(4, &[3], true))
        .unwrap();
    assert!(toolkit.score().unwrap().measures[2].system_break_before);
}

#[test]
fn importer_reads_print_new_page_as_system_break() {
    // Verovio emits `<pb/>` for `new-page="yes"` and cast-off starts a new
    // system on it just like `<sb/>`.
    let source = score_with_breaks(4, &[3], false).replace("new-system", "new-page");
    let mut toolkit = Toolkit::new();
    toolkit.load_music_xml(&source).unwrap();
    let flags: Vec<bool> = toolkit
        .score()
        .unwrap()
        .measures
        .iter()
        .map(|m| m.system_break_before)
        .collect();
    assert_eq!(flags, [false, false, true, false]);

    let layout = toolkit.layout(&LayoutOptions {
        system_width: Some(10_000.0),
        breaks: Breaks::Encoded,
        ..LayoutOptions::default()
    });
    assert_eq!(layout.systems.len(), 2, "page break before measure 3");
    assert_eq!(layout.systems[1].measures, 2..4);
}

#[test]
fn encoded_breaks_are_honored_and_auto_ignores_them() {
    let mut toolkit = Toolkit::new();
    toolkit
        .load_music_xml(&score_with_breaks(4, &[3], false))
        .unwrap();

    // Auto with a wide system width: everything fits one system.
    let auto = toolkit.layout(&LayoutOptions {
        system_width: Some(10_000.0),
        breaks: Breaks::Auto,
        ..LayoutOptions::default()
    });
    assert_eq!(auto.systems.len(), 1, "auto + wide width = one system");
    assert_eq!(clef_count(auto), 1);
    assert_eq!(auto.systems[0].measures, 0..4);

    // Encoded: the break before measure 3 splits into two systems,
    // regardless of the (wide) system width.
    let encoded = toolkit.layout(&LayoutOptions {
        system_width: Some(10_000.0),
        breaks: Breaks::Encoded,
        ..LayoutOptions::default()
    });
    assert_eq!(encoded.systems.len(), 2, "encoded break before measure 3");
    assert_eq!(clef_count(encoded), 2, "clef repeats on the second system");
    assert_eq!(encoded.systems[0].measures, 0..2);
    assert_eq!(encoded.systems[1].measures, 2..4);
    assert_eq!(encoded.systems[0].index, 0);
    assert_eq!(encoded.systems[1].index, 1);
    assert!(
        encoded.systems[1].staff_top > encoded.systems[0].staff_top,
        "second system sits lower"
    );

    // Every note stays addressable; measure 3's first note sits on the
    // lower system.
    let first = encoded.bounds_by_id["note-0"];
    let measure_three = encoded.bounds_by_id["note-8"];
    assert!(measure_three.1 > first.1 + 50.0);
    assert_eq!(encoded.bounds_by_id.len(), 16);
}

#[test]
fn encoded_breaks_every_two_measures_give_four_systems() {
    let mut toolkit = Toolkit::new();
    toolkit
        .load_music_xml(&score_with_breaks(8, &[3, 5, 7], false))
        .unwrap();
    let layout = toolkit.layout(&LayoutOptions {
        breaks: Breaks::Encoded,
        ..LayoutOptions::default()
    });
    let counts: Vec<usize> = layout.systems.iter().map(|s| s.measure_count).collect();
    assert_eq!(counts, [2, 2, 2, 2]);
    let ranges: Vec<_> = layout.systems.iter().map(|s| s.measures.clone()).collect();
    assert_eq!(ranges, [0..2, 2..4, 4..6, 6..8]);
    // Systems are listed top to bottom.
    for pair in layout.systems.windows(2) {
        assert!(pair[1].staff_top > pair[0].staff_top);
    }
}

#[test]
fn first_measure_break_never_opens_an_empty_system() {
    let mut toolkit = Toolkit::new();
    toolkit
        .load_music_xml(&score_with_breaks(3, &[1, 3], false))
        .unwrap();
    let layout = toolkit.layout(&LayoutOptions {
        breaks: Breaks::Encoded,
        ..LayoutOptions::default()
    });
    let counts: Vec<usize> = layout.systems.iter().map(|s| s.measure_count).collect();
    assert_eq!(counts, [2, 1], "the leading break is absorbed");
    assert!(layout.systems.iter().all(|s| s.measure_count > 0));
}

#[test]
fn encoded_breaks_without_flags_keep_one_system() {
    let mut toolkit = Toolkit::new();
    toolkit.load_music_xml(&score_with_breaks(6, &[], false)).unwrap();
    let layout = toolkit.layout(&LayoutOptions {
        // A narrow width that Auto would wrap at — Encoded must ignore it.
        system_width: Some(300.0),
        breaks: Breaks::Encoded,
        ..LayoutOptions::default()
    });
    assert_eq!(layout.systems.len(), 1);
    assert_eq!(layout.systems[0].measure_count, 6);
    // Encoded mode does not wrap to the width — but the one system is
    // still justified to it (compressed, as Verovio's `JustifyX` does
    // whenever a page width is set).
    assert!((layout.width - 300.0).abs() < 1e-6, "justified to the width: {}", layout.width);
}

/// Column advance from one onset to the next, read off the notehead bounds.
fn advances(toolkit: &Toolkit, ids: &[&str]) -> Vec<f64> {
    ids.windows(2)
        .map(|pair| {
            toolkit.element_bounds(pair[1]).unwrap().0 - toolkit.element_bounds(pair[0]).unwrap().0
        })
        .collect()
}

#[test]
fn linear_spacing_makes_a_half_note_advance_twice_a_quarter() {
    // quarter, half, quarter: the advance out of the half is 2x the
    // advance out of the quarter when the exponent is 1.0.
    let xml = single_measure(
        r#"
      <note><pitch><step>C</step><octave>4</octave></pitch><duration>2</duration><type>quarter</type></note>
      <note><pitch><step>D</step><octave>4</octave></pitch><duration>4</duration><type>half</type></note>
      <note><pitch><step>E</step><octave>4</octave></pitch><duration>2</duration><type>quarter</type></note>"#,
    );
    let mut toolkit = Toolkit::new();
    toolkit.load_music_xml(&xml).unwrap();
    toolkit.layout(&LayoutOptions {
        spacing_non_linear: 1.0,
        ..LayoutOptions::default()
    });
    let [quarter, half] = advances(&toolkit, &["note-0", "note-1", "note-2"])[..] else {
        panic!("two advances");
    };
    assert!(quarter > 0.0);
    assert!(
        (half - 2.0 * quarter).abs() < 1e-9,
        "half advance {half} should be exactly twice the quarter advance {quarter}"
    );

    // With Verovio's default exponent (0.6) the half advances more than a
    // quarter but less than twice as much — the power law compresses.
    toolkit.layout(&LayoutOptions::default());
    let [quarter, half] = advances(&toolkit, &["note-0", "note-1", "note-2"])[..] else {
        panic!("two advances");
    };
    assert!(half > quarter && half < 2.0 * quarter, "{half} vs {quarter}");
}

#[test]
fn spacing_follows_verovio_power_law_at_default_unit() {
    // At Verovio's default unit (9 px = half a staff space, so staff_space
    // 18) a quarter note advances pow(256, 0.6) * 0.25 * 10 px — returned
    // as an `int` by `Alignment::HorizontalSpaceForDuration`
    // (`src/horizontalaligner.cpp` 767), so the fraction is dropped.
    let xml = single_measure(FOUR_QUARTERS);
    let mut toolkit = Toolkit::new();
    toolkit.load_music_xml(&xml).unwrap();
    toolkit.layout(&LayoutOptions {
        staff_space: 18.0,
        ..LayoutOptions::default()
    });
    let expected = (256f64.powf(0.6) * 0.25 * 10.0).floor();
    for advance in advances(&toolkit, &["note-0", "note-1", "note-2", "note-3"]) {
        assert!(
            (advance - expected).abs() < 1e-9,
            "quarter advance {advance} vs Verovio {expected}"
        );
    }
    // spacing_linear scales the advance proportionally (before the
    // truncation).
    toolkit.layout(&LayoutOptions {
        staff_space: 18.0,
        spacing_linear: 0.5,
        ..LayoutOptions::default()
    });
    let expected = (256f64.powf(0.6) * 0.5 * 10.0).floor();
    for advance in advances(&toolkit, &["note-0", "note-1", "note-2", "note-3"]) {
        assert!((advance - expected).abs() < 1e-9, "{advance}");
    }
}

#[test]
fn tight_spacing_never_overlaps_ink() {
    // Eighth notes with a dotted note and an accidental under a very small
    // linear factor: the minimum-width rule keeps columns apart.
    let xml = single_measure(
        r#"
      <note><pitch><step>C</step><octave>4</octave></pitch><duration>3</duration><type>quarter</type><dot/></note>
      <note><pitch><step>F</step><alter>1</alter><octave>4</octave></pitch><duration>1</duration><type>eighth</type><accidental>sharp</accidental></note>
      <note><pitch><step>E</step><octave>4</octave></pitch><duration>1</duration><type>eighth</type></note>
      <note><pitch><step>D</step><octave>4</octave></pitch><duration>1</duration><type>eighth</type></note>
      <note><pitch><step>C</step><octave>4</octave></pitch><duration>2</duration><type>quarter</type></note>"#,
    );
    let mut toolkit = Toolkit::new();
    toolkit.load_music_xml(&xml).unwrap();
    let layout = toolkit.layout(&LayoutOptions {
        spacing_linear: 0.01,
        ..LayoutOptions::default()
    });
    // Walk every inked glyph of the staff (noteheads, dots, accidentals) in
    // x order and check that consecutive columns don't overlap.
    let mut glyphs: Vec<(f64, f64, &str)> = layout
        .elements
        .iter()
        .filter(|e| {
            matches!(
                e.kind,
                ElementKind::Notehead | ElementKind::Dot | ElementKind::Accidental
            )
        })
        .map(|e| (e.bounds.0, e.bounds.0 + e.bounds.2, e.id.as_deref().unwrap_or("")))
        .collect();
    glyphs.sort_by(|a, b| a.0.partial_cmp(&b.0).unwrap());
    for pair in glyphs.windows(2) {
        if pair[0].2 == pair[1].2 {
            continue; // same note: head + dot share a column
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

#[test]
fn system_info_barlines_are_strictly_increasing() {
    let mut toolkit = Toolkit::new();
    toolkit
        .load_music_xml(&score_with_breaks(8, &[4, 7], false))
        .unwrap();
    let layout = toolkit.layout(&LayoutOptions {
        breaks: Breaks::Encoded,
        ..LayoutOptions::default()
    });
    assert_eq!(layout.systems.len(), 3);
    for system in &layout.systems {
        // Opening barline + one per measure.
        assert_eq!(system.barline_x.len(), system.measure_count + 1);
        assert_eq!(system.barline_x[0], system.left);
        for pair in system.barline_x.windows(2) {
            assert!(pair[1] > pair[0], "barlines advance: {:?}", system.barline_x);
        }
        assert!(system.right >= *system.barline_x.last().unwrap());
        assert!(system.right <= layout.width);
        // Every barline the system reports is an engraved Barline element.
        for &x in &system.barline_x {
            assert!(
                layout.elements.iter().any(|e| {
                    e.kind == ElementKind::Barline
                        && matches!(e.primitive, verovio_rust::Primitive::Line { x1, .. } if (x1 - x).abs() < 1e-9)
                        && e.bounds.1 == system.staff_top
                }),
                "barline at {x} on system {}",
                system.index
            );
        }
    }
}

#[test]
fn auto_wrapping_also_reports_systems() {
    let mut toolkit = Toolkit::new();
    toolkit.load_music_xml(&score_with_breaks(12, &[], false)).unwrap();
    let layout = toolkit.layout(&LayoutOptions {
        system_width: Some(800.0),
        ..LayoutOptions::default()
    });
    assert!(layout.systems.len() > 1);
    let total: usize = layout.systems.iter().map(|s| s.measure_count).sum();
    assert_eq!(total, 12);
    let mut expected_start = 0;
    for (i, system) in layout.systems.iter().enumerate() {
        assert_eq!(system.index, i);
        assert_eq!(system.measures.start, expected_start);
        assert_eq!(system.measures.len(), system.measure_count);
        expected_start = system.measures.end;
    }
    assert_eq!(expected_start, 12);
}
