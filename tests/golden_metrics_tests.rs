//! Parity gate against the real Verovio: lays out every piece and
//! generated exercise of the KeyInSight reference harness with the app's
//! options and diffs the result against the harness goldens
//! (`tools/reference-harness/goldens/*.layout.json` / `*.elements.csv`,
//! rendered by `verovio@6.2.0` — engraving-identical to the 6.2.1
//! reference; see the harness README for the schema).
//!
//! The goldens live in the KeyInSight checkout, either the one this repo
//! is a submodule of (`../tools/reference-harness`) or a sibling one
//! (`../KeyInSight/tools/reference-harness`); when neither is there the
//! test prints why and passes (it cannot gate what it cannot see), so the
//! skip is loud on purpose — unless `VEROVIO_GOLDENS_REQUIRED=1` is set,
//! which turns the skip into a failure (for a CI that checks out both
//! repositories).
//!
//! Units: the goldens are in Verovio SVG viewBox units with one staff
//! space = 180 units and a 500-unit page margin; this test lays out with
//! `staff_space = 180`, `margin = 500`, `system_width = 14000` (the
//! harness's 1400 px page at 10 units per px) so one layout px is one
//! golden unit and page-local coordinates are `layout - 500`.
//!
//! Categories and tolerances (in golden units; 180 = one staff space):
//! - system count and per-system measure partition: exact, every render;
//! - staff tops per system (page 1): `STAFF_TOP_TOLERANCE`;
//! - barline x per measure: `BARLINE_TOLERANCE`;
//! - notehead x / y (joined by the goldens' onset index + slot; y relative
//!   to the note's staff top): `NOTE_X_TOLERANCE` / `NOTE_Y_TOLERANCE`;
//! - stem x / y1 / y2, accidental x, dot x / y, flag glyph of every note
//!   (`STEM_X_TOLERANCE`, `STEM_Y_TOLERANCE`, `ACCID_X_TOLERANCE`,
//!   `DOT_X_TOLERANCE`, `DOT_Y_TOLERANCE`, flags exact);
//! - tie endpoints (printed; gated from step 9 of the parity plan).
//!
//! The tolerances gate every render in every category except the
//! (render, category) pairs in `KNOWN_DEVIATIONS`, whose remaining gap is
//! owned by a later step of the parity plan; every other category of
//! those renders is gated like any other (those deltas are still compared
//! and printed, and the distribution gates below include them). The worst
//! cases per category are printed (`cargo test -- --nocapture`) — that
//! print is the parity scoreboard the port tracks.

#[path = "golden_metrics_tests/goldens.rs"]
mod goldens;
#[path = "golden_metrics_tests/rust_side.rs"]
mod rust_side;

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use verovio_rust::score::Score;
use verovio_rust::{Breaks, Layout, LayoutOptions, Toolkit};

use goldens::{read_golden, Golden, STAFF_SPACE};
use rust_side::{golden_on_lists, note_events, rust_noteheads, rust_parts, rust_staff_tops, rust_ties};

pub const PAGE_MARGIN: f64 = 500.0;
const PAGE_WIDTH: f64 = 14000.0;

/// Tolerances, in golden units (1 unit = 1/180 staff space), measured on
/// the corpus after steps 5–7 (glyph metrics, engraving defaults, stems)
/// and tightened to what the data allows:
/// - staff tops: Verovio rounds to integer units, we do not → ≤ 2;
/// - barlines and note x: the reference's integer arithmetic per
///   alignment accumulates to a few units over a measure; the remaining
///   tens of units are single collision rules not yet ported (notehead
///   cut-outs, accidental vertical margins) → ≤ 35 / ≤ 45 (a quarter of a
///   staff space);
/// - note y relative to the staff top: exact → ≤ 1;
/// - stems: x rides on the note x (≤ 45), y1 / y2 are the reference's own
///   integers → ≤ 1;
/// - accidental x: ≤ 45 outside the chord pieces (stacking, step 8);
/// - dots: x rides on the note x, y is the dot location rule → ≤ 1.
const STAFF_TOP_TOLERANCE: f64 = 2.0;
const BARLINE_TOLERANCE: f64 = 35.0;
const NOTE_X_TOLERANCE: f64 = 45.0;
const NOTE_Y_TOLERANCE: f64 = 1.0;
const STEM_X_TOLERANCE: f64 = 45.0;
const STEM_Y_TOLERANCE: f64 = 1.0;
const ACCID_X_TOLERANCE: f64 = 45.0;
const DOT_X_TOLERANCE: f64 = 45.0;
const DOT_Y_TOLERANCE: f64 = 1.0;
/// Distribution gates over *every* render, known deviations included.
const MIN_NOTE_X_WITHIN_10: f64 = 0.97;
const MIN_NOTE_X_WITHIN_45: f64 = 0.99;
const MIN_BARLINE_WITHIN_45: f64 = 0.99;

/// The gated categories of the scoreboard: one exemption in
/// `KNOWN_DEVIATIONS` covers exactly one of these, for exactly one render.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum Category {
    StaffTop,
    Barline,
    NoteX,
    NoteY,
    StemX,
    StemY,
    AccidX,
    DotX,
    DotY,
    Tie,
}

/// The (render, category) pairs whose worst delta exceeds that category's
/// tolerance for a reason owned by a later step of the parity plan
/// (why). They are compared and printed like every other render, and every
/// *other* category of the same render is still gated; only this one pair
/// skips the per-render maximum. Remove an entry when its step lands.
const KNOWN_DEVIATIONS: &[(&str, Category, &str)] = &[
    (
        "moonlight-opening",
        Category::StaffTop,
        "ties as floating positioners in the staff overflow push its systems apart (step 9)",
    ),
    ("gymnopedie-1", Category::AccidX, "chords: stacked accidentals (step 8)"),
];

fn is_known_deviation(name: &str, category: Category) -> bool {
    KNOWN_DEVIATIONS
        .iter()
        .any(|(known, known_category, _)| *known == name && *known_category == category)
}


/// The reference harness of either checkout layout: this repo as a
/// submodule of KeyInSight (`../tools`) first, then a sibling KeyInSight
/// checkout (`../KeyInSight/tools`).
fn harness_dir() -> Option<PathBuf> {
    let parent = Path::new(env!("CARGO_MANIFEST_DIR")).join("..");
    [parent.join("tools"), parent.join("KeyInSight").join("tools")]
        .into_iter()
        .map(|tools| tools.join("reference-harness"))
        .find(|dir| dir.join("goldens").is_dir())
}

fn input_for(harness: &Path, name: &str) -> Option<PathBuf> {
    let piece = harness
        .join("..")
        .join("..")
        .join("keyinsight-core")
        .join("assets")
        .join("pieces")
        .join(format!("{name}.musicxml"));
    if piece.is_file() {
        return Some(piece);
    }
    let generated = harness.join("generated").join(format!("{name}.musicxml"));
    generated.is_file().then_some(generated)
}

fn options_for(mode: &str) -> LayoutOptions {
    let base = LayoutOptions {
        staff_space: STAFF_SPACE,
        margin: PAGE_MARGIN,
        system_width: Some(PAGE_WIDTH),
        ..LayoutOptions::default()
    };
    match mode {
        // The Swift app's auto options: breaks auto, spacing 0.25 / 0.6.
        "auto" => LayoutOptions {
            breaks: Breaks::Auto,
            spacing_linear: 0.25,
            spacing_non_linear: 0.6,
            ..base
        },
        // Feed: encoded breaks, linear spacing (Verovio's default
        // minLastJustification, as the harness rendered it).
        "feed" => LayoutOptions {
            breaks: Breaks::Encoded,
            spacing_linear: 0.3,
            spacing_non_linear: 1.0,
            ..base
        },
        other => panic!("unknown golden mode {other}"),
    }
}

/// One category of the scoreboard: every delta, with the worst cases
/// named.
#[derive(Default)]
struct Deltas {
    values: Vec<f64>,
    /// The deltas of renders that are not known deviations.
    gated: Vec<f64>,
    worst: Vec<(f64, String)>,
}

impl Deltas {
    fn note(&mut self, gated: bool, value: f64, what: impl FnOnce() -> String) {
        self.values.push(value);
        if gated {
            self.gated.push(value);
        }
        self.worst.push((value, what()));
        self.worst.sort_by(|a, b| b.0.partial_cmp(&a.0).unwrap());
        self.worst.truncate(5);
    }
    fn max(&self) -> f64 {
        self.values.iter().copied().fold(0.0, f64::max)
    }
    fn count(&self) -> usize {
        self.values.len()
    }
    /// Share of deltas within `limit`.
    fn within(&self, limit: f64) -> f64 {
        if self.values.is_empty() {
            return 1.0;
        }
        self.values.iter().filter(|v| **v <= limit).count() as f64 / self.values.len() as f64
    }
    /// The largest delta outside the known deviations.
    fn max_gated(&self) -> f64 {
        self.gated.iter().copied().fold(0.0, f64::max)
    }
    fn report(&self, name: &str) {
        eprintln!(
            "  {name} ({} compared): worst {:.1} units ({:.1} outside known deviations); within 2/10/45/90/180 units: {:.1}% / {:.1}% / {:.1}% / {:.1}% / {:.1}%",
            self.count(),
            self.max(),
            self.max_gated(),
            self.within(2.0) * 100.0,
            self.within(10.0) * 100.0,
            self.within(45.0) * 100.0,
            self.within(90.0) * 100.0,
            self.within(180.0) * 100.0,
        );
        for (value, what) in &self.worst {
            eprintln!("      {value:.1}: {what}");
        }
    }
}

#[derive(Default)]
struct Scoreboard {
    renders: usize,
    structure_match: usize,
    structure_mismatch: Vec<String>,
    staff_top: Deltas,
    barline: Deltas,
    note_x: Deltas,
    note_y: Deltas,
    stem_x: Deltas,
    stem_y: Deltas,
    stem_missing: usize,
    accid_x: Deltas,
    accid_missing: usize,
    dot_x: Deltas,
    dot_y: Deltas,
    dot_missing: usize,
    flag_mismatch: usize,
    tie_start: Deltas,
    tie_end: Deltas,
    tie_missing: usize,
    notes_missing: usize,
}

fn compare(golden: &Golden, layout: &Layout, score: &Score, board: &mut Scoreboard) {
    let score_staves = score.staves;
    let on_lists = golden_on_lists(score);
    board.renders += 1;
    let tag = format!("{}.{}", golden.name, golden.mode);

    // Structure: system count and the measure partition.
    let partition_matches = layout.systems.len() == golden.system_count
        && layout
            .systems
            .iter()
            .zip(&golden.systems)
            .all(|(r, g)| r.measures.start == g.first_measure && r.measure_count == g.measure_count);
    let total_measures: usize = layout.systems.iter().map(|s| s.measure_count).sum();
    assert_eq!(total_measures, golden.measure_count, "{tag}: measure count");
    if !partition_matches {
        board.structure_mismatch.push(format!(
            "{tag}: rust {:?} vs verovio {:?}",
            layout.systems.iter().map(|s| s.measure_count).collect::<Vec<_>>(),
            golden.systems.iter().map(|s| s.measure_count).collect::<Vec<_>>()
        ));
        return;
    }
    board.structure_match += 1;
    let gated = |category: Category| !is_known_deviation(&golden.name, category);

    // Staff tops (page-local, page 1 only) and barlines.
    let tops = rust_staff_tops(layout, score_staves);
    for (i, (rust, gold)) in layout.systems.iter().zip(&golden.systems).enumerate() {
        if gold.page == 1 {
            for (s, (r_top, (g_top, _))) in tops[i].iter().zip(&gold.staves).enumerate() {
                board.staff_top.note(gated(Category::StaffTop), (r_top - g_top).abs(), || {
                    format!("{tag} system {i} staff {s}: rust {} vs verovio {g_top}", r_top)
                });
            }
        }
        // Rust lists the opening barline first.
        for (m, (r_x, g_x)) in rust.barline_x[1..].iter().zip(&gold.barline_x).enumerate() {
            let r_x = r_x - PAGE_MARGIN;
            board.barline.note(gated(Category::Barline), (r_x - g_x).abs(), || {
                format!("{tag} system {i} measure {m}: rust {r_x} vs verovio {g_x}")
            });
        }
    }

    // Notes, joined by (onset, slot) through the timemap.
    let heads = rust_noteheads(layout);
    let parts = rust_parts(layout);
    let events = note_events(score);
    for note in &golden.notes {
        let Some(entry) = on_lists.get(note.onset) else {
            board.notes_missing += 1;
            continue;
        };
        let Some((id, voice)) = entry.get(note.slot) else {
            board.notes_missing += 1;
            continue;
        };
        let Some(&(x, y)) = heads.get(id.as_str()) else {
            board.notes_missing += 1;
            continue;
        };
        // The structure matched, so the golden's system index is ours; the
        // voice is the staff.
        let rust_staff_top = tops[note.system][*voice];
        board.note_x.note(gated(Category::NoteX), (x - note.x).abs(), || {
            format!("{tag} {id} (onset {} slot {}): x rust {x} vs verovio {}", note.onset, note.slot, note.x)
        });
        let (ry, gy) = (y - rust_staff_top, note.y - note.staff_top);
        board.note_y.note(gated(Category::NoteY), (ry - gy).abs(), || {
            format!("{tag} {id} (onset {} slot {}): y rust {ry} vs verovio {gy}", note.onset, note.slot)
        });

        // The note's parts. Stems and flags hang off the event's first note.
        let (first_id, _, _) = events[id.as_str()];
        let own = parts.get(id.as_str());
        let first = parts.get(first_id);
        let rel = |v: f64| v - rust_staff_top;
        let grel = |v: f64| v - note.staff_top;
        match (note.stem, first.and_then(|p| p.stem)) {
            (Some((gx, gy1, gy2)), Some((rx, ry1, ry2))) => {
                board.stem_x.note(gated(Category::StemX), (rx - gx).abs(), || {
                    format!("{tag} {id}: stem x rust {rx} vs verovio {gx}")
                });
                board.stem_y.note(gated(Category::StemY), (rel(ry1) - grel(gy1)).abs(), || {
                    format!("{tag} {id}: stem y1 rust {} vs verovio {}", rel(ry1), grel(gy1))
                });
                board.stem_y.note(gated(Category::StemY), (rel(ry2) - grel(gy2)).abs(), || {
                    format!("{tag} {id}: stem y2 rust {} vs verovio {}", rel(ry2), grel(gy2))
                });
            }
            (None, None) => {}
            _ => board.stem_missing += 1,
        }
        match (note.accid_x, own.and_then(|p| p.accid_x)) {
            (Some(gx), Some(rx)) => board.accid_x.note(gated(Category::AccidX), (rx - gx).abs(), || {
                format!("{tag} {id}: accidental x rust {rx} vs verovio {gx}")
            }),
            (None, None) => {}
            _ => board.accid_missing += 1,
        }
        // Verovio draws a chord's dots as one element of the chord (the
        // harness records none per chord note); this port draws each
        // note's dot with the note's id, so chord dots are not compared.
        let in_chord = events.values().filter(|(f, _, _)| *f == first_id).count() > 1;
        match (note.dot, own.and_then(|p| p.dot)) {
            (Some((gx, gy)), Some((rx, ry))) => {
                board.dot_x.note(gated(Category::DotX), (rx - gx).abs(), || {
                    format!("{tag} {id}: dot x rust {rx} vs verovio {gx}")
                });
                board.dot_y.note(gated(Category::DotY), (rel(ry) - grel(gy)).abs(), || {
                    format!("{tag} {id}: dot y rust {} vs verovio {}", rel(ry), grel(gy))
                });
            }
            (None, None) => {}
            (None, Some(_)) if in_chord => {}
            _ => board.dot_missing += 1,
        }
        if note.flag != first.and_then(|p| p.flag) {
            board.flag_mismatch += 1;
        }
    }

    // Ties: a golden tie joins to the Rust tie of the same system and
    // start measure whose start point is nearest; its spanning half (same
    // golden id) to that Rust tie's second primitive.
    let ties = rust_ties(layout);
    let mut matched: HashMap<&str, &str> = HashMap::new(); // golden tie id -> note id
    for tie in &golden.ties {
        let rust = if tie.span {
            matched
                .get(tie.id.as_str())
                .and_then(|id| ties.get(id).and_then(|t| t.get(1)).map(|t| (*id, *t)))
        } else {
            ties.iter()
                .filter_map(|(id, halves)| {
                    let (_, measure, _) = events[id];
                    let system = layout.systems.iter().position(|s| s.measures.contains(&measure))?;
                    (measure as i64 == tie.measure && system == tie.system).then_some((*id, halves[0]))
                })
                .min_by(|a, b| {
                    let d = |t: &(f64, f64, f64, f64)| (t.0 - tie.x1).abs() + (t.1 - tie.y1).abs();
                    d(&a.1).partial_cmp(&d(&b.1)).unwrap()
                })
                .inspect(|(id, _)| {
                    matched.insert(tie.id.as_str(), id);
                })
        };
        let Some((id, (x1, y1, x2, y2))) = rust else {
            board.tie_missing += 1;
            continue;
        };
        let kind = if tie.span { "tie-span" } else { "tie" };
        board.tie_start.note(gated(Category::Tie), (x1 - tie.x1).abs().max((y1 - tie.y1).abs()), || {
            format!("{tag} {kind} {id}: start rust ({x1}, {y1}) vs verovio ({}, {})", tie.x1, tie.y1)
        });
        board.tie_end.note(gated(Category::Tie), (x2 - tie.x2).abs().max((y2 - tie.y2).abs()), || {
            format!("{tag} {kind} {id}: end rust ({x2}, {y2}) vs verovio ({}, {})", tie.x2, tie.y2)
        });
    }
}

/// Skip (pass) with a message, unless `VEROVIO_GOLDENS_REQUIRED=1` makes
/// the absence of goldens a failure.
fn skip(why: &str) {
    let required = std::env::var("VEROVIO_GOLDENS_REQUIRED").is_ok_and(|v| v == "1");
    assert!(!required, "VEROVIO_GOLDENS_REQUIRED=1 but {why}");
    eprintln!("SKIP golden_metrics_tests: {why}");
}

#[test]
fn layout_matches_the_verovio_goldens() {
    let Some(harness) = harness_dir() else {
        skip("no reference harness goldens at ../tools or ../KeyInSight/tools (reference-harness/goldens)");
        return;
    };
    let mut layouts: Vec<PathBuf> = fs::read_dir(harness.join("goldens"))
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.to_str().is_some_and(|s| s.ends_with(".layout.json")))
        .collect();
    layouts.sort();
    if layouts.is_empty() {
        skip("the goldens directory is empty");
        return;
    }

    let mut board = Scoreboard::default();
    let mut skipped = 0usize;
    for layout_path in &layouts {
        let golden = read_golden(layout_path);
        let Some(input) = input_for(&harness, &golden.name) else {
            eprintln!("SKIP {}: no MusicXML input for it", golden.name);
            skipped += 1;
            continue;
        };
        let xml = fs::read_to_string(&input).unwrap();
        let mut toolkit = Toolkit::new();
        toolkit
            .load_music_xml(&xml)
            .unwrap_or_else(|e| panic!("{}: {e:?}", golden.name));
        let layout = toolkit.layout(&options_for(&golden.mode)).clone();
        let score = toolkit.score().unwrap();
        compare(&golden, &layout, score, &mut board);
    }

    eprintln!("golden parity scoreboard ({} renders, {skipped} skipped):", board.renders);
    eprintln!(
        "  structure (system count + measure partition): {}/{} match",
        board.structure_match, board.renders
    );
    for m in &board.structure_mismatch {
        eprintln!("    mismatch {m}");
    }
    board.staff_top.report("staff tops (page 1)");
    board.barline.report("barline x");
    board.note_x.report("note x");
    board.note_y.report("note y (relative to staff top)");
    board.stem_x.report("stem x");
    board.stem_y.report("stem y1/y2 (relative to staff top)");
    eprintln!("  stems present on one side only: {}", board.stem_missing);
    board.accid_x.report("accidental x");
    eprintln!("  accidentals drawn on one side only: {}", board.accid_missing);
    board.dot_x.report("dot x");
    board.dot_y.report("dot y (relative to staff top)");
    eprintln!("  dots drawn on one side only: {}", board.dot_missing);
    eprintln!("  flag mismatches: {}", board.flag_mismatch);
    board.tie_start.report("tie start (max of |dx|, |dy|)");
    board.tie_end.report("tie end (max of |dx|, |dy|)");
    eprintln!("  ties unmatched: {}", board.tie_missing);
    eprintln!("  notes unmatched by (onset, slot): {}", board.notes_missing);
    for (name, category, why) in KNOWN_DEVIATIONS {
        eprintln!("  known deviation: {name} / {category:?} — {why}");
    }

    assert!(board.renders > 0, "no golden was compared");
    assert_eq!(board.notes_missing, 0, "every golden note joins to a Rust note");
    assert!(
        board.structure_mismatch.is_empty(),
        "system structure differs in {} renders: {:?}",
        board.structure_mismatch.len(),
        board.structure_mismatch
    );
    assert!(
        board.staff_top.max_gated() <= STAFF_TOP_TOLERANCE,
        "staff tops: {:?}",
        board.staff_top.worst
    );
    assert!(
        board.barline.max_gated() <= BARLINE_TOLERANCE,
        "barlines: {:?}",
        board.barline.worst
    );
    assert!(board.note_x.max_gated() <= NOTE_X_TOLERANCE, "note x: {:?}", board.note_x.worst);
    assert!(board.note_y.max_gated() <= NOTE_Y_TOLERANCE, "note y: {:?}", board.note_y.worst);
    assert!(board.stem_x.max_gated() <= STEM_X_TOLERANCE, "stem x: {:?}", board.stem_x.worst);
    assert!(board.stem_y.max_gated() <= STEM_Y_TOLERANCE, "stem y: {:?}", board.stem_y.worst);
    assert_eq!(board.stem_missing, 0, "every note has a stem on both sides or neither");
    assert_eq!(board.flag_mismatch, 0, "flag glyphs match");
    assert!(board.accid_x.max_gated() <= ACCID_X_TOLERANCE, "accidental x: {:?}", board.accid_x.worst);
    assert_eq!(board.accid_missing, 0, "accidentals are drawn on both sides or neither");
    assert!(board.dot_x.max_gated() <= DOT_X_TOLERANCE, "dot x: {:?}", board.dot_x.worst);
    assert!(board.dot_y.max_gated() <= DOT_Y_TOLERANCE, "dot y: {:?}", board.dot_y.worst);
    assert_eq!(board.dot_missing, 0, "dots are drawn on both sides or neither (single notes)");
    assert!(
        board.note_x.within(10.0) >= MIN_NOTE_X_WITHIN_10,
        "only {:.1}% of notes within 10 units",
        board.note_x.within(10.0) * 100.0
    );
    assert!(
        board.note_x.within(45.0) >= MIN_NOTE_X_WITHIN_45,
        "only {:.1}% of notes within 45 units",
        board.note_x.within(45.0) * 100.0
    );
    assert!(
        board.barline.within(45.0) >= MIN_BARLINE_WITHIN_45,
        "only {:.1}% of barlines within 45 units",
        board.barline.within(45.0) * 100.0
    );
}
