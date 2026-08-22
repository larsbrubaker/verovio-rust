//! The reference harness goldens: a minimal JSON reader for
//! `<name>.<mode>.layout.json` and the CSV rows of
//! `<name>.<mode>.elements.csv`, as `golden_metrics_tests.rs` compares
//! them (see the harness README for the schema).

use std::fs;
use std::path::Path;

/// One staff space in golden units (`layout.json` `units.staff_space`).
pub const STAFF_SPACE: f64 = 180.0;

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

pub struct GoldenSystem {
    pub page: usize,
    pub measure_count: usize,
    pub first_measure: usize,
    /// (top, bottom) per staff, page-local units.
    pub staves: Vec<(f64, f64)>,
    pub barline_x: Vec<f64>,
}

pub struct GoldenNote {
    pub system: usize,
    pub onset: usize,
    pub slot: usize,
    pub x: f64,
    pub y: f64,
    pub staff_top: f64,
    /// Stem line: x, y at the notehead, y at the tip (a chord's notes
    /// share the chord's stem).
    pub stem: Option<(f64, f64, f64)>,
    /// Drawn accidental origin x.
    pub accid_x: Option<f64>,
    /// First augmentation dot centre.
    pub dot: Option<(f64, f64)>,
    /// Flag glyph code point.
    pub flag: Option<u32>,
}

/// A tie (or the second half of one split at a system break): endpoints
/// of the curve's spine, page-local.
pub struct GoldenTie {
    pub id: String,
    pub span: bool,
    pub system: usize,
    /// Start measure; −1 for a spanning half (drawn at system level).
    pub measure: i64,
    pub x1: f64,
    pub y1: f64,
    pub x2: f64,
    pub y2: f64,
}

pub struct Golden {
    pub name: String,
    pub mode: String,
    pub system_count: usize,
    pub measure_count: usize,
    pub systems: Vec<GoldenSystem>,
    pub notes: Vec<GoldenNote>,
    pub ties: Vec<GoldenTie>,
}

pub fn read_golden(layout_path: &Path) -> Golden {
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
    let (c_kind, c_id, c_system, c_measure, c_onset, c_slot, c_x, c_y, c_top) = (
        col("kind"),
        col("id"),
        col("system"),
        col("measure"),
        col("onset"),
        col("slot"),
        col("x"),
        col("y"),
        col("staff_top"),
    );
    let (c_stem_x, c_stem_y1, c_stem_y2, c_accid_x, c_dot_x, c_dot_y, c_x2, c_y2, c_flag) = (
        col("stem_x"),
        col("stem_y1"),
        col("stem_y2"),
        col("accid_x"),
        col("dot_x"),
        col("dot_y"),
        col("x2"),
        col("y2"),
        col("flag"),
    );
    let num = |f: &str| -> Option<f64> { (!f.is_empty()).then(|| f.parse().unwrap()) };
    let rows: Vec<Vec<&str>> = lines
        .filter(|l| !l.is_empty())
        .map(|l| l.split(',').collect::<Vec<_>>())
        .collect();
    let notes = rows
        .iter()
        .filter(|f| f[c_kind] == "note")
        .map(|f| GoldenNote {
            system: f[c_system].parse().unwrap(),
            onset: f[c_onset].parse().unwrap(),
            slot: f[c_slot].parse().unwrap(),
            x: f[c_x].parse().unwrap(),
            y: f[c_y].parse().unwrap(),
            staff_top: f[c_top].parse().unwrap(),
            stem: num(f[c_stem_x]).map(|x| (x, num(f[c_stem_y1]).unwrap(), num(f[c_stem_y2]).unwrap())),
            accid_x: num(f[c_accid_x]),
            dot: num(f[c_dot_x]).map(|x| (x, num(f[c_dot_y]).unwrap())),
            flag: (!f[c_flag].is_empty()).then(|| u32::from_str_radix(f[c_flag], 16).unwrap()),
        })
        .collect();
    let ties = rows
        .iter()
        .filter(|f| f[c_kind] == "tie" || f[c_kind] == "tie-span")
        .map(|f| GoldenTie {
            id: f[c_id].to_string(),
            span: f[c_kind] == "tie-span",
            system: f[c_system].parse().unwrap(),
            measure: f[c_measure].parse().unwrap(),
            x1: f[c_x].parse().unwrap(),
            y1: f[c_y].parse().unwrap(),
            x2: f[c_x2].parse().unwrap(),
            y2: f[c_y2].parse().unwrap(),
        })
        .collect();

    Golden {
        name: name.to_string(),
        mode: mode.to_string(),
        system_count: json.get("system_count").num() as usize,
        measure_count: json.get("measure_count").num() as usize,
        systems,
        notes,
        ties,
    }
}
