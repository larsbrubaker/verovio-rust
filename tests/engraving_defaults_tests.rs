//! The engraving defaults (`ENGRAVING_DEFAULTS`, Verovio 6.2.1's option
//! values in MEI units) pinned as a snapshot, and the places they land in
//! a layout: element bounds are real glyph boxes, staves sit on
//! `spacingStaff`, systems follow at `spacingSystem`.

use verovio_rust::{ElementKind, EngravingDefaults, LayoutOptions, Primitive, Toolkit, ENGRAVING_DEFAULTS};

/// Snapshot of `src/options.cpp` (6.2.1) — see the field docs of
/// `EngravingDefaults` for the line citations. Any change here is a
/// deliberate departure from the reference and must be argued.
#[test]
fn engraving_defaults_snapshot() {
    let d: EngravingDefaults = ENGRAVING_DEFAULTS;
    assert_eq!(d.staff_line_width, 0.15);
    assert_eq!(d.bar_line_width, 0.30);
    assert_eq!(d.thick_barline_thickness, 1.0);
    assert_eq!(d.bar_line_separation, 0.8);
    assert_eq!(d.stem_width, 0.20);
    assert_eq!(d.ledger_line_thickness, 0.25);
    assert_eq!(d.ledger_line_extension, 0.54);
    assert_eq!(d.spacing_staff, 12.0);
    assert_eq!(d.spacing_system, 4.0);
    assert_eq!(d.default_bottom_margin, 0.5);
    assert_eq!((d.left_margin_clef, d.right_margin_clef), (1.0, 1.0));
    assert_eq!((d.left_margin_key_sig, d.right_margin_key_sig), (1.0, 1.0));
    assert_eq!((d.left_margin_meter_sig, d.right_margin_meter_sig), (1.0, 1.0));
    assert_eq!((d.left_margin_left_bar_line, d.right_margin_left_bar_line), (1.0, 1.0));
    assert_eq!((d.left_margin_right_bar_line, d.right_margin_right_bar_line), (1.0, 0.0));
    assert_eq!((d.left_margin_note, d.right_margin_note), (1.0, 0.0));
    assert_eq!((d.left_margin_rest, d.right_margin_rest), (1.0, 0.0));
    assert_eq!((d.left_margin_accid, d.right_margin_accid), (1.0, 0.5));
    assert_eq!(d.key_sig_step, 0.4);
    assert_eq!((d.brace_gap, d.brace_width), (1.0, 2.0));
    assert_eq!(d.dot_radius, 0.4);
    assert_eq!(d.rest_dot_offset, 2.5);
    // A unit is half a staff space.
    assert_eq!(d.px(12.0, 10.0), 60.0);
}

const GRAND_STAFF: &str = r#"<?xml version="1.0"?>
<score-partwise version="4.0">
  <part-list><score-part id="P1"/></part-list>
  <part id="P1">
    <measure number="1">
      <attributes>
        <divisions>2</divisions>
        <key><fifths>0</fifths></key>
        <time><beats>4</beats><beat-type>4</beat-type></time>
        <staves>2</staves>
        <clef number="1"><sign>G</sign><line>2</line></clef>
        <clef number="2"><sign>F</sign><line>4</line></clef>
      </attributes>
      <note><pitch><step>C</step><octave>5</octave></pitch><duration>2</duration><type>quarter</type><staff>1</staff></note>
      <note><pitch><step>D</step><octave>5</octave></pitch><duration>2</duration><type>quarter</type><staff>1</staff></note>
      <note><pitch><step>E</step><octave>5</octave></pitch><duration>2</duration><type>quarter</type><staff>1</staff></note>
      <note><pitch><step>F</step><octave>5</octave></pitch><duration>2</duration><type>quarter</type><staff>1</staff></note>
      <backup><duration>8</duration></backup>
      <note><pitch><step>C</step><octave>3</octave></pitch><duration>8</duration><type>whole</type><staff>2</staff></note>
    </measure>
    <measure number="2">
      <note><pitch><step>C</step><octave>5</octave></pitch><duration>8</duration><type>whole</type><staff>1</staff></note>
      <backup><duration>8</duration></backup>
      <note><pitch><step>C</step><octave>3</octave></pitch><duration>8</duration><type>whole</type><staff>2</staff></note>
    </measure>
  </part>
</score-partwise>"#;

/// `element_bounds` of a note is its notehead's Leipzig box: about a
/// notehead tall (0.266 em = 1.064 staff spaces), not an em.
#[test]
fn note_bounds_are_a_notehead_not_an_em() {
    let mut toolkit = Toolkit::new();
    toolkit.load_music_xml(GRAND_STAFF).unwrap();
    toolkit.layout(&LayoutOptions::default()); // staff space 10 px, em 40 px
    let (x, y_top, w, h) = toolkit.element_bounds("note-0").unwrap();
    assert!((w - 12.56).abs() < 1e-9, "black notehead width {w}");
    assert!((h - 10.64).abs() < 1e-9, "black notehead height {h}, not the 40 px em");
    // And it is centred on the note's staff position: C5 sits in the third
    // space of the treble staff (1.5 spaces below its top line).
    let staff_top = toolkit.current_layout().unwrap().systems[0].staff_top;
    let center = y_top + h / 2.0;
    assert!((center - (staff_top + 15.0)).abs() < 1e-9, "C5 centre {center}");
    assert!(x > 0.0);
    // Whole noteheads are wider (0.405 em).
    let (_, _, w, h) = toolkit.element_bounds("note-5").unwrap();
    assert!((w - 16.2).abs() < 1e-9, "whole notehead width {w}");
    assert!((h - 10.64).abs() < 1e-9, "whole notehead height {h}");
}

/// Staff placement: the first staff sits half `spacingStaff` below the
/// top, the bass staff `spacingStaff` below the treble, and the next
/// system follows half `spacingStaff` + `spacingSystem` + half
/// `spacingStaff` later — 3, 6 and 8 staff spaces.
#[test]
fn staves_follow_spacing_staff_and_spacing_system() {
    let mut toolkit = Toolkit::new();
    toolkit.load_music_xml(GRAND_STAFF).unwrap();
    let options = LayoutOptions {
        // Narrow enough to put the second measure on its own system.
        system_width: Some(220.0),
        ..LayoutOptions::default()
    };
    let layout = toolkit.layout(&options).clone();
    assert_eq!(layout.systems.len(), 2, "{:?}", layout.systems);
    let sp = options.staff_space;
    let top = layout.systems[0].staff_top;
    assert!((top - (options.margin + 3.0 * sp)).abs() < 1e-9, "first staff top {top}");
    // Bass staff: from the F clef (origin on the second line from the top).
    let clefs: Vec<f64> = layout
        .elements
        .iter()
        .filter(|e| e.kind == ElementKind::Clef)
        .map(|e| match e.primitive {
            Primitive::Glyph { y, .. } => y,
            _ => unreachable!(),
        })
        .collect();
    assert_eq!(clefs.len(), 4);
    let bass_top = clefs[1] - sp;
    assert!((bass_top - (top + 4.0 * sp + 6.0 * sp)).abs() < 1e-9, "bass top {bass_top}");
    // Second system: 4 (staff) + 3 + 2 + 3 spaces below the bass staff's
    // top — nothing in this score overflows the staves.
    let second = layout.systems[1].staff_top;
    assert!((second - (bass_top + 4.0 * sp + 8.0 * sp)).abs() < 1e-9, "second system {second}");
    // The page ends half a staff spacing below the last staff.
    let last_bass_top = clefs[3] - sp;
    assert!((layout.height - (last_bass_top + 4.0 * sp + 3.0 * sp + options.margin)).abs() < 1e-9);
}

/// Ink that reaches further than half `spacingStaff` below a staff pushes
/// the next staff down (`CalcMinimumRequiredSpacing`): a low treble note
/// with its stem keeps its distance from the bass staff.
#[test]
fn overflowing_ink_pushes_the_next_staff_down() {
    let low = GRAND_STAFF.replace(
        "<step>C</step><octave>5</octave></pitch><duration>2</duration>",
        "<step>G</step><octave>2</octave></pitch><duration>2</duration>",
    );
    let mut toolkit = Toolkit::new();
    toolkit.load_music_xml(&low).unwrap();
    let layout = toolkit.layout(&LayoutOptions::default()).clone();
    let sp = 10.0;
    let top = layout.systems[0].staff_top;
    let bass_clef_y = layout
        .elements
        .iter()
        .filter(|e| e.kind == ElementKind::Clef)
        .nth(1)
        .map(|e| match e.primitive {
            Primitive::Glyph { y, .. } => y,
            _ => unreachable!(),
        })
        .unwrap();
    let bass_top = bass_clef_y - sp;
    // G2 in the treble staff: seven spaces below the bottom line, its
    // notehead box reaches past the default 6-space gap, so the bass
    // staff moves down by the overflow plus the half-unit margin (the
    // stem points up and the bass staff's own whole note stays inside it).
    let g2 = toolkit.element_bounds("note-0").unwrap();
    let overflow = g2.1 + g2.3 - (top + 4.0 * sp);
    let expected_gap = overflow + 0.5 * sp / 2.0;
    assert!(expected_gap > 6.0 * sp, "the note overflows: {overflow}");
    assert!(
        (bass_top - (top + 4.0 * sp + expected_gap)).abs() < 1e-9,
        "bass top {bass_top} vs treble bottom + {expected_gap}"
    );
}
