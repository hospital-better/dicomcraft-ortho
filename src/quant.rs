use egui::Pos2;
pub fn raster(poly: &[Pos2], (w, h): (u32, u32)) -> Vec<Pos2> {
    if poly.len() < 3 {
        return vec![];
    }
    let (mut x0, mut y0, mut x1, mut y1) = (f32::MAX, f32::MAX, f32::MIN, f32::MIN);
    for p in poly {
        x0 = x0.min(p.x);
        y0 = y0.min(p.y);
        x1 = x1.max(p.x);
        y1 = y1.max(p.y);
    }
    let (ix0, ix1) = ((x0.floor() as i64).max(0), (x1.ceil() as i64).min(w as i64));
    let (iy0, iy1) = ((y0.floor() as i64).max(0), (y1.ceil() as i64).min(h as i64));
    let mut out = Vec::new();
    for y in iy0..iy1 {
        for x in ix0..ix1 {
            let c = Pos2::new(x as f32 + 0.5, y as f32 + 0.5);
            if inside(poly, c) {
                out.push(c);
            }
        }
    }
    out
}

pub fn inside(poly: &[Pos2], p: Pos2) -> bool {
    let mut c = false;
    let n = poly.len();
    let mut j = n - 1;
    for i in 0..n {
        let (a, b) = (poly[i], poly[j]);
        if (a.y > p.y) != (b.y > p.y) && p.x < (b.x - a.x) * (p.y - a.y) / (b.y - a.y) + a.x {
            c = !c;
        }
        j = i;
    }
    c
}
#[derive(Clone, Copy, Debug, Default)]
pub struct Stats {
    pub n: usize,
    pub mean: f64,
    pub sd: f64,
    pub median: f64,
    pub min: f64,
    pub max: f64,
}

pub fn stats(vals: &[f64], scale: f64) -> Option<Stats> {
    if vals.is_empty() {
        return None;
    }
    let mut v: Vec<f64> = vals.iter().map(|x| x * scale).collect();
    let n = v.len();
    let mean = v.iter().sum::<f64>() / n as f64;
    let sd = (v.iter().map(|x| (x - mean).powi(2)).sum::<f64>() / n as f64).sqrt();
    v.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let median = if n % 2 == 1 { v[n / 2] } else { (v[n / 2 - 1] + v[n / 2]) / 2.0 };
    Some(Stats {
        n,
        mean,
        sd,
        median,
        min: v[0],
        max: v[n - 1],
    })
}
