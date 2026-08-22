//! The Rust side of the golden comparison: what `golden_metrics_tests.rs`
//! reads out of a `Layout` and a `Score` to join against the goldens.

use std::collections::HashMap;

use verovio_rust::score::Score;
use verovio_rust::{ElementKind, Layout, Primitive};

use super::goldens::STAFF_SPACE;
use super::PAGE_MARGIN;

// ---------------------------------------------------------------------------
// Rust-side extraction
// ---------------------------------------------------------------------------

/// Staff tops per system, page-local: staff 0 from `SystemInfo`, the rest
/// from the clef glyphs (one per staff per system, in staff order).
pub fn rust_staff_tops(layout: &Layout, staves: usize) -> Vec<Vec<f64>> {
    let clefs: Vec<f64> = layout
        .elements
        .iter()
        .filter(|e| e.kind == ElementKind::Clef)
        .map(|e| match e.primitive {
            Primitive::Glyph { ch, y, .. } => {
                // G clef origin on the G line (3 spaces below the top), F
                // clef on the F line (1 space below).
                if ch == verovio_rust::smufl::G_CLEF {
                    y - 3.0 * STAFF_SPACE
                } else {
                    y - STAFF_SPACE
                }
            }
            _ => unreachable!(),
        })
        .collect();
    assert_eq!(clefs.len(), staves * layout.systems.len());
    clefs
        .chunks(staves)
        .map(|chunk| chunk.iter().map(|y| y - PAGE_MARGIN).collect())
        .collect()
}

/// The goldens' `on` lists: every note of every onset moment, document
/// order (treble voice then bass), tie continuations included — Verovio's
/// timemap (as the harness extracts it) turns a tie-stop note on at its
/// own onset, where the toolkit's `Layout::timemap` folds continuations
/// into the tie start. Built from the score so the join key matches the
/// harness: `(onset index, slot)`.
pub fn golden_on_lists(score: &Score) -> Vec<Vec<(String, usize)>> {
    use std::collections::BTreeMap;
    let mut moments: BTreeMap<i32, Vec<(String, usize)>> = BTreeMap::new();
    for measure in &score.measures {
        for (voice_index, voice) in measure.voices.iter().enumerate() {
            for event in voice {
                if event.is_rest() {
                    continue;
                }
                let slot = moments.entry(event.onset_units).or_default();
                for note in &event.notes {
                    slot.push((note.id.clone(), voice_index));
                }
            }
        }
    }
    // Treble voice first, then bass, within a moment.
    moments
        .into_values()
        .map(|mut ids| {
            ids.sort_by_key(|(_, voice)| *voice);
            ids
        })
        .collect()
}

/// Notehead origin per note id.
pub fn rust_noteheads(layout: &Layout) -> HashMap<&str, (f64, f64)> {
    let mut heads = HashMap::new();
    for e in &layout.elements {
        if e.kind != ElementKind::Notehead {
            continue;
        }
        if let (Some(id), Primitive::Glyph { x, y, .. }) = (&e.id, &e.primitive) {
            heads.entry(id.as_str()).or_insert((*x - PAGE_MARGIN, *y - PAGE_MARGIN));
        }
    }
    heads
}

/// The parts drawn for a note id, page-local: stem (x, y at the head, y
/// at the tip — carried by the chord's first note), accidental origin x,
/// dot centre (from the dot glyph's bounds), flag code point.
#[derive(Default)]
pub struct RustParts {
    pub stem: Option<(f64, f64, f64)>,
    pub accid_x: Option<f64>,
    pub dot: Option<(f64, f64)>,
    pub flag: Option<u32>,
}

pub fn rust_parts(layout: &Layout) -> HashMap<&str, RustParts> {
    let mut parts: HashMap<&str, RustParts> = HashMap::new();
    for e in &layout.elements {
        let Some(id) = &e.id else { continue };
        match (e.kind, &e.primitive) {
            (ElementKind::Stem, Primitive::Line { x1, y1, y2, .. }) => {
                parts.entry(id).or_default().stem = Some((x1 - PAGE_MARGIN, y1 - PAGE_MARGIN, y2 - PAGE_MARGIN));
            }
            (ElementKind::Accidental, Primitive::Glyph { x, .. }) => {
                parts.entry(id).or_default().accid_x = Some(x - PAGE_MARGIN);
            }
            (ElementKind::Dot, _) => {
                let entry = parts.entry(id).or_default();
                if entry.dot.is_none() {
                    let (x, y, w, h) = e.bounds;
                    entry.dot = Some((x + w / 2.0 - PAGE_MARGIN, y + h / 2.0 - PAGE_MARGIN));
                }
            }
            (ElementKind::Flag, Primitive::Glyph { ch, .. }) => {
                parts.entry(id).or_default().flag = Some(*ch as u32);
            }
            _ => {}
        }
    }
    parts
}

/// Every tie primitive per start-note id, in drawing order (a tie split
/// at a system break has two: the start half, then the end half).
pub fn rust_ties(layout: &Layout) -> HashMap<&str, Vec<(f64, f64, f64, f64)>> {
    let mut ties: HashMap<&str, Vec<(f64, f64, f64, f64)>> = HashMap::new();
    for e in &layout.elements {
        if let (Some(id), Primitive::Tie { x1, y1, x2, y2, .. }) = (&e.id, &e.primitive) {
            ties.entry(id).or_default().push((
                x1 - PAGE_MARGIN,
                y1 - PAGE_MARGIN,
                x2 - PAGE_MARGIN,
                y2 - PAGE_MARGIN,
            ));
        }
    }
    ties
}

/// Per note id: the id of its event's first note (the one carrying the
/// chord's stem and flag), the score measure index, and the voice.
pub fn note_events(score: &Score) -> HashMap<&str, (&str, usize, usize)> {
    let mut out = HashMap::new();
    for (m, measure) in score.measures.iter().enumerate() {
        for (voice, events) in measure.voices.iter().enumerate() {
            for event in events {
                let Some(first) = event.notes.first() else { continue };
                for note in &event.notes {
                    out.insert(note.id.as_str(), (first.id.as_str(), m, voice));
                }
            }
        }
    }
    out
}
