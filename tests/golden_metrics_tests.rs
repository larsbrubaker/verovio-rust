//! Parity gate against the real Verovio: lays out every piece and
//! generated exercise of the KeyInSight reference harness with the app's
//! options and diffs the result against the harness goldens
//! (`tools/reference-harness/goldens/*.layout.json` / `*.elements.csv`,
//! rendered by `verovio@6.2.0` — engraving-identical to the 6.2.1
//! reference; see the harness README for the schema).
//!
//! The goldens live in the sibling KeyInSight checkout
//! (`../KeyInSight/tools/reference-harness`); when that checkout or the
//! goldens are missing the test prints why and passes (it cannot gate
//! what it cannot see), so the skip is loud on purpose.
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
//!   to the note's staff top): `NOTE_X_TOLERANCE` / `NOTE_Y_TOLERANCE`.
//!
//! The tolerances gate every render except the ones in
//! `KNOWN_DEVIATIONS`, whose remaining gap is owned by a later step of the
//! parity plan (those are still compared and printed, and the
//! distribution gates below include them). The worst cases per category
//! are printed (`cargo test -- --nocapture`) — that print is the parity
//! scoreboard the port tracks.

use std::collections::HashMap;
use std::fs;
use std::path::{Path, PathBuf};

use verovio_rust::score::Score;
use verovio_rust::{Breaks, ElementKind, Layout, LayoutOptions, Primitive, Toolkit};

const STAFF_SPACE: f64 = 180.0;
const PAGE_MARGIN: f64 = 500.0;
const PAGE_WIDTH: f64 = 14000.0;

/// Tolerances, in golden units (1 unit = 1/180 staff space), measured on
/// the corpus after steps 5–6 (glyph metrics + engraving defaults) and
/// tightened to what the data allows:
/// - staff tops: Verovio rounds to integer units, we do not → ≤ 2;
/// - barlines and note x: the reference's integer arithmetic per
///   alignment accumulates to a few units over a measure; the remaining
///   tens of units are single collision rules not yet ported (notehead
///   cut-outs, accidental vertical margins, stem lengths) → ≤ 45 (a
///   quarter of a staff space);
/// - note y relative to the staff top: exact → ≤ 1.
const STAFF_TOP_TOLERANCE: f64 = 2.0;
const BARLINE_TOLERANCE: f64 = 45.0;
const NOTE_X_TOLERANCE: f64 = 45.0;
const NOTE_Y_TOLERANCE: f64 = 1.0;
/// Distribution gates over *every* render, known deviations included.
const MIN_NOTE_X_WITHIN_10: f64 = 0.90;
const MIN_NOTE_X_WITHIN_45: f64 = 0.95;
const MIN_BARLINE_WITHIN_45: f64 = 0.95;

/// Renders whose worst deltas exceed the tolerances for a reason owned by
/// a later step of the parity plan (name → why). They are compared and
/// printed like every other render; only the per-render maxima skip the
/// gate. Remove an entry when its step lands.
const KNOWN_DEVIATIONS: &[(&str, &str)] = &[
    (
        "moonlight-opening",
        "chords: notehead shifts for seconds and stacked accidentals (step 8) widen its columns; \
         its last system then crosses the minLastJustification threshold; ties and long stems \
         below the bass staff push its systems apart (steps 7, 9)",
    ),
    (
        "gen-s4-right-2m",
        "stem length: Verovio extends the stems of far ledger-line notes to the middle line, so \
         their flags clear the next note (step 7)",
    ),
    (
        "gen-s4-both-2m",
        "stem length of far ledger-line notes (step 7), as gen-s4-right-2m",
    ),
    (
        "gen-s4-right-4m",
        "stem length of far ledger-line notes (step 7), as gen-s4-right-2m",
    ),
];

fn is_known_deviation(name: &str) -> bool {
    KNOWN_DEVIATIONS.iter().any(|(known, _)| *known == name)
}

// ---------------------------------------------------------------------------
// A minimal JSON reader for the layout goldens (numbers, strings, arrays,
// objects, bools, null — nothing more is needed).
// ---------------------------------------------------------------------------

#[derive(Debug, Clone)]
#[allow(dead_code)] // a complete little reader; the goldens use a subset
enum Json {
    Null,
    Bool(bool),
    Num(f64),
    Str(String),
    Arr(Vec<Json>),
    Obj(Vec<(String, Json)>),
}

impl Json {
    fn get(&self, key: &str) -> &Json {
        match self {
            Json::Obj(fields) => fields
                .iter()
                .find(|(k, _)| k == key)
                .map(|(_, v)| v)
                .unwrap_or_else(|| panic!("missing key {key}")),
            _ => panic!("not an object when looking for {key}"),
        }
    }
    fn num(&self) -> f64 {
        match self {
            Json::Num(n) => *n,
            other => panic!("not a number: {other:?}"),
        }
    }
    fn arr(&self) -> &[Json] {
        match self {
            Json::Arr(items) => items,
            other => panic!("not an array: {other:?}"),
        }
    }
}

struct JsonReader<'a> {
    bytes: &'a [u8],
    pos: usize,
}

impl JsonReader<'_> {
    fn parse(text: &str) -> Json {
        let mut reader = JsonReader { bytes: text.as_bytes(), pos: 0 };
        let value = reader.value();
        reader.ws();
        assert_eq!(reader.pos, reader.bytes.len(), "trailing JSON");
        value
    }
    fn ws(&mut self) {
        while self.pos < self.bytes.len() && self.bytes[self.pos].is_ascii_whitespace() {
            self.pos += 1;
        }
    }
    fn eat(&mut self, b: u8) {
        self.ws();
        assert_eq!(self.bytes[self.pos], b, "expected {} at {}", b as char, self.pos);
        self.pos += 1;
    }
    fn value(&mut self) -> Json {
        self.ws();
        match self.bytes[self.pos] {
            b'{' => {
                self.pos += 1;
                let mut fields = Vec::new();
                self.ws();
                if self.bytes[self.pos] == b'}' {
                    self.pos += 1;
                    return Json::Obj(fields);
                }
                loop {
                    self.ws();
                    let key = self.string();
                    self.eat(b':');
                    let value = self.value();
                    fields.push((key, value));
                    self.ws();
                    if self.bytes[self.pos] == b',' {
                        self.pos += 1;
                    } else {
                        self.eat(b'}');
                        return Json::Obj(fields);
                    }
                }
            }
            b'[' => {
                self.pos += 1;
                let mut items = Vec::new();
                self.ws();
                if self.bytes[self.pos] == b']' {
                    self.pos += 1;
                    return Json::Arr(items);
                }
                loop {
                    items.push(self.value());
                    self.ws();
                    if self.bytes[self.pos] == b',' {
                        self.pos += 1;
                    } else {
                        self.eat(b']');
                        return Json::Arr(items);
                    }
                }
            }
            b'"' => Json::Str(self.string()),
            b't' => {
                self.pos += 4;
                Json::Bool(true)
            }
            b'f' => {
                self.pos += 5;
                Json::Bool(false)
            }
            b'n' => {
                self.pos += 4;
                Json::Null
            }
            _ => {
                let start = self.pos;
                while self.pos < self.bytes.len()
                    && matches!(self.bytes[self.pos], b'0'..=b'9' | b'-' | b'+' | b'.' | b'e' | b'E')
                {
                    self.pos += 1;
                }
                let text = std::str::from_utf8(&self.bytes[start..self.pos]).unwrap();
                Json::Num(text.parse().unwrap_or_else(|_| panic!("bad number {text}")))
            }
        }
    }
    fn string(&mut self) -> String {
        self.eat(b'"');
        let mut out = String::new();
        while self.bytes[self.pos] != b'"' {
            let b = self.bytes[self.pos];
            if b == b'\\' {
                self.pos += 1;
                let e = self.bytes[self.pos];
                out.push(match e {
                    b'n' => '\n',
                    b't' => '\t',
                    other => other as char,
                });
            } else {
                out.push(b as char);
            }
            self.pos += 1;
        }
        self.pos += 1;
        out
    }
}

// ---------------------------------------------------------------------------
// Goldens
// ---------------------------------------------------------------------------

struct GoldenSystem {
    page: usize,
    measure_count: usize,
    first_measure: usize,
    /// (top, bottom) per staff, page-local units.
    staves: Vec<(f64, f64)>,
    barline_x: Vec<f64>,
}

struct GoldenNote {
    system: usize,
    onset: usize,
    slot: usize,
    x: f64,
    y: f64,
    staff_top: f64,
}

struct Golden {
    name: String,
    mode: String,
    system_count: usize,
    measure_count: usize,
    systems: Vec<GoldenSystem>,
    notes: Vec<GoldenNote>,
}

fn read_golden(layout_path: &Path) -> Golden {
    let file_name = layout_path.file_name().unwrap().to_str().unwrap();
    let stem = file_name.trim_end_matches(".layout.json");
    let (name, mode) = stem.rsplit_once('.').unwrap();
    let json = JsonReader::parse(&fs::read_to_string(layout_path).unwrap());
    assert!(
        (json.get("units").get("staff_space").num() - STAFF_SPACE).abs() < 1e-9,
        "{file_name}: unexpected staff space"
    );
    let systems = json
        .get("systems")
        .arr()
        .iter()
        .map(|s| GoldenSystem {
            page: s.get("page").num() as usize,
            measure_count: s.get("measure_count").num() as usize,
            first_measure: s.get("first_measure").num() as usize,
            staves: s
                .get("staves")
                .arr()
                .iter()
                .map(|st| (st.get("top").num(), st.get("bottom").num()))
                .collect(),
            barline_x: s.get("barline_x").arr().iter().map(Json::num).collect(),
        })
        .collect();

    let csv_path = layout_path.with_file_name(format!("{stem}.elements.csv"));
    let csv = fs::read_to_string(&csv_path).unwrap();
    let mut lines = csv.lines();
    let header: Vec<&str> = lines.next().unwrap().split(',').collect();
    let col = |name: &str| header.iter().position(|h| *h == name).unwrap();
    let (c_kind, c_system, c_onset, c_slot, c_x, c_y, c_top) = (
        col("kind"),
        col("system"),
        col("onset"),
        col("slot"),
        col("x"),
        col("y"),
        col("staff_top"),
    );
    let notes = lines
        .filter(|l| !l.is_empty())
        .map(|l| l.split(',').collect::<Vec<_>>())
        .filter(|f| f[c_kind] == "note")
        .map(|f| GoldenNote {
            system: f[c_system].parse().unwrap(),
            onset: f[c_onset].parse().unwrap(),
            slot: f[c_slot].parse().unwrap(),
            x: f[c_x].parse().unwrap(),
            y: f[c_y].parse().unwrap(),
            staff_top: f[c_top].parse().unwrap(),
        })
        .collect();

    Golden {
        name: name.to_string(),
        mode: mode.to_string(),
        system_count: json.get("system_count").num() as usize,
        measure_count: json.get("measure_count").num() as usize,
        systems,
        notes,
    }
}

fn harness_dir() -> Option<PathBuf> {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("..")
        .join("KeyInSight")
        .join("tools")
        .join("reference-harness");
    dir.join("goldens").is_dir().then_some(dir)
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

// ---------------------------------------------------------------------------
// Rust-side extraction
// ---------------------------------------------------------------------------

/// Staff tops per system, page-local: staff 0 from `SystemInfo`, the rest
/// from the clef glyphs (one per staff per system, in staff order).
fn rust_staff_tops(layout: &Layout, staves: usize) -> Vec<Vec<f64>> {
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
fn golden_on_lists(score: &Score) -> Vec<Vec<(String, usize)>> {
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
fn rust_noteheads(layout: &Layout) -> HashMap<&str, (f64, f64)> {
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
    let gated = !is_known_deviation(&golden.name);

    // Staff tops (page-local, page 1 only) and barlines.
    let tops = rust_staff_tops(layout, score_staves);
    for (i, (rust, gold)) in layout.systems.iter().zip(&golden.systems).enumerate() {
        if gold.page == 1 {
            for (s, (r_top, (g_top, _))) in tops[i].iter().zip(&gold.staves).enumerate() {
                board.staff_top.note(gated, (r_top - g_top).abs(), || {
                    format!("{tag} system {i} staff {s}: rust {} vs verovio {g_top}", r_top)
                });
            }
        }
        // Rust lists the opening barline first.
        for (m, (r_x, g_x)) in rust.barline_x[1..].iter().zip(&gold.barline_x).enumerate() {
            let r_x = r_x - PAGE_MARGIN;
            board.barline.note(gated, (r_x - g_x).abs(), || {
                format!("{tag} system {i} measure {m}: rust {r_x} vs verovio {g_x}")
            });
        }
    }

    // Notes, joined by (onset, slot) through the timemap.
    let heads = rust_noteheads(layout);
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
        board.note_x.note(gated, (x - note.x).abs(), || {
            format!("{tag} {id} (onset {} slot {}): x rust {x} vs verovio {}", note.onset, note.slot, note.x)
        });
        let (ry, gy) = (y - rust_staff_top, note.y - note.staff_top);
        board.note_y.note(gated, (ry - gy).abs(), || {
            format!("{tag} {id} (onset {} slot {}): y rust {ry} vs verovio {gy}", note.onset, note.slot)
        });
    }
}

#[test]
fn layout_matches_the_verovio_goldens() {
    let Some(harness) = harness_dir() else {
        eprintln!(
            "SKIP golden_metrics_tests: no reference harness goldens at ../KeyInSight/tools/reference-harness/goldens"
        );
        return;
    };
    let mut layouts: Vec<PathBuf> = fs::read_dir(harness.join("goldens"))
        .unwrap()
        .filter_map(|e| e.ok().map(|e| e.path()))
        .filter(|p| p.to_str().is_some_and(|s| s.ends_with(".layout.json")))
        .collect();
    layouts.sort();
    if layouts.is_empty() {
        eprintln!("SKIP golden_metrics_tests: the goldens directory is empty");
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
    eprintln!("  notes unmatched by (onset, slot): {}", board.notes_missing);
    for (name, why) in KNOWN_DEVIATIONS {
        eprintln!("  known deviation: {name} — {why}");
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
