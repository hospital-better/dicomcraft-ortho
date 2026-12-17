//! Serialization of annotation geometry and tags inside HIP archives.
use egui::{Pos2, Vec2};
use serde::{Deserialize, Serialize};

use crate::annot::{Ap, Mask, RoiTag, Role, Shape, Side};
#[derive(Serialize, Deserialize, Clone)]
pub(crate) enum SShape {
    Line([f32; 4]),
    Angle([f32; 6]),
    Rect([f32; 4]),
    Ellipse([f32; 4]),
    Arrow([f32; 4]),
    Text([f32; 2], String),
    Point([f32; 2]),
    Poly(Vec<[f32; 2]>),
    /// `runs`: lengths of alternating runs of unset / set pixels, row by row, starting with unset
    Mask {
        x0: i32,
        y0: i32,
        w: u32,
        h: u32,
        off: [f32; 2],
        runs: Vec<u32>,
    },
    /// Cobb angle: two lines (appended last, so older files read as before)
    Cobb([f32; 8]),
    Cup(crate::cup::Cup),
}

#[derive(Serialize, Deserialize, Clone)]
pub(crate) struct STag {
    role: u8,
    level: Option<u8>,
    side: Option<u8>,
    ap: Option<u8>,
    auto: bool,
}

const ROLES: [Role; 10] = [
    Role::General,
    Role::Vertebra,
    Role::Muscle,
    Role::Level,
    Role::Reference,
    Role::Hematoma,
    Role::FemoralHead,
    Role::Endplate,
    Role::Skull,
    Role::Bone,
];
const SIDES: [Side; 3] = [Side::Rt, Side::Lt, Side::Mid];
const APS: [Ap; 2] = [Ap::Anterior, Ap::Posterior];

fn p2(p: Pos2) -> [f32; 2] {
    [p.x, p.y]
}
fn p4(a: Pos2, b: Pos2) -> [f32; 4] {
    [a.x, a.y, b.x, b.y]
}
fn pt(v: &[f32], i: usize) -> Pos2 {
    Pos2::new(v[i], v[i + 1])
}

pub(crate) fn to_s(shape: &Shape) -> SShape {
    match shape {
        Shape::Cup(c) => SShape::Cup(c.clone()),
        Shape::Line(a, b) => SShape::Line(p4(*a, *b)),
        Shape::Angle(a, b, c) => SShape::Angle([a.x, a.y, b.x, b.y, c.x, c.y]),
        Shape::Rect(a, b) => SShape::Rect(p4(*a, *b)),
        Shape::Ellipse(a, b) => SShape::Ellipse(p4(*a, *b)),
        Shape::Arrow(a, b) => SShape::Arrow(p4(*a, *b)),
        Shape::Cobb(a, b, c, d) => SShape::Cobb([a.x, a.y, b.x, b.y, c.x, c.y, d.x, d.y]),
        Shape::Text(a, t) => SShape::Text(p2(*a), t.clone()),
        Shape::Point(a) => SShape::Point(p2(*a)),
        Shape::Poly(v) => SShape::Poly(v.iter().map(|p| p2(*p)).collect()),
        Shape::Mask(m) => {
            let mut runs = Vec::new();
            let (mut cur, mut len) = (false, 0u32);
            for b in &m.bits {
                if *b == cur {
                    len += 1;
                } else {
                    runs.push(len);
                    cur = *b;
                    len = 1;
                }
            }
            runs.push(len);
            SShape::Mask {
                x0: m.x0,
                y0: m.y0,
                w: m.w,
                h: m.h,
                off: [m.off.x, m.off.y],
                runs,
            }
        }
    }
}

pub(crate) fn from_s(s: SShape) -> Option<Shape> {
    Some(match s {
        SShape::Cup(c) => Shape::Cup(c),
        SShape::Line(v) => Shape::Line(pt(&v, 0), pt(&v, 2)),
        SShape::Angle(v) => Shape::Angle(pt(&v, 0), pt(&v, 2), pt(&v, 4)),
        SShape::Rect(v) => Shape::Rect(pt(&v, 0), pt(&v, 2)),
        SShape::Ellipse(v) => Shape::Ellipse(pt(&v, 0), pt(&v, 2)),
        SShape::Arrow(v) => Shape::Arrow(pt(&v, 0), pt(&v, 2)),
        SShape::Cobb(v) => Shape::Cobb(pt(&v, 0), pt(&v, 2), pt(&v, 4), pt(&v, 6)),
        SShape::Text(a, t) => Shape::Text(Pos2::new(a[0], a[1]), t),
        SShape::Point(a) => Shape::Point(Pos2::new(a[0], a[1])),
        SShape::Poly(v) => Shape::Poly(v.iter().map(|a| Pos2::new(a[0], a[1])).collect()),
        SShape::Mask { x0, y0, w, h, off, runs } => {
            let n = (w as usize).checked_mul(h as usize)?;
            // refuse a damaged file rather than build a wrong or huge mask
            if n > 64_000_000 || runs.iter().map(|r| *r as usize).sum::<usize>() != n {
                return None;
            }
            let mut bits = Vec::with_capacity(n);
            let mut cur = false;
            for r in runs {
                bits.extend(std::iter::repeat(cur).take(r as usize));
                cur = !cur;
            }
            Shape::Mask(Mask {
                x0,
                y0,
                w,
                h,
                bits,
                off: Vec2::new(off[0], off[1]),
            })
        }
    })
}

pub(crate) fn tag_to_s(t: &RoiTag) -> STag {
    STag {
        role: ROLES.iter().position(|r| *r == t.role).unwrap_or(0) as u8,
        level: t.level,
        side: t.side.and_then(|s| SIDES.iter().position(|x| *x == s)).map(|i| i as u8),
        ap: t.ap.and_then(|s| APS.iter().position(|x| *x == s)).map(|i| i as u8),
        auto: t.auto,
    }
}

pub(crate) fn tag_from_s(t: &STag) -> RoiTag {
    RoiTag {
        role: ROLES.get(t.role as usize).copied().unwrap_or_default(),
        level: t.level.filter(|l| (*l as usize) < crate::annot::LEVELS.len()),
        side: t.side.and_then(|i| SIDES.get(i as usize).copied()),
        ap: t.ap.and_then(|i| APS.get(i as usize).copied()),
        auto: t.auto,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        annot::{AKey, Store},
        library::ImgKey,
    };
    use std::path::PathBuf;

    #[test]
    fn hip_annotation_json_preserves_shapes_and_tags() {
        let mut store = Store::default();
        let k1: AKey = (ImgKey::File(PathBuf::from("C:/study/a.dcm")), 0);
        let k2: AKey = (ImgKey::File(PathBuf::from("C:/study/b.dcm")), 3);
        store.add(k1.clone(), Shape::Line(Pos2::new(1.0, 2.0), Pos2::new(30.0, 4.5)));
        store.add_tagged(
            k1.clone(),
            Shape::Poly(vec![Pos2::new(0.0, 0.0), Pos2::new(9.0, 0.0), Pos2::new(9.0, 9.0)]),
            RoiTag {
                role: Role::Muscle,
                side: Some(Side::Lt),
                ap: Some(Ap::Posterior),
                ..Default::default()
            },
        );
        // a rectangle with a bite erased: stored as a pixel mask
        store.add_tagged(
            k2.clone(),
            Shape::Rect(Pos2::new(0.0, 0.0), Pos2::new(10.0, 10.0)),
            RoiTag {
                role: Role::Vertebra,
                level: Some(4),
                auto: true,
                ..Default::default()
            },
        );
        store.erase(&k2, Pos2::new(5.0, 5.0), 2.0, 2.0, (32, 32), None);
        store.add(k2.clone(), Shape::Text(Pos2::new(3.0, 3.0), "메모 \"L4\"".into()));
        let mut restored = Store::default();
        for k in [&k1, &k2] {
            let items = store
                .list(k)
                .iter()
                .map(|a| {
                    let data = serde_json::to_vec(&(to_s(&a.shape), tag_to_s(&a.tag))).unwrap();
                    let (shape, tag): (SShape, STag) = serde_json::from_slice(&data).unwrap();
                    (from_s(shape).unwrap(), tag_from_s(&tag))
                })
                .collect();
            restored.import(k.clone(), items);
        }
        assert_eq!(restored.list(&k1).len(), 2);
        assert_eq!(restored.list(&k1)[1].tag.side, Some(Side::Lt));
        assert_eq!(restored.list(&k1)[1].tag.role, Role::Muscle);
        let (orig, got) = (&store.list(&k2)[0], &restored.list(&k2)[0]);
        assert!(got.tag.auto && got.tag.level == Some(4) && got.tag.role == Role::Vertebra);
        match (&orig.shape, &got.shape) {
            (Shape::Mask(a), Shape::Mask(b)) => assert_eq!(a, b),
            _ => panic!("mask expected"),
        }
        assert!(matches!(&restored.list(&k2)[1].shape, Shape::Text(_, t) if t == "메모 \"L4\""));
    }
}
