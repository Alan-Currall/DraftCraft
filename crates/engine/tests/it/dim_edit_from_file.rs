//! Dimensions read from a DXF or DWG file (they carry their `*D` block, often override text such
//! as `\A1;<>`,) take every kind of value edit the same as new ones.

use draftcraft_engine::Session;
use draftcraft_engine::doc::{Dimension, EntityKind, Handle};
use draftcraft_engine::grips::GripMode;
use serde_json::json;

/// A session whose one dimension came back from a file of `format`, drawn from its block.
fn from_file(format: &str, text: &str) -> (Session, Handle) {
    let mut s = Session::new();
    let r = s.execute("dimlinear", &json!({ "p1": [0, 0], "p2": [100, 0], "at": [50, 20], "text": text })).unwrap();
    let h = Handle::parse_hex(r["handle"].as_str().unwrap()).unwrap();
    let d = draftcraft_io::read(&draftcraft_io::write(s.doc().unwrap(), format!("a.{format}")).unwrap(), format!("a.{format}")).unwrap();
    let mut r = Session::empty();
    r.open_drawing(d, "from file", None);
    let h = r.doc().unwrap().model.iter().find(|e| matches!(e.kind, EntityKind::Dimension(_))).map(|e| e.handle).unwrap_or(h);
    (r, h)
}

fn dim(s: &Session, h: Handle) -> Dimension {
    match s.doc().unwrap().entity(h).map(|e| e.kind.clone()) {
        Some(EntityKind::Dimension(d)) => d,
        other => panic!("not a dimension: {other:?}"),
    }
}

fn shown(s: &Session, h: Handle) -> String {
    draftcraft_render::dimension_in(s.doc().unwrap(), &dim(s, h)).value
}

const FORMATS: [&str; 2] = ["dxf", "dwg"];

#[test]
fn text_edits_take_effect_on_a_dimension_from_a_file() {
    for f in FORMATS {
        for text in ["", "<>", "\\A1;<> TYP", "ABC"] {
            let (mut s, h) = from_file(f, text);
            assert!(dim(&s, h).block.is_some(), "{f}: keeps its block");
            // TEXTEDIT (JSON form).
            s.execute("textedit", &json!({ "handle": h.hex(), "text": "NEW" })).unwrap();
            assert!(dim(&s, h).block.is_none(), "{f} {text:?}: redrawn");
            assert_eq!(shown(&s, h), "NEW", "{f} {text:?}");
            // TEXTEDIT typed at the prompt: pick the dimension on its line, then the text.
            let (mut s, h) = from_file(f, text);
            s.script("textedit 20,20\nPROMPTED\n").unwrap();
            assert_eq!(shown(&s, h), "PROMPTED", "{f} {text:?}: {}", s.prompt_text());
            // DIMEDIT New, Properties, DIMEDIT back to the measurement.
            let (mut s, h) = from_file(f, text);
            s.execute("dimedit", &json!({ "handles": [h.hex()], "mode": "new", "text": "X<>Y" })).unwrap();
            assert_eq!(shown(&s, h), "X100.0000Y", "{f} {text:?}");
            s.execute("properties.set", &json!({ "handles": [h.hex()], "textOverride": "PAL" })).unwrap();
            assert_eq!(shown(&s, h), "PAL", "{f} {text:?}");
            s.execute("dimedit", &json!({ "handles": [h.hex()], "mode": "new", "text": "<>" })).unwrap();
            assert_eq!(shown(&s, h), "100.0000", "{f} {text:?}");
        }
    }
}

#[test]
fn moving_a_definition_point_updates_the_value_of_a_dimension_from_a_file() {
    for f in FORMATS {
        let (mut s, h) = from_file(f, "");
        let before = s.grips_of(h).unwrap();
        assert!(before.len() >= 3, "{f}: grips are offered: {before:?}");
        s.grip_edit(h, 1, draftcraft_engine::geom::Vec2::new(150.0, 0.0), GripMode::Stretch).unwrap();
        assert!(dim(&s, h).block.is_none(), "{f}");
        assert_eq!(shown(&s, h), "150.0000", "{f}");
        // STRETCH with a window over the second point.
        let (mut s, h) = from_file(f, "");
        s.execute("stretch", &json!({ "window": [[90, -5], [110, 25]], "from": [100, 0], "to": [120, 0] })).unwrap();
        assert_eq!(shown(&s, h), "120.0000", "{f}: stretch");
        // SCALE changes the measurement of a dimension with no override.
        let (mut s, h) = from_file(f, "");
        s.execute("scale", &json!({ "handles": [h.hex()], "base": [0, 0], "factor": 2 })).unwrap();
        assert_eq!(shown(&s, h), "200.0000", "{f}: scale");
        // MOVE keeps the value.
        let (mut s, h) = from_file(f, "");
        s.execute("move", &json!({ "handles": [h.hex()], "from": [0, 0], "to": [10, 5] })).unwrap();
        assert_eq!(shown(&s, h), "100.0000", "{f}: move");
    }
}
