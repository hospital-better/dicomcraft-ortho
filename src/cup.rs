//! Cup measurements. Fit in physical coordinates when PixelSpacing is available.
use egui::{Color32, Pos2, Stroke, Vec2};
use serde::{Deserialize, Serialize};
use std::f64::consts::TAU;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum Kind {
    Circle,
    Ellipse,
}

impl Kind {
    pub fn min(self) -> usize {
        if self == Self::Circle {
            3
        } else {
            5
        }
    }
    pub fn name(self) -> &'static str {
        if self == Self::Circle {
            tr!("원", "Circle")
        } else {
            tr!("타원", "Ellipse")
        }
    }
}
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum Laterality {
    #[default]
    Unset,
    Rt,
    Lt,
}
impl Laterality {
    pub fn label(self) -> &'static str {
        match self {
            Self::Unset => tr!("미지정", "Unset"),
            Self::Rt => "Rt",
            Self::Lt => "Lt",
        }
    }
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct Cup {
    #[serde(default)]
    pub group: u64,
    #[serde(default)]
    pub side: Laterality,
    #[serde(default)]
    pub memo: String,
    pub kind: Kind,
    pub points: Vec<[f64; 2]>,
    pub(crate) spacing: Option<(f64, f64)>,
    pub(crate) center: [f64; 2],
    pub(crate) radii: [f64; 2],
    angle: f64,
    #[serde(default)]
    pub labels: bool,
    #[serde(default)]
    pub model: bool,
    #[serde(default)]
    pub acute_deg: Option<f64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub measured_on: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub measured_at: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub manual: Option<[[f64; 2]; 2]>,
    #[serde(default)]
    pub use_pair_angle: bool,
}

// Pivoted elimination of the small normalized least-squares system.
fn solve<const N: usize>(rows: impl Iterator<Item = ([f64; N], f64)>) -> Option<[f64; N]> {
    let mut m = [[0.; N]; N];
    let mut b = [0.; N];
    for (v, t) in rows {
        for i in 0..N {
            b[i] += v[i] * t;
            for j in 0..N {
                m[i][j] += v[i] * v[j];
            }
        }
    }
    for i in 0..N {
        let k = (i..N).max_by(|&j, &k| m[j][i].abs().total_cmp(&m[k][i].abs()))?;
        m.swap(i, k);
        b.swap(i, k);
        let pivot = m[i][i];
        if pivot.abs() < 1e-11 {
            return None;
        }
        for j in i..N {
            m[i][j] /= pivot
        }
        b[i] /= pivot;
        for j in 0..N {
            if j == i {
                continue;
            }
            let q = m[j][i];
            for k in i..N {
                m[j][k] -= q * m[i][k];
            }
            b[j] -= q * b[i];
        }
    }
    Some(b)
}

impl Cup {
    pub fn fit(kind: Kind, pts: &[Pos2], spacing: Option<(f64, f64)>) -> Option<Self> {
        if pts.len() < kind.min() {
            return None;
        }
        let spacing = spacing.filter(|&(y, x)| x > 0. && y > 0. && x.is_finite() && y.is_finite());
        let (sy, sx) = spacing.unwrap_or((1., 1.));
        let points: Vec<_> = pts.iter().map(|p| [p.x as f64 * sx, p.y as f64 * sy]).collect();
        let n = points.len() as f64;
        let mx = points.iter().map(|p| p[0]).sum::<f64>() / n;
        let my = points.iter().map(|p| p[1]).sum::<f64>() / n;
        let scale = points.iter().map(|[x, y]| (x - mx).hypot(y - my)).fold(0., f64::max);
        if scale < 1e-8 {
            return None;
        }
        let norm = points.iter().map(|[x, y]| ((x - mx) / scale, (y - my) / scale));
        let (cx, cy, a, b, angle) = match kind {
            Kind::Circle => {
                let [x, y, z] = solve(norm.map(|(x, y)| ([2. * x, 2. * y, 1.], x * x + y * y)))?;
                let r = (x * x + y * y + z).sqrt();
                (x, y, r, r, 0.)
            }
            Kind::Ellipse => {
                // x' Q x + 2 d' x = 1. Positive definite Q gives a bounded ellipse.
                let [xx, xy, yy, d, e] = solve(norm.map(|(x, y)| ([x * x, 2. * x * y, y * y, 2. * x, 2. * y], 1.)))?;
                let det = xx * yy - xy * xy;
                if det <= 0. || xx <= 0. {
                    return None;
                }
                let x = (xy * e - yy * d) / det;
                let y = (xy * d - xx * e) / det;
                let k = 1. - x * d - y * e;
                let hi = (xx + yy + (xx - yy).hypot(2. * xy)) / 2.;
                (x, y, (k / hi).sqrt(), (k * hi / det).sqrt(), (2. * xy).atan2(xx - yy) / 2.)
            }
        };
        if ![a, b].iter().all(|&r| r > 1e-5 && r < 1000.) {
            return None;
        }
        Some(Self {
            kind,
            points,
            spacing,
            center: [mx + cx * scale, my + cy * scale],
            radii: [a * scale, b * scale],
            angle,
            labels: false,
            model: false,
            acute_deg: (kind == Kind::Ellipse).then(|| a.min(b).atan2(a.max(b)).to_degrees()),
            measured_on: None,
            measured_at: None,
            manual: None,
            use_pair_angle: false,
            group: 0,
            side: Laterality::default(),
            memo: String::new(),
        })
    }

    pub fn pixel(&self, [x, y]: [f64; 2]) -> Pos2 {
        let (sy, sx) = self.spacing.unwrap_or((1., 1.));
        Pos2::new((x / sx) as f32, (y / sy) as f32)
    }
    pub fn marks(&self) -> Vec<Pos2> {
        self.points.iter().map(|p| self.pixel(*p)).collect()
    }
    pub fn mark_measured(&mut self) {
        let now = chrono::Local::now();
        self.measured_on = Some(now.date_naive().to_string());
        self.measured_at = Some(now.format("%Y%m%d-%H%M%S").to_string());
    }
    pub fn translate(&mut self, d: Vec2) {
        if d != Vec2::ZERO {
            self.mark_measured();
        }
        let (sy, sx) = self.spacing.unwrap_or((1., 1.));
        for p in self.points.iter_mut().chain(std::iter::once(&mut self.center)) {
            p[0] += d.x as f64 * sx;
            p[1] += d.y as f64 * sy;
        }
    }
    pub fn acute(&self) -> f64 {
        let [a, b] = self.radii;
        a.min(b).atan2(a.max(b)).to_degrees()
    }
    // The same physical basis drives the image overlay and the HIP crop.
    pub fn axes(&self) -> (f64, f64, [f64; 2], [f64; 2]) {
        let [a, b] = self.radii;
        let (s, c) = (self.angle + if a >= b { 0. } else { TAU / 4. }).sin_cos();
        (a.max(b), a.min(b), [c, s], [-s, c])
    }
    fn at(&self, t: f64) -> [f64; 2] {
        let (s, c) = self.angle.sin_cos();
        let (x, y) = (self.radii[0] * t.cos(), self.radii[1] * t.sin());
        [self.center[0] + x * c - y * s, self.center[1] + x * s + y * c]
    }
    pub fn outline(&self) -> Vec<Pos2> {
        (0..=256).map(|i| self.pixel(self.at(TAU * i as f64 / 256.))).collect()
    }
    fn length(&self, x: f64, cm: bool) -> String {
        if self.spacing.is_none() {
            format!("{x:.2} px")
        } else if cm {
            format!("{:.2} cm", x / 10.)
        } else {
            format!("{x:.2} mm")
        }
    }
    pub fn label(&self, cm: bool) -> String {
        let [a, b] = self.radii;
        if self.kind == Kind::Circle {
            trf!("원 지름 {}", "Diameter {}", self.length(2. * a, cm))
        } else {
            trf!(
                "타원 {} × {}",
                "Ellipse {} × {}",
                self.length(2. * a.max(b), cm),
                self.length(2. * a.min(b), cm)
            )
        }
    }
    pub fn color(&self) -> Color32 {
        match self.kind {
            Kind::Circle => Color32::from_rgb(63, 220, 255),
            Kind::Ellipse => Color32::from_rgb(255, 181, 55),
        }
    }

    // Substitute the ellipse parametrization in the circle equation.
    // Two half-angle charts keep both quartics on [-1,1], including t = pi.
    pub(crate) fn intersections(&self, circle: &Self) -> Option<Vec<[f64; 2]>> {
        if self.spacing != circle.spacing {
            return None;
        }
        let [a, b] = self.radii;
        let (s, c) = self.angle.sin_cos();
        let (dx, dy) = (self.center[0] - circle.center[0], self.center[1] - circle.center[1]);
        let k = dx * dx + dy * dy - circle.radii[0].powi(2);
        let u = 2. * a * (dx * c + dy * s);
        let v = 2. * b * (-dx * s + dy * c);
        let mut out: Vec<[f64; 2]> = vec![];
        for sign in [1., -1.] {
            let mut p = [
                k + a * a + sign * u,
                2. * sign * v,
                2. * k - 2. * a * a + 4. * b * b,
                2. * sign * v,
                k + a * a - sign * u,
            ];
            let m = p.iter().map(|v| v.abs()).fold(0., f64::max);
            if m < 1e-10 * a.max(b).powi(2) {
                return None;
            }
            for x in &mut p {
                *x /= m
            }
            for t in roots(&p) {
                let q = self.at(2. * t.atan() + if sign < 0. { TAU / 2. } else { 0. });
                if !out.iter().any(|r| (q[0] - r[0]).hypot(q[1] - r[1]) < 1e-6 * a.max(b)) {
                    out.push(q)
                }
            }
        }
        Some(out)
    }
}

// Derivative roots partition the polynomial into monotone intervals.
// Testing the endpoints also detects tangencies without a sign change.
fn roots(p: &[f64]) -> Vec<f64> {
    if p.len() <= 1 {
        return vec![];
    }
    let eval = |x: f64| p.iter().rev().fold(0., |y, c| x * y + c);
    let d: Vec<_> = p.iter().enumerate().skip(1).map(|(i, c)| i as f64 * c).collect();
    let mut cuts = vec![-1.];
    cuts.extend(roots(&d));
    cuts.push(1.);
    let mut out = vec![];
    for &x in &cuts {
        if eval(x).abs() < 1e-11 {
            out.push(x)
        }
    }
    for pair in cuts.windows(2) {
        let (mut l, mut r) = (pair[0], pair[1]);
        if eval(l) * eval(r) >= 0. || eval(l).abs() < 1e-11 || eval(r).abs() < 1e-11 {
            continue;
        }
        for _ in 0..55 {
            let m = (l + r) / 2.;
            if eval(l) * eval(m) <= 0. {
                r = m
            } else {
                l = m
            }
        }
        out.push((l + r) / 2.);
    }
    out.sort_by(f64::total_cmp);
    out.dedup_by(|a, b| (*a - *b).abs() < 1e-9);
    out
}

type Point = [f64; 2];
fn add([x, y]: Point, [u, v]: Point, t: f64) -> Point {
    [x + t * u, y + t * v]
}
fn sub([x, y]: Point, [u, v]: Point) -> Point {
    [x - u, y - v]
}
fn dot(a: Point, b: Point) -> f64 {
    a[0] * b[0] + a[1] * b[1]
}
fn dist(a: Point, b: Point) -> f64 {
    let d = sub(a, b);
    d[0].hypot(d[1])
}

impl Cup {
    /// The lower intersection in unrotated image coordinates, independent of
    /// point order, viewport rotation, flips and pixel aspect ratio.
    pub fn chord_tip(&self, [mut a, mut b]: [Point; 2]) -> Option<(Point, Point, Point, f64)> {
        if a[0] > b[0] || (a[0] == b[0] && a[1] > b[1]) {
            std::mem::swap(&mut a, &mut b);
        }
        let len = dist(a, b);
        if !len.is_finite() || len < self.radii[0].max(self.radii[1]) * 1e-5 {
            return None;
        }
        let axis = sub(b, a).map(|v| v / len);
        let normal = [-axis[1], axis[0]];
        let mid = add(a, axis, len / 2.);
        let cuts = self.cuts(mid, normal);
        let &[lo, hi] = cuts.as_slice() else { return None };
        if !(lo < 0. && hi > 0.) { return None; }
        let r = add(mid, normal, hi);
        let angle = hi.atan2(len / 2.).to_degrees();
        Some((a, b, r, angle))
    }
    pub fn pair_angle(&self, circle: &Cup) -> Option<f64> {
        self.chord_tip(self.manual.or_else(|| self.intersections(circle)?.try_into().ok())?).map(|t| t.3)
    }
    pub fn pick(&self, circle: &Cup, p: Pos2, screen: &dyn Fn(Pos2) -> Pos2) -> Point {
        let (sy, sx) = self.spacing.unwrap_or((1., 1.));
        let d = |q: Point| screen(self.pixel(q)).distance(screen(p));
        self.intersections(circle)
            .unwrap_or_default()
            .into_iter()
            .filter(|&q| d(q) <= 12.)
            .min_by(|&a, &b| d(a).total_cmp(&d(b)))
            .unwrap_or([p.x as f64 * sx, p.y as f64 * sy])
    }
    // Intersect a physical line with the unit circle in local ellipse coordinates.
    fn cuts(&self, origin: Point, dir: Point) -> Vec<f64> {
        let (s, c) = self.angle.sin_cos();
        let local = |[x, y]: Point| [(x * c + y * s) / self.radii[0], (y * c - x * s) / self.radii[1]];
        let o = local(sub(origin, self.center));
        let v = local(dir);
        let t = -dot(o, v) / dot(v, v);
        let nearest = add(o, v, t);
        let h = 1. - dot(nearest, nearest);
        if h < -1e-10 {
            return vec![];
        }
        let r = (h.max(0.) / dot(v, v)).sqrt();
        vec![t - r, t + r]
    }
}

pub(crate) struct Construction {
    pub(crate) segments: Vec<(Point, Point, Color32)>,
    pub(crate) nodes: Vec<Point>,
    eps: f64,
}
impl Construction {
    fn mark(&mut self, q: Point) {
        if !self.nodes.iter().any(|&p| dist(p, q) < self.eps) {
            self.nodes.push(q)
        }
    }
    pub(crate) fn new(circle: &Cup, ellipse: &Cup, [a, b]: [Point; 2]) -> Option<Self> {
        let length = dist(a, b);
        let radius = circle.radii[0].max(ellipse.radii[0]).max(ellipse.radii[1]);
        let eps = radius * 1e-5;
        if !length.is_finite() || length < eps {
            return None;
        }
        let axis = sub(b, a).map(|x| x / length);
        let normal = [-axis[1], axis[0]];
        let mid = add(a, axis, length / 2.);
        let mut g = Self {
            segments: vec![],
            nodes: vec![a, b, mid],
            eps,
        };
        let mut lo = 0_f64;
        let mut hi = length;
        let mut feet = vec![];
        for (center, color) in [
            (mid, Color32::WHITE),
            (circle.center, circle.color()),
            (ellipse.center, ellipse.color()),
        ] {
            let t = dot(sub(center, a), axis);
            let foot = add(a, axis, t);
            if feet.iter().any(|&(q, _)| dist(q, foot) < eps) {
                continue;
            }
            feet.push((foot, color));
            g.mark(foot);
            lo = lo.min(t);
            hi = hi.max(t);
        }
        g.segments
            .push((add(a, axis, lo), add(a, axis, hi), Color32::from_rgb(106, 255, 150)));
        for shape in [circle, ellipse] {
            for t in shape.cuts(a, axis) {
                if t >= lo - eps && t <= hi + eps {
                    g.mark(add(a, axis, t));
                }
            }
        }
        for (foot, color) in feet {
            let mut lower = 0_f64;
            let mut upper = 0_f64;
            for shape in [circle, ellipse] {
                for t in shape.cuts(foot, normal) {
                    g.mark(add(foot, normal, t));
                    lower = lower.min(t);
                    upper = upper.max(t);
                }
            }
            let pad = radius * 0.14;
            g.segments
                .push((add(foot, normal, lower - pad), add(foot, normal, upper + pad), color));
        }
        for q in ellipse.intersections(circle).unwrap_or_default() {
            g.mark(q)
        }
        Some(g)
    }
}

fn draw_labels(p: &egui::Painter, points: &[Pos2], free: impl Fn(Pos2) -> bool) {
    let mut occupied: Vec<egui::Rect> = vec![];
    for (i, &q) in points.iter().enumerate() {
        if !p.clip_rect().contains(q) {
            continue;
        }
        let label = ((b'a' + i as u8) as char).to_string();
        let mut at = q + Vec2::new(13., -13.);
        'place: for radius in [16., 28., 42., 56., 72.] {
            for j in 0..12 {
                let v = q + Vec2::angled((j as f32 - 1.) * std::f32::consts::TAU / 12.) * radius;
                let rect = egui::Rect::from_center_size(v, Vec2::splat(21.));
                if free(v)
                    && p.clip_rect().contains_rect(rect)
                    && !occupied.iter().any(|r| r.intersects(rect))
                    && !points.iter().any(|&pt| rect.expand(3.).contains(pt))
                {
                    at = v;
                    break 'place;
                }
            }
        }
        occupied.push(egui::Rect::from_center_size(at, Vec2::splat(20.)));
        let col = if i < 2 { Color32::from_rgb(106, 255, 150) } else { Color32::WHITE };
        p.line_segment([q, at], Stroke::new(1_f32, col));
        p.circle_filled(q, 4., Color32::BLACK);
        p.circle_filled(q, 2.8, col);
        p.circle_filled(at, 9.5, Color32::from_black_alpha(230));
        p.text(
            at - Vec2::new(0., 1.),
            egui::Align2::CENTER_CENTER,
            label,
            egui::FontId::proportional(16.),
            col,
        );
    }
}

pub fn guides(p: &egui::Painter, circle: &Cup, ellipse: &Cup, cm: bool, screen: &dyn Fn(Pos2) -> Pos2) -> String {
    let pt = |q| screen(ellipse.pixel(q));
    let col = Color32::from_rgb(106, 255, 150);
    if let Some(pair) = ellipse.manual.or_else(|| {
        if ellipse.labels {
            ellipse.intersections(circle)?.try_into().ok()
        } else {
            None
        }
    }) {
        let Some(g) = Construction::new(circle, ellipse, pair) else {
            return tr!("서로 다른 두 점을 선택하세요", "Select two different points").into();
        };
        for (a, b, color) in g.segments {
            p.line_segment([pt(a), pt(b)], Stroke::new(1.7_f32, color));
        }
        for shape in [circle, ellipse] {
            let q = pt(shape.center);
            for v in [Vec2::X, Vec2::Y] {
                p.line_segment([q - v * 6., q + v * 6.], Stroke::new(2_f32, shape.color()));
            }
        }
        if ellipse.labels {
            let tip = crate::cup_overlay::Tip::selected(Some(circle), ellipse, screen);
            draw_labels(
                p,
                &g.nodes.into_iter().map(pt).collect::<Vec<_>>(),
                tip.label_space(p.clip_rect(), egui::vec2(86., 32.), 13.),
            );
        }
        return trf!("a–b 거리 {}", "a–b distance {}", circle.length(dist(pair[0], pair[1]), cm));
    }
    let Some(v) = ellipse.intersections(circle) else {
        return tr!("Cup · 두 윤곽을 구분할 수 없습니다", "Cup · Indistinguishable outlines").into();
    };
    if v.len() != 2 {
        return trf!(
            "Cup · 교점 {}개  (교점 지정으로 두 점 선택)",
            "Cup · {} intersections. Select two.",
            v.len()
        );
    }
    let (a, b) = (v[0], v[1]);
    let (dx, dy) = (b[0] - a[0], b[1] - a[1]);
    let (x, y) = ((a[0] + b[0]) / 2., (a[1] + b[1]) / 2.);
    let [l, r, m] = [pt(a), pt(b), pt([x, y])];
    p.line_segment([l, r], Stroke::new(2.2_f32, col));
    let scale = circle.radii[0] * 1.3 / dx.hypot(dy);
    let (u, w) = (dy * scale, -dx * scale);
    p.line_segment([pt([x - u, y - w]), pt([x + u, y + w])], Stroke::new(1.8_f32, Color32::WHITE));
    for h in [l, r, m] {
        p.circle_filled(h, 4.6, Color32::BLACK);
        p.circle_filled(h, 3.3, if h == m { Color32::WHITE } else { col });
    }
    trf!("교점 간 거리 {}", "Intersection distance {}", circle.length(dx.hypot(dy), cm))
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{
        annot::{Shape, Store},
        library::ImgKey,
    };
    fn sample(kind: Kind, n: usize, x: f64, y: f64, a: f64, b: f64, angle: f64) -> Cup {
        let (s, c) = angle.sin_cos();
        let points: Vec<_> = (0..n)
            .map(|i| {
                let t = TAU * i as f64 / n as f64;
                Pos2::new(
                    (x + c * a * t.cos() - s * b * t.sin()) as f32,
                    (y + s * a * t.cos() + c * b * t.sin()) as f32,
                )
            })
            .collect();
        Cup::fit(kind, &points, Some((0.5, 0.5))).unwrap()
    }
    #[test]
    fn minimum_points_and_degeneracy() {
        let line: Vec<_> = (0..7).map(|i| Pos2::new(i as f32, 2.)).collect();
        assert!(Cup::fit(Kind::Circle, &line[..2], None).is_none());
        assert!(Cup::fit(Kind::Circle, &line, None).is_none());
        assert!(Cup::fit(Kind::Ellipse, &line, None).is_none());
        let e = sample(Kind::Ellipse, 5, 50., 60., 22., 9., 0.7);
        assert!(Cup::fit(Kind::Ellipse, &e.marks()[..4], None).is_none());
        assert!((e.radii[0] - 4.5).abs() < 1e-4 && (e.radii[1] - 11.).abs() < 1e-4);
        let c = sample(Kind::Circle, 3, 20., 10., 9., 9., 0.);
        assert!((c.radii[0] - 4.5).abs() < 1e-4);
        let c = Cup::fit(
            Kind::Circle,
            &[Pos2::new(10., 0.), Pos2::new(0., 5.), Pos2::new(-10., 0.)],
            Some((2., 1.)),
        )
        .unwrap();
        assert!((c.radii[0] - 10.).abs() < 1e-6);
    }
    #[test]
    fn chord_tip_is_order_independent_and_uses_lower_rim() {
        let e = sample(Kind::Ellipse, 12, 0., 0., 20., 10., 0.); // 0.5 mm/px
        let [a, b] = [[-8., 1.], [8., 1.]];
        let angle = e.chord_tip([a, b]).unwrap().3;
        assert!((angle - 4_f64.atan2(8.).to_degrees()).abs() < 1e-4);
        assert_eq!(angle, e.chord_tip([b, a]).unwrap().3);
        assert!(e.chord_tip([a, a]).is_none());
        assert!(e.chord_tip([[20., 0.], [24., 0.]]).is_none());
        assert!((e.chord_tip([[-10., 0.], [10., 0.]]).unwrap().3 - e.acute()).abs() < 1e-4);
    }
    #[test]
    fn count_crossings_tangencies_and_coincidence() {
        let c = sample(Kind::Circle, 4, 0., 0., 10., 10., 0.);
        let mut e = c.clone();
        e.kind = Kind::Ellipse;
        assert!(e.intersections(&c).is_none());
        e.radii = [7., 3.];
        assert_eq!(e.intersections(&c).unwrap().len(), 4);
        e.center = [12., 0.];
        assert_eq!(e.intersections(&c).unwrap().len(), 1);
        e.center = [13., 0.];
        assert_eq!(e.intersections(&c).unwrap().len(), 0);
        e.center = [5., 0.];
        let pts = e.intersections(&c).unwrap();
        assert_eq!(pts.len(), 2);
        for [x, y] in pts {
            assert!((x.hypot(y) - 5.).abs() < 1e-6);
        }
    }
    #[test]
    fn perpendiculars_cover_centers_and_coincident_feet_share_a_label() {
        let c = sample(Kind::Circle, 6, 52., 60., 32., 32., 0.);
        let e = sample(Kind::Ellipse, 8, 78., 64., 32., 17., 0.4);
        let v = e.intersections(&c).unwrap();
        let pair = [v[1], v[0]];
        let screen = |p: Pos2| p * 4.;
        assert_eq!(e.pick(&c, e.pixel(pair[0]) + Vec2::X, &screen), pair[0]);
        let g = Construction::new(&c, &e, pair).unwrap();
        assert_eq!(&g.nodes[..2], &pair);
        assert_eq!(g.segments.len(), 3);
        let axis = sub(pair[1], pair[0]);
        for &(u, v, _) in &g.segments[1..] {
            assert!(dot(axis, sub(u, v)).abs() < 1e-7);
        }
        for center in [c.center, e.center] {
            assert!(g.segments[1..].iter().any(|&(u, _, _)| dot(axis, sub(center, u)).abs() < 1e-6));
        }
        for (i, &q) in g.nodes.iter().enumerate() {
            assert!(g.nodes[..i].iter().all(|&r| dist(q, r) >= g.eps));
        }
        assert!(Construction::new(&c, &e, [pair[0], pair[0]]).is_none());
        let custom = Construction::new(&c, &e, [[25., 20.], [35., 26.]]).unwrap();
        assert_eq!(custom.segments.len(), 4);
    }

    #[test]
    fn pair_is_local_to_one_frame() {
        let mut store = Store::default();
        let file = ImgKey::File("sample.dcm".into());
        let k = (file.clone(), 3);
        store.put_cup(k.clone(), sample(Kind::Circle, 3, 52., 64., 32., 32., 0.));
        store.put_cup(k.clone(), sample(Kind::Circle, 7, 52., 64., 32., 32., 0.));
        store.put_cup(k.clone(), sample(Kind::Ellipse, 8, 78., 64., 32., 17., 0.4));
        let (c, e) = store.pair(&k, 0).unwrap();
        let v = e.intersections(c).unwrap();
        let mut edited = e.clone();
        edited.manual = Some([v[1], v[0]]);
        store.put_cup(k.clone(), edited);
        assert_eq!(store.duplicate_selected(&[(file.clone(), 1)]), 0);
        let restored = &store;
        for i in 0..6 {
            assert_eq!(restored.list(&(file.clone(), i)).len(), if i == 3 { 2 } else { 0 });
        }
        let [a, b] = restored.list(&k) else { panic!() };
        let (Shape::Cup(c), Shape::Cup(e)) = (&a.shape, &b.shape) else {
            panic!()
        };
        assert_eq!(c.points.len(), 7);
        assert_eq!(e.intersections(c).unwrap().len(), 2);
        assert_eq!(e.manual, Some([v[1], v[0]]));
        store.begin_move();
        store.move_selected(Vec2::X);
        assert!(store.pair(&k, 0).unwrap().1.manual.is_none());
        assert!(store.undo());
        assert!(store.pair(&k, 0).unwrap().1.manual.is_some());
        assert!(store.undo());
        assert!(store.pair(&k, 0).unwrap().1.manual.is_none());
        assert!(store.undo());
        assert_eq!(store.list(&k).len(), 1);
    }
}
