use std::f64::consts::FRAC_PI_2;

use draftcraft_doc::{
    AnnoContext, AnnoContextData, AnnoScale, Common, DimKind, DimMarks, Dimension, Entity, EntityKind, Handle, anno_scaled,
};
use draftcraft_geom::Vec3;
use serde_json::{Map, json};

#[test]
fn dimension_anno_scaled_uses_view_and_selects_matching_context() {
    let mut overrides = Map::new();
    overrides.insert("scale".into(), json!(0.0));
    let dm = Dimension {
        kind: DimKind::Linear { rotation: 0.0 },
        defpt: Vec3::new(0.0, 50.0, 0.0),
        p13: Vec3::new(0.0, 0.0, 0.0),
        p14: Vec3::new(100.0, 0.0, 0.0),
        p15: Vec3::ZERO,
        p16: Vec3::ZERO,
        text_mid: Vec3::new(50.0, 50.0, 0.0),
        insertion_point: Vec3::ZERO,
        user_text_pos: false,
        text: String::new(),
        style: "Standard".into(),
        measurement: 100.0,
        text_rotation: 0.0,
        block: Some("*D1".into()),
        overrides,
        assoc: Vec::new(),
        marks: DimMarks::default(),
    };
    let mut ctx50_ov = Map::new();
    ctx50_ov.insert("forceLineInside".into(), json!(true));
    let e = Entity {
        handle: Handle(1),
        common: Common {
            anno_scales: vec![AnnoScale::new("1:20", 1.0, 20.0), AnnoScale::new("1:50", 1.0, 50.0)],
            anno_authored: Some(100.0),
            anno_contexts: vec![
                AnnoContext {
                    scale: "1:20".into(),
                    factor: Some(20.0),
                    is_default: true,
                    data: AnnoContextData::Dimension {
                        defpt: Some(Vec3::new(0.0, 50.0, 0.0)),
                        p13: None,
                        p14: None,
                        p15: None,
                        text_mid: Vec3::new(50.0, 50.0, 0.0),
                        user_text_pos: false,
                        text_rotation: 0.0,
                        block: Some("*D1".into()),
                        overrides: Map::new(),
                    },
                },
                AnnoContext {
                    scale: "1:50".into(),
                    factor: Some(50.0),
                    is_default: false,
                    data: AnnoContextData::Dimension {
                        defpt: Some(Vec3::new(0.0, 75.0, 0.0)),
                        p13: None,
                        p14: None,
                        p15: None,
                        text_mid: Vec3::new(120.0, 75.0, 0.0),
                        user_text_pos: true,
                        text_rotation: FRAC_PI_2,
                        block: Some("*D2".into()),
                        overrides: ctx50_ov,
                    },
                },
            ],
            ..Common::default()
        },
        kind: EntityKind::Dimension(dm),
    };

    let s20 = anno_scaled(&e, 20.0);
    let EntityKind::Dimension(d20) = &s20.kind else { panic!("expected Dimension") };
    assert_eq!(d20.block.as_deref(), Some("*D1"));
    assert_eq!(d20.overrides.get("scale").and_then(|v| v.as_f64()), Some(20.0));
    assert_eq!(d20.text_rotation, 0.0);

    let s50 = anno_scaled(&e, 50.0);
    let EntityKind::Dimension(d50) = &s50.kind else { panic!("expected Dimension") };
    assert_eq!(d50.block.as_deref(), Some("*D2"));
    assert_eq!(d50.overrides.get("scale").and_then(|v| v.as_f64()), Some(50.0));
    assert_eq!(d50.overrides.get("forceLineInside").and_then(|v| v.as_bool()), Some(true));
    assert_eq!(d50.defpt, Vec3::new(0.0, 75.0, 0.0));
    assert_eq!(d50.text_mid, Vec3::new(120.0, 75.0, 0.0));
    assert!(d50.user_text_pos);
    assert!((d50.text_rotation - FRAC_PI_2).abs() < 1e-12);

    // Unsupported scale has no stored context: clears `*D` block and uses `view = 200.0` (not `200 / 100`).
    let s200 = anno_scaled(&e, 200.0);
    let EntityKind::Dimension(d200) = &s200.kind else { panic!("expected Dimension") };
    assert_eq!(d200.block, None);
    assert_eq!(d200.overrides.get("scale").and_then(|v| v.as_f64()), Some(200.0));
}
