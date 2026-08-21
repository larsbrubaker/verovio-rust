//! Table-driven checks of the engraving rules verified against Verovio
//! 6.2.1 (`docs/porting.md`, "Verified against the C++"): flags instead of
//! inferred beams, augmentation-dot placement, the explicit-only accidental
//! policy, and the light-heavy end barline.

use verovio_rust::score::BarlineStyle;
use verovio_rust::{ElementKind, LaidOutElement, Layout, LayoutOptions, Primitive, Toolkit};

const SP: f64 = 10.0; // LayoutOptions::default().staff_space

fn score_xml(fifths: i32, clef_sign: &str, measures: &str) -> String {
    format!(
        r#"<?xml version="1.0" encoding="UTF-8"?>
<score-partwise version="4.0">
  <part-list><score-part id="P1"><part-name>Piano</part-name></score-part></part-list>
  <part id="P1">
    <measure number="1">
      <attributes>
        <divisions>2</divisions>
        <key><fifths>{fifths}</fifths></key>
        <time><beats>4</beats><beat-type>4</beat-type></time>
        <clef><sign>{clef_sign}</sign><line>{}</line></clef>
      </attributes>{measures}
  </part>
</score-partwise>"#,
        if clef_sign == "F" { 4 } else { 2 }
    )
}

fn note(step: &str, octave: i32, alter: i32, duration: i32, extra: &str) -> String {
    let alter = if alter == 0 {
        String::new()
    } else {
        format!("<alter>{alter}</alter>")
    };
    format!(
        "<note><pitch><step>{step}</step>{alter}<octave>{octave}</octave></pitch><duration>{duration}</duration>{extra}</note>"
    )
}

fn engrave(xml: &str) -> Layout {
    engrave_with(xml, &LayoutOptions::default())
}

fn engrave_with(xml: &str, options: &LayoutOptions) -> Layout {
    let mut toolkit = Toolkit::new();
    toolkit.load_music_xml(xml).expect("subset score loads");
    toolkit.layout(options).clone()
}

fn of_kind(layout: &Layout, kind: ElementKind) -> Vec<&LaidOutElement> {
    layout.elements.iter().filter(|e| e.kind == kind).collect()
}

fn glyph_y(element: &LaidOutElement) -> f64 {
    match element.primitive {
        Primitive::Glyph { y, .. } => y,
        _ => panic!("expected a glyph"),
    }
}

fn line(element: &LaidOutElement) -> (f64, f64) {
    match element.primitive {
        Primitive::Line { x1, thickness, .. } => (x1, thickness),
        _ => panic!("expected a line"),
    }
}

/// `<beam>`-less eighths are flagged, never beamed (Verovio infers no
/// beams: `ReadMusicXmlBeamStart` only).
#[test]
fn beamless_eighths_carry_flags() {
    let eighth = |step: &str| note(step, 4, 0, 1, "<type>eighth</type>");
    let rest_eighth = "<note><rest/><duration>1</duration><type>eighth</type></note>";
    let cases: Vec<(&str, String, usize)> = vec![
        (
            "adjacent pair",
            format!("{}{}", eighth("C"), eighth("D")),
            2,
        ),
        (
            "four in a row",
            format!(
                "{}{}{}{}",
                eighth("C"),
                eighth("D"),
                eighth("E"),
                eighth("F")
            ),
            4,
        ),
        (
            "eighth then rest",
            format!("{}{}", eighth("C"), rest_eighth),
            1,
        ),
        (
            "off-beat pair",
            format!("{}{}{}", note("C", 4, 0, 2, ""), eighth("D"), eighth("E")),
            2,
        ),
    ];
    for (name, notes, flags) in cases {
        let xml = score_xml(0, "G", &format!("{notes}</measure>"));
        let layout = engrave(&xml);
        assert_eq!(
            of_kind(&layout, ElementKind::Flag).len(),
            flags,
            "{name}: flags"
        );
        let stems = of_kind(&layout, ElementKind::Stem).len();
        assert!(stems >= flags, "{name}: every flagged note has a stem");
        // Nothing but stems/flags connects the eighths: no horizontal
        // stroke at stem-tip height (the former pair beam).
        let horizontal_strokes = layout
            .elements
            .iter()
            .filter(|e| {
                matches!(e.primitive, Primitive::Line { y1, y2, .. } if y1 == y2)
                    && !matches!(e.kind, ElementKind::StaffLine | ElementKind::LedgerLine)
            })
            .count();
        assert_eq!(horizontal_strokes, 0, "{name}: no beam strokes");
    }
}

/// `Note::CalcDotLocations`: a dot moves into the space above when the
/// note sits on a line; in a space it stays at the note's y.
#[test]
fn note_dots_move_off_lines() {
    // (clef, step, octave, on a line?)
    let cases = [
        ("G", "E", 4, true),  // bottom line
        ("G", "F", 4, false), // first space
        ("G", "B", 4, true),  // middle line
        ("G", "C", 5, false), // third space
        ("G", "A", 5, true),  // first ledger line above
        ("G", "C", 4, true),  // middle C ledger line
        ("G", "D", 4, false), // below the staff, in a space
        ("F", "D", 3, true),  // bass middle line
        ("F", "E", 3, false), // bass third space
        ("F", "G", 2, true),  // bass bottom line
    ];
    for (clef, step, octave, on_line) in cases {
        let xml = score_xml(
            0,
            clef,
            &format!(
                "{}{}</measure>",
                note(step, octave, 0, 6, "<type>half</type><dot/>"),
                note(step, octave, 0, 2, "<type>quarter</type>")
            ),
        );
        let layout = engrave(&xml);
        // The notehead's origin y (its bounds are the real Leipzig box,
        // which is not symmetric for the half notehead).
        let head_y = glyph_y(
            of_kind(&layout, ElementKind::Notehead)
                .into_iter()
                .find(|e| e.id.as_deref() == Some("note-0"))
                .unwrap(),
        );
        let dots = of_kind(&layout, ElementKind::Dot);
        assert_eq!(dots.len(), 1, "{clef} {step}{octave}: one dot");
        let expected = if on_line { head_y - 0.5 * SP } else { head_y };
        assert!(
            (glyph_y(dots[0]) - expected).abs() < 1e-9,
            "{clef} {step}{octave}: dot y {} vs expected {expected} (on line: {on_line})",
            glyph_y(dots[0])
        );
    }
}

/// Rests sit on the middle line (the whole rest hangs from the line
/// above), so their dots always move up into the space above
/// (`CalcDotsFunctor::VisitRest`).
#[test]
fn rest_dots_sit_in_the_space_above_the_line() {
    // (name, dotted rest, notes filling the rest of the measure)
    let cases = [
        ("half", 6, "<type>half</type><dot/>", note("C", 5, 0, 2, "")),
        (
            "quarter",
            3,
            "<type>quarter</type><dot/>",
            format!("{}{}", note("C", 5, 0, 1, ""), note("C", 5, 0, 4, "")),
        ),
    ];
    for (name, duration, extra, filler) in cases {
        let rest = format!("<note><rest/><duration>{duration}</duration>{extra}</note>");
        let xml = score_xml(0, "G", &format!("{rest}{filler}</measure>"));
        let layout = engrave(&xml);
        let middle = layout.systems[0].staff_top + 2.0 * SP;
        let dots = of_kind(&layout, ElementKind::Dot);
        assert_eq!(dots.len(), 1, "{name} rest: one dot");
        let rest_y = glyph_y(of_kind(&layout, ElementKind::Rest)[0]);
        assert!(
            (rest_y - middle).abs() < 1e-9,
            "{name} rest sits on the middle line"
        );
        assert!(
            (glyph_y(dots[0]) - (middle - 0.5 * SP)).abs() < 1e-9,
            "{name} rest dot in the space above"
        );
    }
}

/// Only an explicit `<accidental>` draws a glyph (Verovio `@accid`);
/// `<alter>` alone — in or out of key — never does, but still sets the
/// pitch.
#[test]
fn accidental_glyphs_follow_explicit_accidentals_only() {
    /// (fifths, alter, `<accidental>` text, expected glyph count, expected glyph)
    type Case = (i32, i32, Option<&'static str>, usize, Option<char>);
    let cases: [Case; 7] = [
        (0, 1, None, 0, None),
        (
            0,
            1,
            Some("sharp"),
            1,
            Some(verovio_rust::smufl::ACCIDENTAL_SHARP),
        ),
        (1, 1, None, 0, None),
        (
            1,
            1,
            Some("sharp"),
            1,
            Some(verovio_rust::smufl::ACCIDENTAL_SHARP),
        ),
        (1, 0, None, 0, None),
        (
            1,
            0,
            Some("natural"),
            1,
            Some(verovio_rust::smufl::ACCIDENTAL_NATURAL),
        ),
        (
            -1,
            -1,
            Some("flat"),
            1,
            Some(verovio_rust::smufl::ACCIDENTAL_FLAT),
        ),
    ];
    for (fifths, alter, accidental, count, glyph) in cases {
        let extra = match accidental {
            Some(text) => format!("<type>whole</type><accidental>{text}</accidental>"),
            None => "<type>whole</type>".to_string(),
        };
        let step = if alter < 0 { "B" } else { "F" };
        let xml = score_xml(
            fifths,
            "G",
            &format!("{}</measure>", note(step, 4, alter, 8, &extra)),
        );
        let mut toolkit = Toolkit::new();
        toolkit.load_music_xml(&xml).unwrap();
        let layout = toolkit.layout(&LayoutOptions::default());
        let accidentals = of_kind(layout, ElementKind::Accidental);
        assert_eq!(
            accidentals.len(),
            count,
            "fifths {fifths}, alter {alter}, accidental {accidental:?}"
        );
        if let Some(expected) = glyph {
            let Primitive::Glyph { ch, .. } = accidentals[0].primitive else {
                panic!("accidental is a glyph");
            };
            assert_eq!(ch, expected);
        }
        // The pitch keeps the spelled alteration regardless.
        let midi = 60 + if alter < 0 { 11 } else { 5 } + alter;
        assert_eq!(toolkit.note_midi("note-0"), Some(midi as u8));
    }
}

/// `<barline>` import: `light-heavy` on the right (or unlocated) barline
/// engraves Verovio's `BARRENDITION_end` — thin line at the barline x, the
/// thick line `barLineSeparation` + half of both widths further right, the
/// staff lines running to its right edge. Everything else stays single;
/// no `<barline>` at all (Verovio adds none) stays single too.
#[test]
fn end_barline_only_from_encoded_light_heavy() {
    let cases = [
        ("no <barline>", "", BarlineStyle::Single),
        (
            "light-heavy right",
            r#"<barline location="right"><bar-style>light-heavy</bar-style></barline>"#,
            BarlineStyle::End,
        ),
        (
            "light-heavy unlocated",
            r#"<barline><bar-style>light-heavy</bar-style></barline>"#,
            BarlineStyle::End,
        ),
        (
            "light-heavy left is not a right barline",
            r#"<barline location="left"><bar-style>light-heavy</bar-style></barline>"#,
            BarlineStyle::Single,
        ),
        (
            "regular",
            r#"<barline location="right"><bar-style>regular</bar-style></barline>"#,
            BarlineStyle::Single,
        ),
        (
            "repeat is outside the subset",
            r#"<barline location="right"><bar-style>light-heavy</bar-style><repeat direction="backward"/></barline>"#,
            BarlineStyle::Single,
        ),
    ];
    let thin = 0.15 * SP;
    let thick = 0.5 * SP;
    let separation = 0.4 * SP;
    for (name, barline, style) in cases {
        let xml = score_xml(
            0,
            "G",
            &format!(
                "{}{barline}</measure>",
                note("C", 5, 0, 8, "<type>whole</type>")
            ),
        );
        let mut toolkit = Toolkit::new();
        toolkit.load_music_xml(&xml).unwrap();
        assert_eq!(
            toolkit.score().unwrap().measures[0].right_barline,
            style,
            "{name}"
        );
        let layout = toolkit.layout(&LayoutOptions::default()).clone();
        let barlines = of_kind(&layout, ElementKind::Barline);
        let system = &layout.systems[0];
        let thin_x = system.barline_x[1];
        match style {
            BarlineStyle::Single => {
                assert_eq!(barlines.len(), 2, "{name}: opening + one measure barline");
                assert!(
                    barlines.iter().all(|b| line(b).1 == thin),
                    "{name}: all thin"
                );
                // The staff lines run to the barline's right edge.
                assert_eq!(system.right, thin_x + thin / 2.0, "{name}: plain barline gap");
            }
            BarlineStyle::End => {
                assert_eq!(barlines.len(), 3, "{name}: opening + thin + thick");
                let thick_line = barlines
                    .iter()
                    .find(|b| line(b).1 == thick)
                    .unwrap_or_else(|| panic!("{name}: a thick line"));
                let (thick_x, _) = line(thick_line);
                assert!(
                    (thick_x - (thin_x + separation + (thick + thin) / 2.0)).abs() < 1e-9,
                    "{name}: thick line position"
                );
                assert!(
                    (system.right - (thick_x + thick / 2.0)).abs() < 1e-9,
                    "{name}: staff lines run to the thick line's right edge"
                );
                assert_eq!(
                    barlines.iter().filter(|b| line(b).1 == thin).count(),
                    2,
                    "{name}: opening and measure thin lines"
                );
            }
        }
    }
}

/// The end barline's extra width is non-justifiable furniture: a justified
/// last system still lands its right edge on `system_width - margin`.
#[test]
fn end_barline_keeps_justified_systems_on_target() {
    let notes = || {
        format!(
            "{}{}{}{}",
            note("C", 5, 0, 2, ""),
            note("D", 5, 0, 2, ""),
            note("E", 5, 0, 2, ""),
            note("F", 5, 0, 2, "")
        )
    };
    let end = r#"<barline location="right"><bar-style>light-heavy</bar-style></barline>"#;
    let body = format!(
        "{}</measure><measure number=\"2\">{}</measure><measure number=\"3\">{}</measure><measure number=\"4\">{}{end}</measure>",
        notes(),
        notes(),
        notes(),
        notes()
    );
    let xml = score_xml(0, "G", &body);
    let options = LayoutOptions {
        system_width: Some(420.0),
        min_last_justification: 0.0,
        ..LayoutOptions::default()
    };
    let layout = engrave_with(&xml, &options);
    assert!(layout.systems.len() >= 2, "wraps into several systems");
    for system in &layout.systems {
        assert!(
            (system.right - (420.0 - options.margin)).abs() < 1e-6,
            "system {} right edge {} on target",
            system.index,
            system.right
        );
    }
    assert!((layout.width - 420.0).abs() < 1e-6);
    let thick = of_kind(&layout, ElementKind::Barline)
        .into_iter()
        .filter(|b| line(b).1 == 0.5 * SP)
        .count();
    assert_eq!(thick, 1, "one thick end line");
}
