//! Ties as system-level control elements: resolved across measures
//! (Verovio `MatchTies`), split into two half-ties at a system break
//! (`DrawTimeSpanningElement` SPANNING_START / SPANNING_END), and counted
//! against KeyInSight's pieces.

use std::path::PathBuf;

use verovio_rust::{Breaks, ElementKind, LaidOutElement, LayoutOptions, Primitive, Toolkit};

/// KeyInSight's bundled pieces live in the sibling checkout
/// (`../KeyInSight/keyinsight-core/assets/pieces`). The piece-based tests
/// skip with a message when that checkout is absent (CI clones only
/// agg-gui); the synthetic tests below always run.
fn piece_path(name: &str) -> Option<PathBuf> {
    let path = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("KeyInSight")
        .join("keyinsight-core")
        .join("assets")
        .join("pieces")
        .join(format!("{name}.musicxml"));
    if path.is_file() {
        Some(path)
    } else {
        eprintln!("skipping: {} not found", path.display());
        None
    }
}

fn ties(elements: &[LaidOutElement]) -> Vec<&LaidOutElement> {
    elements
        .iter()
        .filter(|e| e.kind == ElementKind::Tie)
        .collect()
}

fn tie_span(element: &LaidOutElement) -> (f64, f64) {
    match element.primitive {
        Primitive::Tie { x1, x2, .. } => (x1, x2),
        _ => panic!("tie elements carry the Tie primitive"),
    }
}

fn load_piece(name: &str) -> Option<Toolkit> {
    let path = piece_path(name)?;
    let xml = std::fs::read_to_string(&path).expect("piece reads");
    let mut toolkit = Toolkit::new();
    toolkit
        .load_music_xml(&xml)
        .unwrap_or_else(|e| panic!("{name} loads: {e}"));
    Some(toolkit)
}

/// Every `tie@type="start"` of the pieces finds its stop, including the
/// ties that cross a barline (most of them).
#[test]
fn pieces_engrave_every_tie() {
    for (name, expected) in [("fur-elise", 2), ("gymnopedie-1", 7), ("silent-night", 2)] {
        let Some(mut toolkit) = load_piece(name) else {
            return;
        };
        let layout = toolkit.layout(&LayoutOptions::default());
        assert_eq!(ties(&layout.elements).len(), expected, "{name} tie count");
    }
}

/// A tie whose start is the last event of a measure reaches across the
/// barline to the next measure's first event.
#[test]
fn a_tie_spans_the_barline_between_measures() {
    let Some(mut toolkit) = load_piece("fur-elise") else {
        return;
    };
    let layout = toolkit.layout(&LayoutOptions::default());
    let barlines = &layout.systems[0].barline_x;
    let crossing = ties(&layout.elements).into_iter().filter(|tie| {
        let (x1, x2) = tie_span(tie);
        barlines.iter().any(|&b| x1 < b && b < x2)
    });
    assert!(
        crossing.count() >= 1,
        "fur-elise has a tie across a barline"
    );
}

fn tie_across_measures(break_before_second: bool) -> String {
    let print = if break_before_second {
        r#"<print new-system="yes"/>"#
    } else {
        ""
    };
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<score-partwise version="4.0">
  <part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list>
  <part id="P1">
    <measure number="1">
      <attributes>
        <divisions>2</divisions>
        <key><fifths>0</fifths></key>
        <time><beats>4</beats><beat-type>4</beat-type></time>
        <clef><sign>G</sign><line>2</line></clef>
      </attributes>
      <note><pitch><step>C</step><octave>4</octave></pitch><duration>4</duration><type>half</type></note>
      <note><pitch><step>G</step><octave>4</octave></pitch><duration>4</duration><type>half</type><tie type="start"/></note>
    </measure>
    <measure number="2">{print}
      <note><pitch><step>G</step><octave>4</octave></pitch><duration>4</duration><type>half</type><tie type="stop"/></note>
      <note><pitch><step>E</step><octave>4</octave></pitch><duration>4</duration><type>half</type></note>
    </measure>
  </part>
</score-partwise>"#
    )
}

#[test]
fn cross_measure_tie_on_one_system_is_one_element() {
    let mut toolkit = Toolkit::new();
    toolkit.load_music_xml(&tie_across_measures(false)).unwrap();
    let layout = toolkit.layout(&LayoutOptions::default());
    let ties = ties(&layout.elements);
    assert_eq!(ties.len(), 1);
    assert_eq!(
        ties[0].id.as_deref(),
        Some("note-1"),
        "the tie carries the start note's id"
    );
    let (x1, x2) = tie_span(ties[0]);
    let start = layout.bounds_by_id["note-1"];
    let stop = layout.bounds_by_id["note-2"];
    assert!(
        x1 > start.0 + start.2 - 1e-9,
        "starts right of the start notehead"
    );
    assert!(x2 < stop.0 + 1e-9, "ends left of the stop notehead");
    let barline = layout.systems[0].barline_x[1];
    assert!(x1 < barline && barline < x2, "crosses the measure barline");
}

/// A system break between the two notes splits the tie into two half-ties:
/// one to the first system's right edge, one from the second system's
/// first measure to the stop note (both with the start note's id).
#[test]
fn system_break_splits_the_tie_into_two_halves() {
    let mut toolkit = Toolkit::new();
    toolkit.load_music_xml(&tie_across_measures(true)).unwrap();
    let layout = toolkit.layout(&LayoutOptions {
        breaks: Breaks::Encoded,
        ..LayoutOptions::default()
    });
    assert_eq!(layout.systems.len(), 2);
    let ties = ties(&layout.elements);
    assert_eq!(ties.len(), 2, "two half-ties");
    assert!(ties.iter().all(|t| t.id.as_deref() == Some("note-1")));

    let (first, second) = (ties[0], ties[1]);
    let (x1a, x2a) = tie_span(first);
    let (x1b, x2b) = tie_span(second);
    let start = layout.bounds_by_id["note-1"];
    let stop = layout.bounds_by_id["note-2"];
    let system1 = &layout.systems[0];
    let system2 = &layout.systems[1];
    // First half: from the start note to (just short of) the system's last
    // barline, on the first system's staff.
    assert!(x1a > start.0 + start.2 - 1e-9);
    let last_barline = *system1.barline_x.last().unwrap();
    assert!(
        x2a < last_barline && x2a > last_barline - 10.0,
        "ends at the right barline"
    );
    assert!(
        first.bounds.1 < system2.staff_top,
        "drawn on the first system"
    );
    // Second half: from the second system's first measure to the stop note.
    assert!(x1b >= system2.left, "starts within the second system");
    assert!(x1b < stop.0, "starts left of the stop note");
    assert!(x2b < stop.0 + 1e-9, "ends left of the stop notehead");
    assert!(
        second.bounds.1 > system2.staff_top - 10.0,
        "drawn on the second system"
    );
    assert!(
        x2a - x1a > 0.0 && x2b - x1b > 0.0,
        "both halves have positive length"
    );
}

/// Auto cast-off that wraps between the tied notes splits the tie too.
#[test]
fn auto_wrap_between_tied_notes_splits_the_tie() {
    let mut toolkit = Toolkit::new();
    toolkit.load_music_xml(&tie_across_measures(false)).unwrap();
    let one_system = toolkit.layout(&LayoutOptions::default()).width;
    let layout = toolkit.layout(&LayoutOptions {
        system_width: Some(one_system * 0.75),
        ..LayoutOptions::default()
    });
    assert_eq!(layout.systems.len(), 2);
    assert_eq!(ties(&layout.elements).len(), 2);
}
