//! Project in calibrated image coordinates before applying the viewport transform.
use crate::cup::Cup;
use egui::{pos2, vec2, Color32, Painter, Pos2, Rect, Stroke, Vec2};
use image::{Rgb, RgbImage};

const GOLD: Color32 = Color32::from_rgb(255, 227, 72);
const INK: Color32 = Color32::from_rgb(16, 24, 36);
fn basis(e: &Cup, project: &dyn Fn(Pos2) -> Pos2) -> (Pos2, Vec2, Vec2, f32) {
    let (l, m, u, v) = e.axes();
    let center = project(e.pixel(e.center));
    let axis = |[x, y]: [f64; 2]| project(e.pixel([e.center[0] + l * x, e.center[1] + l * y])) - center;
    (center, axis(u), axis(v), (m / l) as f32)
}
pub struct Tip {
    vertex: Pos2,
    opposite: Pos2,
    minor: Pos2,
    pub(crate) deg: f32,
    normal: Vec2,
}
impl Tip {
    pub fn selected(circle: Option<&Cup>, e: &Cup, project: &dyn Fn(Pos2) -> Pos2) -> Self {
        if e.use_pair_angle || e.manual.is_some() {
            if let Some((a, b, r, deg)) = circle.and_then(|c| crate::hip::pair(c, e)).and_then(|ab| e.chord_tip(ab)) {
                let vertex = project(e.pixel(a));
                let opposite = project(e.pixel(b));
                let minor = project(e.pixel(r));
                return Self {
                    vertex, opposite, minor, deg: deg as f32,
                    normal: (minor - vertex.lerp(opposite, 0.5)).normalized(),
                };
            }
        }
        Self::new(e, project)
    }
    pub fn new(e: &Cup, project: &dyn Fn(Pos2) -> Pos2) -> Self {
        let (o, mut u, mut v, k) = basis(e, project);
        let (_, _, a, b) = e.axes();
        // Pick the left major endpoint and lower minor endpoint in the original image.
        if a[0] < 0. {
            u = -u;
        }
        if b[1] < 0. {
            v = -v;
        }
        Self {
            vertex: o - u,
            opposite: o + u,
            minor: o + v * k,
            deg: e.acute() as f32,
            normal: v.normalized(),
        }
    }
    fn arc(&self) -> Vec<Pos2> {
        let dir = (self.opposite - self.vertex).normalized();
        let radius = self.vertex.distance(self.minor) * 0.57;
        (0..=36)
            .map(|i| {
                let (s, c) = (self.deg.to_radians() * i as f32 / 36.).sin_cos();
                self.vertex + (dir * c + self.normal * s) * radius
            })
            .collect()
    }
    fn badge(&self, mid: Pos2, clip: Rect, size: Vec2) -> Rect {
        let axis = (self.opposite - self.vertex).normalized();
        let len = self.vertex.distance(self.minor);
        let gap = (len * 0.37).max(size.y * 1.65);
        let half = size * 0.5 + Vec2::splat(5.);
        let bounds = Rect::from_center_size(clip.center(), (clip.size() - half * 2.).max(Vec2::ZERO));
        let best = [
            -self.normal - axis * 0.65,
            self.normal - axis * 0.65,
            -self.normal,
            self.normal,
            -axis,
            axis,
        ]
        .into_iter()
        .map(|n| {
            let goal = mid + n * gap;
            let c = bounds.clamp(goal);
            let rect = Rect::from_center_size(c, size);
            let score = goal.distance(c)
                + [self.vertex, self.minor, self.opposite, mid]
                    .iter()
                    .map(|&q| (size.y * 0.6 - rect.distance_to_pos(q)).max(0.) * 4.)
                    .sum::<f32>();
            (rect, score)
        })
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .unwrap();
        best.0
    }
    pub fn label_space(&self, clip: Rect, size: Vec2, pad: f32) -> impl Fn(Pos2) -> bool {
        let arc = self.arc();
        let mid = arc[18];
        let badge = self.badge(mid, clip, size);
        let segments = [(self.vertex, self.opposite), (self.vertex, self.minor), (mid, badge.clamp(mid))];
        move |p| {
            badge.distance_to_pos(p) > pad
                && arc.iter().all(|a| a.distance(p) > pad)
                && segments.iter().all(|&(a, b)| {
                    let v = b - a;
                    let t = ((p - a).dot(v) / v.length_sq().max(0.00001)).clamp(0., 1.);
                    p.distance(a + v * t) > pad
                })
        }
    }
    pub fn paint(&self, p: &Painter) {
        if self.vertex.distance(self.minor) < 2. {
            return;
        }
        let arc = self.arc();
        let mid = arc[18];
        let label = format!("{:.2}°", self.deg);
        let font = egui::FontId::proportional(20.);
        let g = p.layout_no_wrap(label, font, GOLD);
        let badge = self.badge(mid, p.clip_rect(), vec2(86., 32.));
        let mut fan = egui::Mesh::default();
        fan.colored_vertex(self.vertex, Color32::from_rgba_unmultiplied(255, 201, 14, 64));
        for (i, &q) in arc.iter().enumerate() {
            fan.colored_vertex(q, Color32::from_rgba_unmultiplied(255, 201, 14, 64));
            if i > 0 {
                fan.add_triangle(0, i as u32, i as u32 + 1);
            }
        }
        p.add(fan);
        for (color, w) in [(INK, 4.0_f32), (GOLD, 1.8)] {
            for q in [self.opposite, self.minor] {
                p.line_segment([self.vertex, q], Stroke::new(w, color));
            }
            p.line_segment([mid, badge.clamp(mid)], Stroke::new(w * 0.75, color));
            p.add(egui::Shape::line(arc.clone(), Stroke::new(w + 1.7, color)));
        }
        for q in [self.vertex, self.minor, self.opposite] {
            p.circle(q, 3.8, GOLD, Stroke::new(1.5_f32, INK));
        }
        p.rect(badge, 6., INK, Stroke::new(1.4_f32, GOLD));
        p.galley(badge.center() - g.size() * 0.5, g, GOLD);
    }
    pub fn raster(&self, out: &mut RgbImage, h: u32) -> Pos2 {
        let arc = self.arc();
        let mid = arc[18];
        let badge = self.badge(
            mid,
            Rect::from_min_max(pos2(0., 0.), pos2(out.width() as f32, h as f32 + 120.)),
            vec2(492., 168.),
        );
        for (color, w) in [(INK, 12), (GOLD, 6)] {
            let mut line = |a: Pos2, b: Pos2, r: i32| {
                let n = (a.distance(b).ceil() as usize).clamp(1, 4096);
                for i in 0..=n {
                    let pt = a.lerp(b, i as f32 / n as f32);
                    for y in -r..=r {
                        for x in -r..=r {
                            if x * x + y * y <= r * r {
                                if let Some(px) = out
                                    .get_pixel_mut_checked((pt.x + x as f32).round() as i32 as u32, (pt.y + y as f32).round() as i32 as u32)
                                {
                                    *px = Rgb([color.r(), color.g(), color.b()]);
                                }
                            }
                        }
                    }
                }
            };
            for q in [self.opposite, self.minor] {
                line(self.vertex, q, w);
            }
            line(mid, badge.clamp(mid), w);
            for seg in arc.windows(2) {
                line(seg[0], seg[1], w + 6);
            }
            for q in [self.vertex, self.minor, self.opposite] {
                line(q, q, w * 2);
            }
        }
        for y in badge.top() as u32..badge.bottom() as u32 {
            for x in badge.left() as u32..badge.right() as u32 {
                let col = if badge.shrink(9.).contains(pos2(x as f32, y as f32)) {
                    INK
                } else {
                    GOLD
                };
                if let Some(px) = out.get_pixel_mut_checked(x, y) {
                    *px = Rgb([col.r(), col.g(), col.b()]);
                }
            }
        }
        badge.center()
    }
}

// Orthographic ray/sphere intersections in the plane of the fitted rim.
// Depth sign is an illustration convention, not reconstructed patient anatomy.
pub struct Shell {
    o: Pos2,
    u: Vec2,
    v: Vec2,
    k: f32,
}
const N: usize = 512;
type Cache = std::collections::VecDeque<(u32, egui::TextureHandle)>;
impl Shell {
    pub fn new(c: &Cup, e: &Cup, project: &dyn Fn(Pos2) -> Pos2) -> Self {
        let (o, u, mut v, k) = basis(e, project);
        let [x, y] = e.axes().3;
        if (c.center[0] - e.center[0]) * x + (c.center[1] - e.center[1]) * y < 0. {
            v = -v;
        }
        Self { o, u, v, k }
    }
    fn shade(k: f32, x: f32, y: f32) -> [u8; 4] {
        let rr = x * x + y * y;
        if rr >= 1. {
            return [0; 4];
        }
        let z = (1. - rr).sqrt();
        let tilt = (1. - k * k).max(0.).sqrt();
        if tilt * y + k * z < 0. {
            return [0; 4];
        }
        let inner = tilt * y < k * z;
        let (nx, ny) = if inner { (-x, -y) } else { (x, y) };
        let diffuse = (-0.48 * nx - 0.64 * ny + 0.60 * z).max(0.);
        let spec = (-0.29 * nx - 0.38 * ny + 0.878 * z).max(0.).powi(38);
        let grazing = (1. - z).powi(3);
        let axial = if inner { tilt * y + k * z } else { tilt * y - k * z };
        let rings = (axial * 305.).sin() * 0.018;
        let hash = ((x * 512.) as i32).wrapping_mul(73856093) ^ ((y * 512.) as i32).wrapping_mul(19349663);
        let grain = ((hash as u32).wrapping_mul(2654435761) >> 24) as f32 / 255. - 0.5;
        let metallic = if inner {
            0.12 + 0.46 * diffuse + 0.25 * spec + rings
        } else {
            0.22 + 0.62 * diffuse + 0.5 * spec + grain * 0.12
        };
        let bevel = (1. - axial / 0.065).clamp(0., 1.);
        let light = (metallic + grazing * 0.5 + 0.42 * bevel + grain * 0.032).clamp(0., 1.);
        let steel = if inner { [15., 43., 65.] } else { [29., 65., 84.] };
        let channel = |i: usize| (steel[i] + (255. - steel[i]) * light) as u8;
        [channel(0), channel(1), channel(2), if inner { 160 } else { 206 }]
    }
    pub fn paint(&self, p: &Painter) {
        let key = self.k.to_bits();
        let id = egui::Id::new("cup-satin");
        let cached = p
            .ctx()
            .data_mut(|d| d.get_temp::<Cache>(id).and_then(|c| c.into_iter().find(|x| x.0 == key)));
        let tex = if let Some((_, t)) = cached {
            t
        } else {
            let mut pixels = Vec::with_capacity(N * N * 4);
            let coord = |i: usize| (i as f32 + 0.5) * 2. / N as f32 - 1.;
            for j in 0..N {
                for i in 0..N {
                    pixels.extend(Self::shade(self.k, coord(i), coord(j)));
                }
            }
            let t = p.ctx().load_texture(
                "cup",
                egui::ColorImage::from_rgba_unmultiplied([N, N], &pixels),
                egui::TextureOptions::LINEAR,
            );
            p.ctx().data_mut(|d| {
                let cache = d.get_temp_mut_or_default::<Cache>(id);
                cache.push_front((key, t.clone()));
                cache.truncate(12);
            });
            t
        };
        let mut mesh = egui::Mesh::with_texture(tex.id());
        for (x, y) in [(-1., -1.), (1., -1.), (1., 1.), (-1., 1.)] {
            mesh.vertices.push(egui::epaint::Vertex {
                pos: self.o + self.u * x + self.v * y,
                uv: pos2((x + 1.) * 0.5, (y + 1.) * 0.5),
                color: Color32::WHITE,
            });
        }
        mesh.indices.extend([0, 1, 2, 0, 2, 3]);
        p.add(mesh);
    }
    pub fn raster(&self, img: &mut RgbImage, h: u32) {
        let cross = |a: Vec2, b: Vec2| a.x * b.y - b.x * a.y;
        let det = cross(self.u, self.v);
        if det.abs() < 0.001 {
            return;
        }
        for y in 72..72 + h {
            for x in 0..img.width() {
                let d = pos2(x as f32, y as f32) - self.o;
                let col = Self::shade(self.k, cross(d, self.v) / det, cross(self.u, d) / det);
                if col[3] == 0 {
                    continue;
                }
                let alpha = col[3] as f32 / 255.;
                for (v, c) in img.get_pixel_mut(x, y).0.iter_mut().zip(col) {
                    *v = (*v as f32 * (1. - alpha) + c as f32 * alpha) as u8;
                }
            }
        }
    }
}
#[test]
fn tip_and_surface() {
    let t = Tip {
        vertex: Pos2::ZERO,
        opposite: pos2(200., 0.),
        minor: pos2(100., 31.9),
        normal: Vec2::Y,
        deg: 31.9_f32.atan2(100.).to_degrees(),
    };
    let a = t.arc();
    assert!(a[0].y.abs() < 1e-5);
    assert!((a[36].y / a[36].x - 0.319).abs() < 1e-5);
    assert_eq!(Shell::shade(0.32, 0., -0.8)[3], 0);
    assert_ne!(Shell::shade(0.32, 0., 0.), Shell::shade(0.32, 0., 0.8));
}
