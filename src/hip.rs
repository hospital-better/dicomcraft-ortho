//! Portable HIP series snapshots and Excel-compatible CSV.
use crate::{
    cup::{Construction, Cup, Kind},
    dicom_load, hip_zip as zip, render,
};
use ab_glyph::{Font, FontRef, PxScale, ScaleFont};
use egui::Pos2;
use image::{Rgb, RgbImage};
use serde::{Deserialize, Serialize};
use std::{
    fs,
    io::{Cursor, Read, Write},
    path::{Path, PathBuf},
};

#[derive(Clone, Serialize, Deserialize)]
pub struct Card {
    pub image: usize,
    pub frame: u32,
    pub source: String,
    pub circle: Cup,
    pub ellipse: Cup,
    pub unit: String,
    pub diameter: f64,
    pub major: f64,
    pub minor: f64,
    pub distance: Option<f64>,
    #[serde(default)]
    pub pair_angle_deg: Option<f64>,
    pub full: String,
    pub crop: String,
}
impl Card {
    pub fn measured_on(&self) -> &str {
        self.ellipse
            .measured_on
            .as_deref()
            .max(self.circle.measured_on.as_deref())
            .unwrap_or("")
    }
    pub fn new(image: usize, frame: u32, source: String, c: &Cup, e: &Cup) -> Self {
        let pair = pair(c, e);
        let [a, b] = e.radii;
        Self {
            image,
            frame,
            source,
            circle: c.clone(),
            ellipse: {
                let mut el = e.clone();
                el.acute_deg = Some(el.acute());
                el
            },
            unit: if c.spacing.is_some() { "mm" } else { "px" }.into(),
            diameter: c.radii[0] * 2.,
            major: a.max(b) * 2.,
            minor: a.min(b) * 2.,
            pair_angle_deg: pair.and_then(|ab| e.chord_tip(ab)).map(|t| t.3),
            distance: pair.map(|[p, q]| (p[0] - q[0]).hypot(p[1] - q[1])),
            full: format!("images/{image:04}.png"),
            crop: format!("labels/{image:04}-{}.jpg", c.group),
        }
    }
    pub fn values(&self) -> String {
        trf!(
            "지름 {:.2}   ·   축 {:.2} × {:.2} {}",
            "Diameter {:.2} · Axes {:.2} × {:.2} {}",
            self.diameter,
            self.major,
            self.minor,
            self.unit
        )
    }
    pub fn ab(&self) -> String {
        self.distance
            .map(|v| format!("a–b  {v:.2} {}", self.unit))
            .unwrap_or_else(|| tr!("교점 확인 필요", "Check intersections").into())
    }
}
pub fn pair(c: &Cup, e: &Cup) -> Option<[[f64; 2]; 2]> {
    e.manual.or_else(|| e.intersections(c)?.try_into().ok())
}
pub const RIGHTS:&str="HIP file format © Seon-Jin Yoon (윤선진) • seonjinyoon.com. Open format. Anyone may create, read or update HIP files and implement compatible software. 공개 형식으로 누구나 HIP 파일을 생성, 읽기, 수정하고 호환 프로그램을 만들 수 있습니다.";
#[derive(Default, Clone, Serialize, Deserialize)]
pub struct ViewState {
    pub index: usize,
    pub zoom: f32,
    pub pan: [f32; 2],
    pub rotate: u8,
    pub flip_h: bool,
    pub flip_v: bool,
    pub wl: Option<(f64, f64)>,
    pub invert: bool,
    pub focus: Option<u64>,
    pub cm: bool,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Instance {
    pub source: String,
    pub frames: u32,
}
pub type Annotation = (usize, crate::roi_file::SShape, crate::roi_file::STag);
#[derive(Default)]
pub struct SeriesSave {
    pub paths: Vec<(PathBuf, String)>,
    pub view: ViewState,
    pub annotations: Vec<Annotation>,
}
#[derive(Clone, Serialize, Deserialize)]
pub struct Manifest {
    pub version: u8,
    pub series: String,
    pub cards: Vec<Card>,
    #[serde(default)]
    pub instances: Vec<Instance>,
    #[serde(default)]
    pub view: ViewState,
    #[serde(default)]
    pub annotations: Vec<Annotation>,
    #[serde(default)]
    pub format_rights: String,
}
#[derive(Clone, Default)]
pub struct Patient {
    pub id: String,
    pub name: String,
    pub sex: String,
    pub birth: String,
    pub study: String,
    pub series: String,
}
fn shot(h: &dicom_load::Header) -> (String, String) {
    use chrono::NaiveDate;
    let parse = |v: &str| NaiveDate::parse_from_str(v, "%Y%m%d").ok();
    let taken = parse(&h.acquisition_date).or_else(|| parse(&h.study_date));
    let date = taken.map(|d| d.format("%Y%m%d").to_string()).unwrap_or_else(|| "NA".into());
    let age = taken
        .and_then(|t| t.years_since(parse(&h.birth_date)?))
        .map(|v| v.to_string())
        .unwrap_or_else(|| {
            h.patient_age
                .trim()
                .trim_end_matches('Y')
                .parse::<u32>()
                .map(|v| v.to_string())
                .unwrap_or_else(|_| h.patient_age.clone())
        });
    (date, age)
}
fn clean(s: &str) -> String {
    let t: String = s
        .trim()
        .chars()
        .take(44)
        .map(|c| {
            if c.is_control() || "<>:/|?*".contains(c) || c == '"' || c == char::from(92) {
                '_'
            } else {
                c
            }
        })
        .collect();
    let t = t.trim_matches([' ', '.']);
    if t.is_empty() {
        "NA".to_owned()
    } else {
        t.to_owned()
    }
}
pub fn suggested_name(h: &dicom_load::Header, count: usize, stamp: &str) -> String {
    let (date, age) = shot(h);
    let when = chrono::NaiveDateTime::parse_from_str(stamp, "%Y%m%d-%H%M%S").unwrap_or_else(|_| chrono::Local::now().naive_local());
    format!(
        "{date}-{count}-{}-{}-{}-{}-{}.hip",
        clean(&h.patient_name),
        clean(&h.patient_id),
        clean(&age),
        clean(&h.sex),
        when.format("%Y%m%d-%H%M%S")
    )
}
fn iso_date(raw: &str) -> String {
    chrono::NaiveDate::parse_from_str(raw, "%Y%m%d")
        .map(|d| d.to_string())
        .unwrap_or_else(|_| raw.to_string())
}
#[derive(Clone)]
pub struct Opened {
    pub patient: Patient,
    pub path: PathBuf,
    pub data: Manifest,
    checksum: u32,
    origins: std::collections::HashMap<usize, Origin>,
}
#[derive(Clone)]
struct Origin {
    series: String,
    taken: String,
    age: String,
}
impl Opened {
    pub fn series_for(&self, c: &Card) -> &String {
        self.origins.get(&c.image).map(|o| &o.series).unwrap_or(&self.patient.series)
    }
}
pub struct Job {
    pub card: Card,
    pub path: PathBuf,
    pub wl: Option<(f64, f64)>,
    pub invert: bool,
}
pub fn name(p: &Path) -> String {
    p.file_name().unwrap_or_default().to_string_lossy().into_owned()
}

pub fn atomic(path: &Path, bytes: &[u8]) -> Result<(), String> {
    let folder = path.parent().unwrap_or_else(|| Path::new("."));
    let mut temp = tempfile::NamedTempFile::new_in(folder).map_err(|e| e.to_string())?;
    temp.write_all(bytes).and_then(|_| temp.as_file().sync_all()).map_err(|e| e.to_string())?;
    temp.persist(path).map(|_| ()).map_err(|e| format!("{} · {}", path.display(), e.error))
}
fn png(img: &RgbImage) -> Result<Vec<u8>, String> {
    let mut out = Cursor::new(Vec::new());
    img.write_to(&mut out, image::ImageFormat::Png).map_err(|e| e.to_string())?;
    Ok(out.into_inner())
}
fn dot(img: &mut RgbImage, p: Pos2, r: i32, col: [u8; 3]) {
    let (x, y) = (p.x.round() as i32, p.y.round() as i32);
    for j in -r..=r {
        for i in -r..=r {
            if i * i + j * j <= r * r {
                if let Some(pixel) = img.get_pixel_mut_checked((x + i) as u32, (y + j) as u32) {
                    *pixel = Rgb(col)
                }
            }
        }
    }
}
fn line(img: &mut RgbImage, a: Pos2, b: Pos2, col: [u8; 3]) {
    let n = (a.distance(b).ceil() as usize).clamp(1, 8192);
    for i in 0..=n {
        dot(img, a.lerp(b, i as f32 / n as f32), 3, col);
    }
}
fn text(img: &mut RgbImage, font: &FontRef, p: Pos2, s: &str, size: f32) {
    let scale = PxScale::from(size);
    let mut x = p.x;
    for ch in s.chars() {
        let id = font.glyph_id(ch);
        let glyph = id.with_scale_and_position(scale, ab_glyph::point(x, p.y));
        if let Some(g) = font.outline_glyph(glyph) {
            let b = g.px_bounds();
            g.draw(|u, v, a| {
                if let Some(px) = img.get_pixel_mut_checked((b.min.x as i32 + u as i32) as u32, (b.min.y as i32 + v as i32) as u32) {
                    for c in &mut px.0 {
                        *c = (*c as f32 * (1. - a) + 255. * a) as u8
                    }
                }
            });
        }
        x += font.as_scaled(scale).h_advance(id);
    }
}
fn labelled(full: &RgbImage, card: &Card) -> Result<RgbImage, String> {
    let (c, e) = (&card.circle, &card.ellipse);
    let (sy, sx) = c.spacing.unwrap_or((1., 1.));
    let ratio = (sy / sx) as f32;
    let mut lo = Pos2::new(full.width() as f32, full.height() as f32);
    let mut hi = Pos2::ZERO;
    for p in c.outline().into_iter().chain(e.outline()) {
        lo = lo.min(p);
        hi = hi.max(p);
    }
    if e.model {
        let radius = e.axes().0;
        for sign in [-1., 1.] {
            let p = e.pixel([e.center[0] + sign * radius, e.center[1] + sign * radius]);
            lo = lo.min(p);
            hi = hi.max(p);
        }
    }
    let pad = ((hi.x - lo.x).max((hi.y - lo.y) * ratio) * 0.22).max(4.);
    let x = (lo.x - pad).max(0.) as u32;
    let y = (lo.y - pad / ratio).max(0.) as u32;
    let w = full.width().min((hi.x + pad).ceil() as u32).saturating_sub(x);
    let h = full.height().min((hi.y + pad / ratio).ceil() as u32).saturating_sub(y);
    if w == 0 || h == 0 || !ratio.is_finite() || ratio <= 0. {
        return Err(tr!("영상 밖의 측정입니다.", "Measurement outside image").into());
    }
    // Render the source crop and vector measurements directly at print size.
    // Enlarging a small source does not create new radiographic information.
    let scale = 3000. / (w as f32).max(h as f32 * ratio);
    let (sw, sh) = (
        (w as f32 * scale).round().max(1.) as u32,
        (h as f32 * scale * ratio).round().max(1.) as u32,
    );
    let crop = image::imageops::crop_imm(full, x, y, w, h);
    let resized = image::imageops::resize(&*crop, sw, sh, image::imageops::FilterType::Lanczos3);
    let mut out = RgbImage::new(sw.max(2700) + 144, sh + 408);
    let ox = (out.width() - sw) / 2;
    image::imageops::replace(&mut out, &resized, ox.into(), 72);
    let project = |pt: Pos2| Pos2::new(ox as f32 + (pt.x - x as f32) * scale, 72. + (pt.y - y as f32) * scale * ratio);
    if e.model {
        crate::cup_overlay::Shell::new(c, e, &project).raster(&mut out, sh);
    }
    for shape in [c, e] {
        let color = shape.color().to_array();
        for seg in shape.outline().windows(2) {
            line(&mut out, project(seg[0]), project(seg[1]), [color[0], color[1], color[2]])
        }
        for p in shape.marks() {
            dot(&mut out, project(p), 12, [255; 3]);
        }
    }
    let tip = crate::cup_overlay::Tip::selected(Some(c), e, &project);
    let font = FontRef::try_from_slice(epaint_default_fonts::HACK_REGULAR).map_err(|e| e.to_string())?;
    if let Some(guide) = pair(c, e).and_then(|ab| Construction::new(c, e, ab)) {
        let pt = |q| project(e.pixel(q));
        for (a, b, col) in guide.segments {
            line(&mut out, pt(a), pt(b), [col.r(), col.g(), col.b()]);
        }
        if e.labels {
            let free = tip.label_space(
                egui::Rect::from_min_max(Pos2::ZERO, Pos2::new(out.width() as f32, sh as f32 + 120.)),
                egui::vec2(492., 168.),
                60.,
            );
            let nodes: Vec<_> = guide.nodes.into_iter().map(pt).collect();
            let mut used: Vec<Pos2> = vec![];
            for (i, &q) in nodes.iter().enumerate() {
                let label = ((b'a' + i as u8) as char).to_string();
                let mut pos = q;
                for j in 0..72 {
                    let t = (j % 12) as f32 * std::f32::consts::TAU / 12.;
                    pos = q + egui::Vec2::angled(t) * (72. + (j / 12) as f32 * 42.);
                    if free(pos)
                        && pos.x > 42.
                        && pos.y > 42.
                        && pos.x < out.width() as f32 - 42.
                        && pos.y < sh as f32 + 99.
                        && used.iter().all(|u| u.distance(pos) > 87.)
                        && nodes.iter().all(|u| u.distance(pos) > 51.)
                    {
                        break;
                    }
                }
                used.push(pos);
                line(&mut out, q, pos, [235; 3]);
                dot(&mut out, q, 15, [0; 3]);
                dot(&mut out, q, 9, [130, 255, 170]);
                dot(&mut out, pos, 42, [10, 18, 27]);
                text(&mut out, &font, pos + egui::vec2(-21., 21.), &label, 78.);
            }
        }
    }
    text(
        &mut out,
        &font,
        Pos2::new(48., sh as f32 + 333.),
        &format!(
            "Axis {:.2} deg | a-b {} | X-ray uncorrected{}",
            e.acute(),
            e.pair_angle(c).map(|a| format!("{a:.2} deg")).unwrap_or_else(|| "--".into()),
            if e.model { "   |   3D estimate" } else { "" }
        ),
        66.,
    );

    let box_center = tip.raster(&mut out, sh);
    let label = format!("{:.2}°", tip.deg);
    let width = label
        .chars()
        .map(|ch| font.as_scaled(120.).h_advance(font.glyph_id(ch)))
        .sum::<f32>();
    text(&mut out, &font, box_center + egui::vec2(-width / 2., 36.), &label, 120.);
    let side = match c.side {
        crate::cup::Laterality::Unset => "?",
        _ => c.side.label(),
    };
    let ab = card.distance.map(|d| format!("{d:.2}")).unwrap_or_else(|| "--".into());
    text(
        &mut out,
        &font,
        Pos2::new(48., sh as f32 + 225.),
        &format!(
            "Cup {}  {}   D {:.2}   Axes {:.2} x {:.2}   a-b {}  {}",
            c.group + 1,
            side,
            card.diameter,
            card.major,
            card.minor,
            ab,
            card.unit
        ),
        72.,
    );
    Ok(out)
}
fn jpg(img: &RgbImage) -> Result<Vec<u8>, String> {
    let mut bytes = vec![];
    let mut encoder = image::codecs::jpeg::JpegEncoder::new_with_quality(&mut bytes, 98);
    encoder.set_pixel_density(image::codecs::jpeg::PixelDensity::dpi(300));
    encoder.encode_image(img)
        .map_err(|e| e.to_string())?;
    Ok(bytes)
}
fn entry(i: usize) -> String {
    format!("dicom/{i:06}.dcm")
}
fn verify(h: &dicom_load::Header, series: &str, patient: &mut Option<[String; 4]>) -> Result<(), String> {
    let id = [
        h.patient_id.clone(),
        h.patient_name.clone(),
        h.birth_date.clone(),
        h.study_uid.clone(),
    ];
    if h.series_uid != series || h.frames == 0 || patient.as_ref().is_some_and(|p| p != &id) {
        return Err("Patient, study or series mismatch".into());
    }
    *patient = Some(id);
    Ok(())
}
pub fn save(path: &Path, series: String, jobs: Vec<Job>, src: SeriesSave) -> Result<(), String> {
    if jobs.is_empty() && src.annotations.is_empty() {
        return Err(tr!("저장할 측정이 없습니다.", "No measurements").into());
    }
    let mut files = zip::Files::new();
    let mut instances = vec![];
    let mut patient = None;
    let mut remaining = zip::LIMIT;
    for (i, (file, source)) in src.paths.iter().enumerate() {
        let h = dicom_load::read_header(file).map_err(|e| e.to_string())?;
        verify(&h, &series, &mut patient)?;
        let mut buf = vec![];
        fs::File::open(file)
            .and_then(|f| f.take(remaining as u64 + 1).read_to_end(&mut buf))
            .map_err(|e| e.to_string())?;
        remaining = remaining.checked_sub(buf.len()).ok_or("HIP exceeds 256 MiB")?;
        instances.push(Instance {
            source: source.clone(),
            frames: h.frames,
        });
        files.insert(entry(i), buf);
    }
    let mut cards = vec![];
    let mut previous = String::new();
    let mut full = RgbImage::new(0, 0);
    for job in jobs {
        let card = job.card;
        if previous != card.full {
            let header = dicom_load::read_header(&job.path).map_err(|e| e.to_string())?;
            if !header.series_uid.is_empty() && header.series_uid != series {
                return Err(trf!("시리즈 불일치 · {}", "Series mismatch · {}", card.source));
            }
            let im = dicom_load::decode_file(&job.path).map_err(|e| format!("{} · {e}", card.source))?;
            let f = im.frames.get(card.frame as usize).ok_or(tr!("프레임 없음", "Frame missing"))?;
            if f.partial || im.pixel_spacing != card.circle.spacing {
                return Err(trf!(
                    "불완전한 영상 또는 픽셀 간격 불일치 · {}",
                    "Incomplete image or spacing mismatch · {}",
                    card.source
                ));
            }
            let (wc, ww) = job.wl.or(im.window).unwrap_or_else(|| render::auto_window(f));
            let rgb = render::render(f, wc, ww, im.monochrome1 ^ job.invert);
            full = RgbImage::from_raw(f.width, f.height, rgb.pixels.iter().flat_map(|c| [c.r(), c.g(), c.b()]).collect())
                .ok_or(tr!("영상 변환 실패", "Image conversion failed"))?;
            previous = card.full.clone();
            files.insert(previous.clone(), png(&full)?);
        }
        files.insert(card.crop.clone(), jpg(&labelled(&full, &card)?)?);
        if files.values().map(Vec::len).sum::<usize>() > zip::LIMIT {
            return Err(tr!("HIP 파일이 256 MB를 초과합니다.", "HIP exceeds 256 MiB").into());
        }
        cards.push(card);
    }
    let data = Manifest {
        version: 2,
        series,
        cards,
        instances,
        view: src.view,
        annotations: src.annotations,
        format_rights: RIGHTS.into(),
    };
    files.insert("manifest.json".into(), serde_json::to_vec_pretty(&data).map_err(|e| e.to_string())?);
    let bytes = zip::encode(&files)?;
    drop(files);
    validate(&zip::decode(&bytes)?)?;
    atomic(path, &bytes)
}
fn validate(files: &zip::Files) -> Result<Manifest, String> {
    let bytes = files.get("manifest.json").ok_or(tr!("측정 목록 없음", "Missing manifest"))?;
    if bytes.len() > 8 * 1024 * 1024 {
        return Err(tr!("측정 목록 크기 초과", "Manifest too large").into());
    }
    let mut m: Manifest = serde_json::from_slice(bytes).map_err(|e| e.to_string())?;
    if !matches!(m.version, 1 | 2) || (m.cards.is_empty() && (m.version == 1 || m.annotations.is_empty())) || m.cards.len() > 1000 {
        return Err(tr!("지원하지 않는 HIP 버전 또는 카드 수", "Unsupported HIP version or card count").into());
    }
    let mut ids = std::collections::HashSet::new();
    let mut frames = vec![];
    if m.version == 2 {
        for (i, it) in m.instances.iter().enumerate() {
            if !files.contains_key(&entry(i))
                || it.frames == 0
                || frames.len() + it.frames as usize > 100000
                || it.source.contains(['/', char::from(92), ':'])
            {
                return Err("Invalid series entry".into());
            }
            frames.extend((0..it.frames).map(|f| (i, f)));
        }
        if m.view.index >= frames.len()
            || !(0.05..=40.).contains(&m.view.zoom)
            || m.view.rotate > 3
            || m.view.pan.iter().any(|p| !p.is_finite())
            || m.annotations.iter().any(|(i, s, _)| {
                *i >= frames.len() || matches!(s, crate::roi_file::SShape::Cup(_)) || crate::roi_file::from_s(s.clone()).is_none()
            })
        {
            return Err("Invalid annotation or view".into());
        }
    }
    for c in &mut m.cards {
        if m.version == 1 {
            c.ellipse.acute_deg = Some(c.ellipse.acute());
            c.ellipse.labels = true;
            c.circle.labels = true;
        } else {
            let &(idx, f) = frames.get(c.image.wrapping_sub(1)).ok_or("Invalid image index")?;
            if f != c.frame
                || m.instances[idx].source != c.source
                || !c.ellipse.acute_deg.is_some_and(|v| (v - c.ellipse.acute()).abs() < 1e-6)
            {
                return Err("Invalid card reference or angle".into());
            }
        }
        let (a, b) = (&c.circle, &c.ellipse);
        if a.kind != Kind::Circle
            || b.kind != Kind::Ellipse
            || a.group != b.group
            || a.group > 1_000_000
            || a.side != b.side
            || a.memo != b.memo
            || a.spacing != b.spacing
            || a.points.len() < 3
            || b.points.len() < 5
            || !ids.insert((c.image, a.group))
            || c.frame == u32::MAX
            || ![a, b].iter().all(|s| s.radii.iter().all(|&v| v > 0. && v < 1e9))
        {
            return Err(tr!("측정 카드 정보 불일치", "Inconsistent card").into());
        }
        let check = Card::new(c.image, c.frame, c.source.clone(), a, b);
        c.pair_angle_deg = check.pair_angle_deg;
        let same = |x: f64, y: f64| (x - y).abs() < 1e-6 * x.abs().max(1.);
        if !same(c.diameter, check.diameter)
            || !same(c.major, check.major)
            || !same(c.minor, check.minor)
            || !same(c.distance.unwrap_or(-1.), check.distance.unwrap_or(-1.))
            || c.unit != check.unit
            || c.crop
                != if m.version == 1 {
                    check.crop.replace(".jpg", ".png")
                } else {
                    check.crop
                }
            || c.full != check.full
        {
            return Err(tr!("계산값 또는 영상 식별자 불일치", "Measurement or image identifier mismatch").into());
        }
        for key in [&c.full, &c.crop] {
            let png = files.get(key).ok_or(tr!("영상 누락", "Missing image"))?;
            let (w, h) = image::ImageReader::with_format(
                Cursor::new(png),
                if key.ends_with(".jpg") {
                    image::ImageFormat::Jpeg
                } else {
                    image::ImageFormat::Png
                },
            )
            .into_dimensions()
            .map_err(|e| e.to_string())?;
            if w == 0 || h == 0 || u64::from(w) * u64::from(h) > 64_000_000 {
                return Err(tr!("영상 크기 초과", "Image too large").into());
            }
        }
    }
    Ok(m)
}
fn read_hip(path: &Path) -> Result<Vec<u8>, String> {
    let mut bytes = vec![];
    fs::File::open(&path)
        .and_then(|f| f.take(zip::LIMIT as u64 + 1).read_to_end(&mut bytes))
        .map_err(|e| e.to_string())?;
    Ok(bytes)
}
// Batch exports retain only metadata. Verify the snapshot before showing an image.
impl Opened {
    pub(super) fn entries(&self) -> Result<zip::Files, String> {
        let bytes = read_hip(&self.path)?;
        if crc32fast::hash(&bytes) != self.checksum {
            return Err(tr!("HIP 파일이 변경됐습니다. 다시 열어 주세요.", "HIP changed. Reopen the file.").into());
        }
        zip::decode(&bytes)
    }
    pub fn preview(&self, key: &str) -> Result<image::DynamicImage, String> {
        let files = self.entries()?;
        let png = files.get(key).ok_or(tr!("영상 없음", "No image"))?;
        image::load_from_memory(png).map_err(|e| e.to_string())
    }
}
pub fn open(path: PathBuf) -> Result<Opened, String> {
    let bytes = read_hip(&path)?;
    let entries = zip::decode(&bytes)?;
    let data = validate(&entries)?;
    // Always use the original DICOM rather than a renamed HIP session in the viewer.
    let mut patient = Patient::default();
    let mut origins = std::collections::HashMap::new();
    let mut descriptions = Vec::new();
    if data.version == 2 {
        let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
        let tmp = dir.path().join("header.dcm");
        let mut identity = None;
        let mut start = 1;
        for (i, it) in data.instances.iter().enumerate() {
            let end = start + it.frames as usize;
            let used = data.cards.iter().any(|c| (start..end).contains(&c.image))
                || data.annotations.iter().any(|(n, _, _)| (start..end).contains(&(n + 1)));
            let first = start;
            start = end;
            if !used {
                continue;
            }
            fs::write(&tmp, &entries[&entry(i)]).map_err(|e| e.to_string())?;
            let h = dicom_load::read_header(&tmp).map_err(|e| e.to_string())?;
            verify(&h, &data.series, &mut identity)?;
            if h.frames != it.frames {
                return Err("Frame count mismatch".into());
            }
            // SeriesDescription is display text. Identity was verified above
            // using the patient fields, StudyInstanceUID and SeriesInstanceUID.
            if !h.series_desc.is_empty() && !descriptions.contains(&h.series_desc) {
                descriptions.push(h.series_desc.clone());
            }
            let (taken, age) = shot(&h);
            for c in data.cards.iter().filter(|c| (first..end).contains(&c.image)) {
                origins.insert(c.image, Origin { series: h.series_desc.clone(), taken: taken.clone(), age: age.clone() });
            }
            patient.id = h.patient_id;
            patient.name = h.patient_name;
            patient.sex = h.sex;
            patient.birth = iso_date(&h.birth_date);
            patient.study = iso_date(&h.study_date);
        }
    }
    patient.series = descriptions.join(" / ");
    Ok(Opened {
        origins,
        patient,
        path,
        data,
        checksum: crc32fast::hash(&bytes),
    })
}
pub struct Restored {
    pub dir: tempfile::TempDir,
    pub headers: Vec<dicom_load::Header>,
    pub data: Manifest,
    pub title: String,
}
pub fn restore(file: &Opened) -> Result<Restored, String> {
    let files = file.entries()?;
    let dir = tempfile::tempdir().map_err(|e| e.to_string())?;
    let mut headers = vec![];
    let mut patient = None;
    for (i, it) in file.data.instances.iter().enumerate() {
        let path = dir.path().join(format!("{i:06}.dcm"));
        fs::write(&path, &files[&entry(i)]).map_err(|e| e.to_string())?;
        let h = dicom_load::read_header(&path).map_err(|e| e.to_string())?;
        verify(&h, &file.data.series, &mut patient)?;
        if h.frames != it.frames {
            return Err("Frame count mismatch".into());
        }
        headers.push(h);
    }
    Ok(Restored {
        dir,
        headers,
        data: file.data.clone(),
        title: name(&file.path),
    })
}
fn field(s: &str) -> String {
    let prefix = if s.trim_start().starts_with(['=', '+', '-', '@']) {
        "'"
    } else {
        ""
    };
    format!("\"{prefix}{}\"", s.replace('"', "\"\""))
}
pub fn report_name(ext: &str) -> String {
    format!("Cup-measurements-{}.{ext}", chrono::Local::now().format("%Y%m%d-%H%M%S"))
}

fn filename(f: &Opened, c: &Card) -> String {
    let p = &f.patient;
    let o = f.origins.get(&c.image);
    let taken = o.map(|o| o.taken.clone()).unwrap_or_else(|| p.study.replace('-', ""));
    let age = o.map(|o| o.age.as_str()).unwrap_or("");
    let measured = c.measured_on().replace('-', "");
    let side = match c.circle.side {
        crate::cup::Laterality::Unset => "",
        s => s.label(),
    };
    let memo = c.circle.memo.trim();
    let label = match (side, memo) {
        ("", "") => format!("Cup{}", c.circle.group + 1),
        ("", _) => memo.into(),
        (_, "") => side.into(),
        _ if memo.eq_ignore_ascii_case(side) => memo.into(),
        _ => format!("{side}-{memo}"),
    };
    let fields = [p.name.as_str(), &p.id, age, &p.sex, &taken, &measured, &label];
    let mut stem = Vec::new();
    for (value, max) in fields.iter().zip([30, 28, 8, 8, 8, 8, 44]) {
        let mut units = 0;
        let part: String = value.chars().take_while(|c| {
            units += c.len_utf16();
            units <= max
        }).collect();
        stem.push(clean(&part));
    }
    format!("{}.jpg", stem.join("-"))
}

pub fn unique_name(base: &str, mut taken: impl FnMut(&str) -> bool) -> String {
    if !taken(base) { return base.to_owned(); }
    let (stem, ext) = base.rsplit_once('.').unwrap_or((base, ""));
    for n in 2.. {
        let next = format!("{stem} ({n}).{ext}");
        if !taken(&next) { return next; }
    }
    unreachable!()
}

pub(super) fn filenames(files: &[Opened]) -> Vec<Vec<String>> {
    let mut used = std::collections::HashSet::new();
    files.iter().map(|f| f.data.cards.iter().map(|c| {
        unique_name(&filename(f, c), |s| !used.insert(s.to_lowercase()))
    }).collect()).collect()
}
// Regenerate from the lossless preview even for archives saved before tip arcs.
#[derive(Default)]
pub(super) struct Crops {
    last: Option<(String, RgbImage)>,
}
impl Crops {
    pub fn render(&mut self, entries: &zip::Files, c: &Card) -> Result<Vec<u8>, String> {
        if !self.last.as_ref().is_some_and(|(key, _)| key == &c.full) {
            let img = image::load_from_memory_with_format(entries.get(&c.full).ok_or("Missing preview")?, image::ImageFormat::Png)
                .map_err(|e| e.to_string())?
                .into_rgb8();
            self.last = Some((c.full.clone(), img));
        }
        jpg(&labelled(&self.last.as_ref().unwrap().1, c)?)
    }
}
pub struct Batch {
    pub table: String,
    names: Vec<Vec<String>>,
    replace: std::collections::HashSet<String>,
}
impl Batch {
    pub fn new(folder: &Path, files: &[Opened]) -> Self {
        let table = report_name("csv");
        let names = filenames(files);
        let replace = names.iter().flatten().chain(std::iter::once(&table))
            .filter(|name| folder.join(name).exists()).cloned().collect();
        Self { table, names, replace }
    }
    pub fn conflicts(&self) -> usize { self.replace.len() }
    pub fn rename(&mut self, folder: &Path) {
        let mut used = std::collections::HashSet::new();
        for key in self.names.iter_mut().flatten().chain(std::iter::once(&mut self.table)) {
            *key = unique_name(key, |s| folder.join(s).exists() || !used.insert(s.to_lowercase()));
        }
        self.replace.clear();
    }
}

pub fn export_jpg(folder: &Path, files: &[Opened], batch: &Batch) -> Result<usize, String> {
    let stage = tempfile::tempdir_in(folder).map_err(|e| e.to_string())?;
    let mut names = vec![];
    for (i, f) in files.iter().enumerate() {
        let entries = f.entries()?;
        let mut crops = Crops::default();
        for (j, c) in f.data.cards.iter().enumerate() {
            let key = &batch.names[i][j];
            let bytes = crops.render(&entries, c)?;
            fs::write(stage.path().join(key), bytes).map_err(|e| e.to_string())?;
            names.push(key);
        }
    }
    fs::write(stage.path().join(&batch.table), csv_named(files, &batch.names)).map_err(|e| e.to_string())?;
    names.push(&batch.table);
    // Stage the whole batch before touching existing files. Keep backups on
    // the destination volume so a locked CSV cannot destroy older images.
    let mut installed: Vec<(PathBuf, Option<PathBuf>)> = Vec::new();
    for (i, key) in names.iter().enumerate() {
        let dest = folder.join(key);
        let attempt = (|| -> std::io::Result<()> {
            let backup = if batch.replace.contains(*key) && dest.exists() {
                if !dest.symlink_metadata()?.is_file() {
                    return Err(std::io::Error::other("Not a regular file"));
                }
                let old = stage.path().join(format!("previous-{i}"));
                fs::copy(&dest, &old)?;
                Some(old)
            } else { None };
            if backup.is_some() {
                fs::rename(stage.path().join(key), &dest)?;
            } else {
                // Exclusive creation also protects files created after confirmation.
                let mut output = fs::OpenOptions::new().create_new(true).write(true).open(&dest)?;
                installed.push((dest.clone(), None));
                std::io::copy(&mut fs::File::open(stage.path().join(key))?, &mut output)?;
                return output.sync_all();
            }
            installed.push((dest.clone(), backup));
            Ok(())
        })();
        if let Err(err) = attempt {
            let mut failed = false;
            for (path, old) in installed.into_iter().rev() {
                let result = if let Some(old) = old { fs::rename(old, path) } else { fs::remove_file(path) };
                failed |= result.is_err();
            }
            if failed {
                return Err(format!("{err} · Recovery folder: {}", stage.keep().display()));
            }
            return Err(format!("{} · {err}", dest.display()));
        }
    }
    Ok(names.len() - 1)
}
pub fn csv(files: &[Opened]) -> String {
    csv_named(files, &filenames(files))
}
fn csv_named(files: &[Opened], names_by_card: &[Vec<String>]) -> String {
    let count = files.iter().map(|f| f.data.cards.len()).max().unwrap_or(0);
    let mut header = vec![tr!("HIP 파일명", "HIP file").to_string(), tr!("측정 수", "Card count").to_string()];
    header.extend(
        [
            tr!("환자 ID", "Patient ID"),
            tr!("이름", "Name"),
            tr!("성별", "Sex"),
            tr!("생년월일", "Date of birth"),
            tr!("검사일", "Study date"),
            tr!("시리즈명", "Series description"),
        ]
        .map(str::to_owned),
    );
    let names = [
        tr!("원본 파일명", "Source"),
        tr!("영상 번호", "Image"),
        tr!("프레임", "Frame"),
        tr!("Cup 번호", "Cup"),
        tr!("좌우", "Side"),
        tr!("메모", "Note"),
        tr!("단위", "Units"),
        tr!("원 지름", "Diameter"),
        tr!("장축", "Major"),
        tr!("단축", "Minor"),
        tr!("a-b 거리", "a-b distance"),
        tr!("교점", "Intersections"),
        tr!("장축 끝점 예각 (deg)", "Tip angle (deg)"),
        tr!("길이 보정", "Calibration"),
        "JPG",
        tr!("측정일", "Measurement date"),
        tr!("교점 기준 예각 (deg)", "Intersection angle (deg)"),
        tr!("영상 시리즈 설명", "Image series description"),
    ];
    for i in 1..=count {
        for title in names {
            header.push(trf!("측정{i} {title}", "Card {i} {title}"));
        }
    }
    let mut out = format!("\u{feff}{}\r\n", header.join(","));
    for (i, f) in files.iter().enumerate() {
        let p = &f.patient;
        let mut row = vec![
            field(&name(&f.path)),
            f.data.cards.len().to_string(),
            field(&p.id),
            field(&p.name),
            field(&p.sex),
            field(&p.birth),
            field(&p.study),
            field(&p.series),
        ];
        for (j, c) in f.data.cards.iter().enumerate() {
            row.extend([
                field(&c.source),
                c.image.to_string(),
                (c.frame + 1).to_string(),
                (c.circle.group + 1).to_string(),
                field(c.circle.side.label()),
                field(&c.circle.memo),
                c.unit.clone(),
                format!("{:.4}", c.diameter),
                format!("{:.4}", c.major),
                format!("{:.4}", c.minor),
                c.distance.map(|v| format!("{v:.4}")).unwrap_or_default(),
                if c.ellipse.manual.is_some() {
                    tr!("직접 지정", "Manual")
                } else if c.distance.is_some() {
                    tr!("자동", "Auto")
                } else {
                    tr!("미지정", "Unset")
                }
                .to_string(),
                format!("{:.6}", c.ellipse.acute()),
                tr!("X-ray 확대율 미보정", "X-ray magnification uncorrected").into(),
                field(&names_by_card[i][j]),
                field(c.measured_on()),
                c.pair_angle_deg.map(|a| format!("{a:.6}")).unwrap_or_default(),
                field(f.series_for(c)),
            ]);
        }
        row.resize(header.len(), String::new());
        out.push_str(&row.join(","));
        out.push_str("\r\n");
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{annot::Store, cup::Laterality, library::ImgKey, roi_file};
    #[test]
    fn safe_hip_name() {
        let mut h = dicom_load::Header {
            acquisition_date: "20240427".into(),
            study_date: "20240428".into(),
            birth_date: "19790428".into(),
            patient_name: "홍/길동".into(),
            patient_id: "00127".into(),
            sex: "F".into(),
            ..Default::default()
        };
        assert_eq!(
            suggested_name(&h, 6, "20261217-191204"),
            "20240427-6-홍_길동-00127-44-F-20261217-191204.hip"
        );
        h.acquisition_date.clear();
        h.birth_date.clear();
        h.patient_age = "045Y".into();
        assert_eq!(
            suggested_name(&h, 6, "20261217-003035"),
            "20240428-6-홍_길동-00127-45-F-20261217-003035.hip"
        );
    }
    fn shape(kind: Kind, g: u64) -> Cup {
        let n = if kind == Kind::Circle { 5 } else { 8 };
        let (x, a, b) = if kind == Kind::Circle { (25., 18., 18.) } else { (37., 19., 10.) };
        let pts: Vec<_> = (0..n)
            .map(|i| {
                let t = std::f32::consts::TAU * i as f32 / n as f32;
                Pos2::new(x + g as f32 * 61. + a * t.cos(), 60. + b * t.sin() + g as f32 * 13.)
            })
            .collect();
        let mut c = Cup::fit(kind, &pts, Some((0.5, 0.5))).unwrap();
        c.group = g;
        c
    }
    #[test]
    fn independent_cards_survive_edits_and_undo() {
        let mut st = Store::default();
        let k = (ImgKey::Demo(1), 0);
        for g in 0..2 {
            let c = shape(Kind::Circle, g);
            let mut e = shape(Kind::Ellipse, g);
            st.put_cup(k.clone(), c.clone());
            st.put_cup(k.clone(), e.clone());
            e.manual = pair(&c, &e);
            st.put_cup(k.clone(), e);
            st.note(&k, g, Laterality::Rt, format!("sample {g}"));
        }
        st.put_cup(k.clone(), shape(Kind::Circle, 0));
        assert!(st.pair(&k, 0).unwrap().1.manual.is_none());
        assert!(st.pair(&k, 1).unwrap().1.manual.is_some());
        assert_eq!(st.pair(&k, 0).unwrap().0.memo, "sample 0");
        assert_eq!(st.groups(&k), [0, 1]);
        st.remove_group(&k, 0);
        assert_eq!(st.groups(&k), [1]);
        assert!(st.undo());
        assert_eq!(st.groups(&k), [0, 1]);
    }
    #[test]
    fn hip_series_roundtrip_and_export() {
        let dir = PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("target/hip-check");
        fs::create_dir_all(&dir).unwrap();
        let path = dir.join("sample.dcm");
        fs::write(&path, include_bytes!("../tests/synthetic.dcm")).unwrap();
        let mut header = dicom_load::read_header(&path).unwrap();
        let uid = header.series_uid.clone();
        let mut identity = None;
        verify(&header, &uid, &mut identity).unwrap();
        assert!(verify(&header, "wrong series", &mut identity).is_err());
        header.patient_id.push('X');
        assert!(verify(&header, &uid, &mut identity).is_err());
        let mut opened = vec![];
        let mut st = Store::default();
        for count in 1..=2 {
            let mut jobs = vec![];
            for g in 0..count {
                let mut c = shape(Kind::Circle, g);
                let mut e = shape(Kind::Ellipse, g);
                c.side = if g == 0 { Laterality::Rt } else { Laterality::Lt };
                e.side = c.side;
                c.model = g == 1;
                e.model = c.model;
                c.labels = g == 1;
                e.labels = c.labels;
                c.memo = if g == 0 { "검사, 메모".into() } else { "=1+1".into() };
                e.memo = c.memo.clone();
                e.manual = pair(&c, &e);
                if count == 2 {
                    e.mark_measured();
                }
                let key = (ImgKey::File(path.clone()), 0);
                st.put_cup(key.clone(), c.clone());
                st.put_cup(key.clone(), e.clone());
                st.note(&key, g, c.side, c.memo.clone());
                jobs.push(Job {
                    card: Card::new(1, 0, name(&path), &c, &e),
                    path: path.clone(),
                    wl: None,
                    invert: false,
                });
            }
            let output = dir.join(format!("case-{count}.hip"));
            let other = dir.join("other.dcm");
            let mut second = fs::read(&path).unwrap();
            let desc = second.windows(10).position(|b| b == b"\x08\x00\x3e\x10LO\x02\x00AP").unwrap();
            second[desc + 8..desc + 10].copy_from_slice(b"LT");
            fs::write(&other, second).unwrap();
            let mut src = SeriesSave::default();
            src.view.zoom = 1.2;
            src.paths = vec![(path.clone(), name(&path)), (other.clone(), name(&other))];
            for shape in [
                roi_file::SShape::Text([3., 4.], "test".into()),
                roi_file::SShape::Arrow([1., 2., 3., 4.]),
                roi_file::SShape::Cobb([1., 2., 3., 4., 5., 6., 7., 8.]),
            ] {
                src.annotations.push((1, shape, roi_file::tag_to_s(&Default::default())));
            }
            save(&output, uid.clone(), jobs, src).unwrap();
            let f = open(output).unwrap();
            assert_eq!(f.data.cards.len(), count as usize);
            assert_eq!(f.data.cards.last().unwrap().ellipse.model, count == 2);
            assert_eq!(f.data.cards[0].circle.memo, "검사, 메모");
            assert_eq!(zip::decode(&read_hip(&f.path).unwrap()).unwrap().len(), count as usize + 4);
            assert!(f.preview(&f.data.cards[0].crop).is_ok());
            let restored = restore(&f).unwrap();
            assert_eq!(restored.headers.len(), 2);
            assert_eq!(restored.data.annotations.len(), 3);
            assert_eq!(fs::read(&restored.headers[1].path).unwrap(), fs::read(&other).unwrap());
            assert!((f.data.cards[0].ellipse.acute_deg.unwrap() - 10f64.atan2(19.).to_degrees()).abs() < 0.001);
            opened.push(f);
        }
        st.forget_files(&std::collections::HashSet::from([ImgKey::File(path.clone())]));
        assert_eq!(st.total(), 0);
        assert!(!st.undo());
        assert!(st.selected.is_none());
        assert_eq!(restore(&opened[1]).unwrap().data.cards.len(), 2);
        assert_eq!(opened[0].data.cards[0].measured_on(), "");
        assert!(!opened[1].data.cards[0].measured_on().is_empty());
        assert_eq!(opened[1].patient.series, "AP / LT");
        assert_eq!(opened[1].series_for(&opened[1].data.cards[0]), "AP");
        assert_eq!(opened[1].patient.study, "2026-01-01");
        opened[1].patient.id = "000047".into();
        opened[1].patient.birth = "1975-04-18".into();
        opened[1].patient.sex = "F".into();
        let folder = tempfile::tempdir().unwrap();
        let batch = Batch::new(folder.path(), &opened);
        assert_eq!(batch.conflicts(), 0);
        assert_eq!(export_jpg(folder.path(), &opened, &batch).unwrap(), 3);
        let mut copies = Batch::new(folder.path(), &opened);
        assert!(copies.conflicts() >= 3);
        copies.rename(folder.path());
        assert_ne!(copies.names, batch.names);
        assert_eq!(copies.conflicts(), 0);
        assert!(batch.names[1][0].starts_with("TEST 0-000047-NA-F-20260101-"));
        assert!(batch.names[1][0].ends_with("-Rt-검사, 메모.jpg"));
        let original = folder.path().join(&batch.names[1][0]);
        let before = fs::read(&original).unwrap();
        assert!(!before.windows(6).any(|w| w == b"TEST 0"));
        assert!(before.windows(5).any(|w| w == [1, 1, 44, 1, 44])); // 300 dpi in JFIF
        assert_eq!(export_jpg(folder.path(), &opened, &copies).unwrap(), 3);
        assert_eq!(fs::read(&original).unwrap(), before);
        assert_eq!(fs::read_to_string(folder.path().join(&copies.table)).unwrap(), csv_named(&opened, &copies.names));
        let overwrite = Batch::new(folder.path(), &opened);
        fs::write(&original, b"old file").unwrap();
        assert_eq!(export_jpg(folder.path(), &opened, &overwrite).unwrap(), 3);
        assert_eq!(fs::read(&original).unwrap(), before);
        let rollback = Batch::new(folder.path(), &opened);
        let blocker = folder.path().join(&rollback.table);
        if !blocker.exists() {
            fs::create_dir(&blocker).unwrap();
            fs::write(&original, b"keep this").unwrap();
            assert!(export_jpg(folder.path(), &opened, &rollback).is_err());
            assert_eq!(fs::read(&original).unwrap(), b"keep this");
            fs::write(&original, before).unwrap();
        }
        assert_eq!(crate::xlsx::export(&dir.join("measurements.xlsx"), &opened).unwrap(), 3);
        let table = csv(&opened);
        assert!(table.contains("AP") && table.contains("TEST0") && table.contains("2026-01-01"));
        assert_eq!(fs::read_to_string(folder.path().join(&batch.table)).unwrap(), table);
        for (i, f) in opened.iter().enumerate() {
            for (j, c) in f.data.cards.iter().enumerate() {
                let key = batch.names[i][j].clone();
                assert!(key.contains(c.circle.side.label()));
                assert!(table.contains(&key));
                let im = image::open(folder.path().join(key)).unwrap();
                assert!(im.width().max(im.height()) >= 3000);
            }
        }
        assert_eq!(table.lines().count(), 3);
        assert!(table.contains("'=1+1"));
        atomic(&dir.join("measurements.csv"), table.as_bytes()).unwrap();
    }
}
