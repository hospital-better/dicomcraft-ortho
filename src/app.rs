use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::Arc;

use egui::{
    Align2, Color32, ColorImage, FontId, Key, Mesh, PointerButton, Pos2, Rect, RichText, Sense, Stroke, TextureHandle, TextureOptions, Vec2,
};

use crate::annot::{self, AKey, AnnTool, Shape, Store};
use crate::cup::{Cup, Kind};
use crate::dicom_load::{Geom, Image, Pixels};
use crate::library::{Decoder, Entry, ImgKey, Library, ProblemKind, SeriesRef};
use crate::render;
mod cups;
mod nav;
mod ribbon;
mod timeline;
use ribbon::RibbonTab;
/// W/L presets (centre, width). The original keeps its presets in its database ("W/L Preset"
/// menu), not in the program, so these are common CT values: estimated.
pub const PRESETS: &[(&str, f64, f64)] = &[
    ("뇌 (Brain)", 40.0, 80.0),
    ("복부 (Abdomen)", 40.0, 400.0),
    ("폐 (Lung)", -600.0, 1500.0),
    ("뼈 (Bone)", 500.0, 2000.0),
    ("종격동 (Mediastinum)", 50.0, 350.0),
    ("간 (Liver)", 60.0, 160.0),
];

#[derive(Clone, Copy, PartialEq, Eq)]
enum Tool {
    Cup(Kind),
    CupPair,
    CupEdit,
    WindowLevel,
    Pan,
    Zoom,
    Scroll,
    /// pick, move and delete measurements / annotations
    Select,
    /// magnifying glass ("Magnify Glass Size" in PacsPlus.ini)
    Magnify,
    Annot(AnnTool),
    /// partial erase of area ROIs with a round brush
    Erase,
}
/// An annotation being drawn.
struct Draft {
    tool: AnnTool,
    pts: Vec<Pos2>,
    /// angle: first arm drawn, waiting for the click that places the third point
    waiting: bool,
}

#[derive(Clone, PartialEq)]
struct TexSig {
    key: ImgKey,
    frame: u32,
    c: i64,
    w: i64,
    invert: bool,
}

struct View {
    series_uid: Option<String>,
    title: String,
    stack: Vec<(ImgKey, u32)>,
    locs: Vec<Option<f64>>,
    geoms: Vec<Option<Geom>>,
    frame_of_ref: String,
    index: usize,
    wl: Option<(f64, f64)>,
    invert: bool,
    rotate: u8,
    flip_h: bool,
    flip_v: bool,
    zoom: f32,
    pan: Vec2,
    texture: Option<TextureHandle>,
    tex_sig: Option<TexSig>,
    playing: bool,
    last_step: f64,
    scroll_accum: f32,
    draft: Option<Draft>,
    cup_input: Option<(AKey, Vec<Pos2>)>,
    marker_drag: Option<(AKey, u64, Kind, usize)>,
    repair: Option<Kind>,
    moving: bool,
    last_drag_img: Option<Pos2>,
    last_rect: Rect,
    last_dims: (u32, u32),
    modality: String,
    last_image: Option<Arc<Image>>,
}

impl Default for View {
    fn default() -> Self {
        View {
            series_uid: None,
            title: String::new(),
            stack: vec![],
            locs: vec![],
            geoms: vec![],
            frame_of_ref: String::new(),
            index: 0,
            wl: None,
            invert: false,
            rotate: 0,
            flip_h: false,
            flip_v: false,
            zoom: 1.0,
            pan: Vec2::ZERO,
            texture: None,
            tex_sig: None,
            playing: false,
            last_step: 0.0,
            scroll_accum: 0.0,
            draft: None,
            cup_input: None,
            marker_drag: None,
            repair: None,
            moving: false,
            last_drag_img: None,
            last_rect: Rect::NOTHING,
            last_dims: (1, 1),
            modality: String::new(),
            last_image: None,
        }
    }
}

// Use a screen-space radius so zoom, flips, rotation and pixel aspect do not change hit tolerance.
fn cup_point_at(pts: &[Pos2], pointer: Pos2, screen: impl Fn(Pos2) -> Pos2) -> Option<usize> {
    pts.iter()
        .enumerate()
        .map(|(i, &p)| (i, screen(p).distance_sq(pointer)))
        .filter(|(_, d)| *d <= 9. * 9.)
        .min_by(|a, b| a.1.total_cmp(&b.1))
        .map(|(i, _)| i)
}

impl View {
    fn zoom_at(&mut self, pane: Rect, anchor: Pos2, factor: f32) {
        if !factor.is_finite() || factor <= 0. {
            return;
        }
        let next = (self.zoom * factor).clamp(0.05, 40.);
        // Keep the image point under the anchor fixed, including when already panned.
        self.pan += (anchor - (pane.center() + self.pan)) * (1. - next / self.zoom);
        self.zoom = next;
    }

    fn display_dims(&self, w: u32, h: u32) -> (f32, f32) {
        let ratio = self
            .last_image
            .as_ref()
            .and_then(|im| im.pixel_spacing)
            .filter(|&(y, x)| y > 0. && x > 0. && y.is_finite() && x.is_finite())
            .map_or(1., |(y, x)| (y / x) as f32);
        let (w, h) = (w as f32, h as f32 * ratio);
        if self.rotate % 2 == 1 {
            (h, w)
        } else {
            (w, h)
        }
    }
    fn reset_view(&mut self) {
        self.wl = None;
        self.invert = false;
        self.rotate = 0;
        self.flip_h = false;
        self.flip_v = false;
        self.zoom = 1.0;
        self.pan = Vec2::ZERO;
    }
    fn current(&self) -> Option<&(ImgKey, u32)> {
        self.stack.get(self.index)
    }
    fn step(&mut self, d: i64) {
        if self.stack.is_empty() {
            return;
        }
        let n = self.stack.len() as i64;
        self.index = (self.index as i64 + d).clamp(0, n - 1) as usize;
    }
}

pub struct ViewerApp {
    hip: cups::State,
    updates: crate::updates::Updates,
    lib: Library,
    dec: Decoder,
    views: Vec<View>,
    rows: usize,
    cols: usize,
    active: usize,
    tool: Tool,
    show_tags: bool,
    tag_filter: String,
    show_problems: bool,
    errors_only: bool,
    show_overlay: bool,
    sync_scroll: bool,
    show_refs: bool,
    show_ref_bounds: bool,
    sync_wl: bool,
    sync_zoom: bool,
    annots: Store,
    show_annots: bool,
    text_prompt: Option<(AKey, Pos2, String)>,
    show_help: bool,
    export_req: Option<(Rect, PathBuf)>,
    /// command line: series (by description text) to show in panes 1, 2, ... once read
    pub pick: Vec<String>,
    pub start_tab: Option<u8>,
    cine_fps: f32,
    thumbs: HashMap<String, TextureHandle>,
    screenshot: Option<PathBuf>,
    frame_count: u64,
    shot_requested: bool,
    shot_ready_at: u64,
    recent: Vec<String>,
    message: String,
    font_ok: bool,
    /// eraser brush radius, mm
    erase_mm: f32,
    erase_selected_only: bool,
    ribbon_tab: RibbonTab,
    ribbon_collapsed: bool,
    /// paths sent by copies of the program started from Explorer
    pub inbox: Option<crate::single::Inbox>,
    /// file clicked in Explorer: its series is shown at that image once read
    pub focus_file: Option<PathBuf>,
    nav: nav::NavState,
}

/// Band outlines around a vertebra ROI (image pixel coordinates).
struct BandOutline {
    /// outline of each distance-band edge
    rings: Vec<Vec<[Pos2; 2]>>,
}

fn install_fonts(ctx: &egui::Context) -> bool {
    let mut fonts = egui::FontDefinitions::default();
    let candidates = [
        "C:\\Windows\\Fonts\\malgun.ttf",
        "C:\\Windows\\Fonts\\malgunsl.ttf",
        "/System/Library/Fonts/AppleSDGothicNeo.ttc",
        "/usr/share/fonts/truetype/nanum/NanumGothic.ttf",
    ];
    for c in candidates {
        if let Ok(bytes) = std::fs::read(c) {
            fonts.font_data.insert("korean".into(), egui::FontData::from_owned(bytes));
            for fam in [egui::FontFamily::Proportional, egui::FontFamily::Monospace] {
                fonts.families.entry(fam).or_default().push("korean".into());
            }
            ctx.set_fonts(fonts);
            return true;
        }
    }
    false
}

impl ViewerApp {
    pub fn new(
        cc: &eframe::CreationContext<'_>,
        open: Vec<PathBuf>,
        screenshot: Option<PathBuf>,
        layout: (usize, usize),
        active: usize,
    ) -> Self {
        let ctx = cc.egui_ctx.clone();
        let font_ok = install_fonts(&ctx);
        let mut visuals = egui::Visuals::dark();
        visuals.panel_fill = Color32::from_rgb(28, 31, 36);
        visuals.window_fill = Color32::from_rgb(34, 38, 44);
        visuals.extreme_bg_color = Color32::from_rgb(16, 18, 21);
        visuals.selection.bg_fill = Color32::from_rgb(40, 104, 170);
        ctx.set_theme(egui::Theme::Dark);
        ctx.set_visuals_of(egui::Theme::Dark, visuals);
        let recent = if screenshot.is_none() {
            cc.storage
                .and_then(|s| eframe::get_value::<Vec<String>>(s, "recent"))
                .unwrap_or_default()
        } else {
            vec![]
        };
        let mut app = ViewerApp {
            hip: Default::default(),
            updates: Default::default(),
            lib: Library::with_demo(),
            dec: Decoder::new(ctx.clone()),
            views: (0..4).map(|_| View::default()).collect(),
            rows: 1,
            cols: 1,
            active: 0,
            tool: Tool::WindowLevel,
            show_tags: false,
            tag_filter: String::new(),
            show_problems: false,
            errors_only: false,
            show_overlay: true,
            sync_scroll: true,
            show_refs: true,
            show_ref_bounds: true,
            sync_wl: false,
            sync_zoom: false,
            annots: Store::default(),
            show_annots: true,
            text_prompt: None,
            show_help: false,
            export_req: None,
            pick: vec![],
            start_tab: None,
            cine_fps: 10.0,
            thumbs: HashMap::new(),
            screenshot,
            frame_count: 0,
            shot_requested: false,
            shot_ready_at: 0,
            recent,
            message: String::new(),
            font_ok,
            erase_mm: 3.0,
            erase_selected_only: false,
            ribbon_tab: RibbonTab::Home,
            ribbon_collapsed: false,
            inbox: None,
            focus_file: None,
            nav: nav::NavState::from_env(),
        };
        if screenshot_mode_off(&app) {
            if let Some(st) = cc.storage {
                app.ribbon_tab = RibbonTab::from_u8(eframe::get_value::<u8>(st, "ribbon_tab").unwrap_or(0));
                app.ribbon_collapsed = eframe::get_value::<bool>(st, "ribbon_collapsed").unwrap_or(false);
                app.nav.mode = nav::NavMode::from_u8(eframe::get_value::<u8>(st, "nav_mode").unwrap_or(0));
                app.nav.order = nav::NavOrder::from_u8(eframe::get_value::<u8>(st, "nav_order").unwrap_or(0));
            }
        }
        if let Some(r) = app.lib.all_series().first().copied() {
            app.assign(0, r);
            app.views[0].index = app.views[0].stack.len() / 2;
        }
        if app.screenshot.is_some() && open.is_empty() {
            // the screenshot check shows the practice image with one of each measurement
            if let Some(k) = app.views[0].current().cloned() {
                app.annots
                    .add(k.clone(), Shape::Line(Pos2::new(60.0, 60.0), Pos2::new(196.0, 60.0)));
                app.annots
                    .add(k.clone(), Shape::Ellipse(Pos2::new(95.0, 165.0), Pos2::new(160.0, 215.0)));
                app.annots.add(
                    k.clone(),
                    Shape::Angle(Pos2::new(70.0, 120.0), Pos2::new(110.0, 95.0), Pos2::new(150.0, 125.0)),
                );
                app.annots
                    .add(k.clone(), Shape::Rect(Pos2::new(150.0, 70.0), Pos2::new(190.0, 100.0)));
                app.annots
                    .add(k, Shape::Text(Pos2::new(30.0, 240.0), tr!("예시 주석", "Example").into()));
                app.annots.selected = None;
            }
        }
        app.rows = layout.0;
        app.cols = layout.1;
        app.active = active.min(layout.0 * layout.1 - 1);
        if !open.is_empty() {
            app.open_paths(open, &ctx);
        }
        app
    }

    fn open_paths(&mut self, paths: Vec<PathBuf>, ctx: &egui::Context) {
        let (archives, paths): (Vec<_>, Vec<_>) = paths
            .into_iter()
            .partition(|p| p.extension().is_some_and(|e| e.eq_ignore_ascii_case("hip")));
        if !archives.is_empty() {
            self.hip.open(archives);
        } else if !paths.is_empty() {
            self.hip.review = false;
        }
        if paths.is_empty() {
            return;
        }
        for p in &paths {
            let dir = if p.is_dir() {
                p.clone()
            } else {
                p.parent().map(|x| x.to_path_buf()).unwrap_or_default()
            };
            let s = dir.display().to_string();
            if !s.is_empty() && self.screenshot.is_none() {
                self.recent.retain(|r| r != &s);
                self.recent.insert(0, s);
                self.recent.truncate(10);
            }
        }
        self.message = trf!("{}개 경로를 읽는 중...", "Reading {} paths...", paths.len());
        if paths.len() == 1 && paths[0].is_file() {
            self.focus_file = Some(paths[0].clone());
        }
        self.lib.scan(paths, ctx.clone());
    }

    fn assign(&mut self, vi: usize, r: SeriesRef) {
        let Some(series) = self.lib.series(r) else { return };
        let study = self.lib.study(r);
        let v = &mut self.views[vi];
        let same = v.series_uid.as_deref() == Some(series.uid.as_str());
        v.series_uid = Some(series.uid.clone());
        v.modality = series.modality.clone();
        v.stack = series.stack();
        v.geoms = series.stack_geoms();
        v.frame_of_ref = series.frame_of_ref();
        v.locs = series
            .items
            .iter()
            .flat_map(|it| std::iter::repeat(it.slice).take(it.frames.max(1) as usize))
            .collect();
        v.title = format!(
            "{}{}{}",
            series.number.map(|n| format!("Se {n}  ")).unwrap_or_default(),
            if series.desc.is_empty() {
                series.modality.clone()
            } else {
                series.desc.clone()
            },
            study
                .map(|s| if s.desc.is_empty() {
                    String::new()
                } else {
                    format!("  ·  {}", s.desc)
                })
                .unwrap_or_default()
        );
        if !same {
            v.index = 0;
            v.reset_view();
            v.tex_sig = None;
            v.playing = false;
            v.draft = None;
        }
        if v.index >= v.stack.len() {
            v.index = v.stack.len().saturating_sub(1);
        }
    }

    fn find_series(&self, uid: &str) -> Option<SeriesRef> {
        self.lib
            .all_series()
            .into_iter()
            .find(|r| self.lib.series(*r).map(|s| s.uid == uid).unwrap_or(false))
    }

    /// After the library changed, keep every view pointing at the same series and image.
    fn refresh_views(&mut self) {
        for vi in 0..self.views.len() {
            let Some(uid) = self.views[vi].series_uid.clone() else { continue };
            match self.find_series(&uid) {
                Some(r) => {
                    let cur = self.views[vi].current().cloned();
                    self.assign(vi, r);
                    if let Some(cur) = cur {
                        if let Some(i) = self.views[vi].stack.iter().position(|k| *k == cur) {
                            self.views[vi].index = i;
                        }
                    }
                }
                None => {
                    self.views[vi] = View::default();
                }
            }
        }
        // fill empty views with series nobody is showing yet
        let shown: Vec<String> = self.views.iter().filter_map(|v| v.series_uid.clone()).collect();
        let mut free: Vec<SeriesRef> = self
            .lib
            .all_series()
            .into_iter()
            .filter(|r| self.lib.series(*r).map(|s| !shown.contains(&s.uid)).unwrap_or(false))
            .collect();
        free.reverse();
        let visible = self.rows * self.cols;
        for vi in 0..visible {
            if self.views[vi].series_uid.is_none() {
                if let Some(r) = free.pop() {
                    self.assign(vi, r);
                }
            }
        }
    }

    fn current_image(&self, vi: usize) -> Option<Arc<Image>> {
        let v = &self.views[vi];
        let (key, _) = v.current()?;
        match self.dec.peek(key) {
            Some(Entry::Ready(img)) => Some(img),
            _ => None,
        }
    }

    /// Move the other panes to the same position as pane `src`.
    /// Only panes whose images lie in the same direction (parallel planes, same frame of
    /// reference) follow; an axial scroll no longer moves a sagittal or coronal series.
    fn sync_from(&mut self, src: usize) {
        if !self.sync_scroll {
            return;
        }
        let src_geom = self.views[src].geoms.get(self.views[src].index).copied().flatten();
        let src_for = self.views[src].frame_of_ref.clone();
        let src_loc = self.views[src].locs.get(self.views[src].index).copied().flatten();
        let visible = self.rows * self.cols;
        for vi in 0..visible {
            if vi == src || self.views[vi].stack.is_empty() {
                continue;
            }
            let v = &mut self.views[vi];
            match src_geom {
                Some(sg) => {
                    if !src_for.is_empty() && !v.frame_of_ref.is_empty() && v.frame_of_ref != src_for {
                        continue;
                    }
                    let cur = v.geoms.get(v.index).copied().flatten();
                    if let Some(i) = sync_target_from(&sg, cur.as_ref(), Some(v.index), &v.geoms) {
                        v.index = i;
                    }
                }
                None => {
                    // no geometry in the files: fall back to slice location, only for panes
                    // that have no geometry either
                    let Some(loc) = src_loc else { continue };
                    if v.geoms.iter().any(|g| g.is_some()) {
                        continue;
                    }
                    let best = v
                        .locs
                        .iter()
                        .enumerate()
                        .filter_map(|(i, l)| l.map(|l| (i, (l - loc).abs())))
                        .min_by(|a, b| a.1.partial_cmp(&b.1).unwrap_or(std::cmp::Ordering::Equal));
                    if let Some((i, _)) = best {
                        v.index = i;
                    }
                }
            }
        }
    }

    fn save_report(&mut self) {
        let Some(path) = rfd::FileDialog::new()
            .set_file_name(tr!("dicom-문제목록.txt", "dicom-issues.txt"))
            .add_filter(tr!("텍스트", "Text"), &["txt"])
            .save_file()
        else {
            return;
        };
        let mut s = trf!(
            "DICOMcraft Ortho 문제 목록\n읽은 영상 파일: {}  실패: {}  건너뜀(DICOM 아님): {}\n\n",
            "DICOMcraft Ortho report\nImages {}  Failed {}  Skipped {}\n\n",
            self.lib.ok_files,
            self.lib.failed_files,
            self.lib.skipped
        );
        for p in &self.lib.problems {
            let kind = match p.kind {
                ProblemKind::Error => tr!("오류", "Error"),
                ProblemKind::Warning => tr!("주의", "Warning"),
                ProblemKind::Info => tr!("정보", "Info"),
            };
            s += &format!("[{kind}] {}\n    {}\n", p.path, p.reason);
        }
        self.message = match std::fs::write(&path, s) {
            Ok(_) => trf!("보고서를 저장했습니다: {}", "Saved report {}", path.display()),
            Err(e) => trf!("보고서를 저장하지 못했습니다: {e}", "Report failed {e}"),
        };
    }

    // -----------------------------------------------------------------------------------------
    // UI parts
    // -----------------------------------------------------------------------------------------

    // ---------------------------------------------------------------------------------------
    // Commands shared by the menu bar, the tool bar, the context menu and the keyboard
    // ---------------------------------------------------------------------------------------

    fn cmd_open_files(&mut self, ctx: &egui::Context) {
        if let Some(files) = rfd::FileDialog::new()
            .add_filter("DICOM", &["dcm", "dicom", "ima", "dic"])
            .add_filter(tr!("모든 파일", "All files"), &["*"])
            .pick_files()
        {
            self.open_paths(files, ctx);
        }
    }

    fn cmd_open_folder(&mut self, ctx: &egui::Context) {
        if let Some(dir) = rfd::FileDialog::new().pick_folder() {
            self.open_paths(vec![dir], ctx);
        }
    }

    fn cmd_close_all(&mut self) {
        self.hip.clear();
        self.lib.clear();
        self.dec.clear();
        self.thumbs.clear();
        // ROIs stay (they are kept between sessions and shown again when the files are reopened)
        self.annots.reset_session();
        self.text_prompt = None;
        self.focus_file = None;
        for v in &mut self.views {
            *v = View::default();
        }
        self.nav.timeline = false;
        self.nav.custom.clear();
        self.message = tr!("모든 영상을 닫았습니다.", "Closed all images.").into();
    }

    fn set_layout(&mut self, r: usize, c: usize) {
        self.rows = r;
        self.cols = c;
        if self.active >= r * c {
            self.active = 0;
        }
        self.refresh_views();
    }

    fn cmd_auto_wl(&mut self) {
        let a = self.active;
        if let Some(img) = self.current_image(a) {
            let fi = self.views[a].current().map(|c| c.1).unwrap_or(0) as usize;
            if let Some(f) = img.frames.get(fi).or(img.frames.first()) {
                self.views[a].wl = Some(render::auto_window_percentile(f));
            }
        }
    }

    fn cmd_fit(&mut self) {
        let a = self.active;
        self.views[a].zoom = 1.0;
        self.views[a].pan = Vec2::ZERO;
    }

    /// One image pixel = one screen pixel.
    fn cmd_one_to_one(&mut self, ctx: &egui::Context) {
        let a = self.active;
        let v = &self.views[a];
        let (w, h) = v.last_dims;
        let (dw, dh) = v.display_dims(w, h);
        if v.last_rect.width() > 0.0 && dw > 0.0 && dh > 0.0 {
            let fit = (v.last_rect.width() / dw).min(v.last_rect.height() / dh);
            let ppp = ctx.pixels_per_point();
            self.views[a].zoom = (1.0 / (fit * ppp)).clamp(0.05, 40.0);
        }
    }

    fn current_akey(&self, vi: usize) -> Option<AKey> {
        self.views[vi].current().cloned()
    }

    fn series_akeys(&self, vi: usize) -> Vec<AKey> {
        self.views[vi].stack.clone()
    }

    fn cmd_delete_selected(&mut self) {
        for v in &mut self.views {
            v.cup_input = None;
        }
        if self.annots.delete_selected() {
            self.message = tr!("선택한 측정/주석을 지웠습니다. (되돌리기: Ctrl+Z)", "Deleted selection (Ctrl+Z)").into();
        } else {
            self.message = tr!(
                "선택된 측정/주석이 없습니다. [선택] 도구로 먼저 눌러 고르세요.",
                "Select an annotation first."
            )
            .into();
        }
    }

    fn cmd_delete_image(&mut self) {
        self.views[self.active].cup_input = None;
        if let Some(k) = self.current_akey(self.active) {
            let n = self.annots.clear_image(&k);
            self.message = trf!(
                "현재 영상의 측정/주석 {n}개를 지웠습니다. (되돌리기: Ctrl+Z)",
                "Deleted {n} annotations on image (Ctrl+Z)"
            );
        }
    }

    fn cmd_delete_series(&mut self) {
        for v in &mut self.views {
            v.cup_input = None;
        }
        let keys = self.series_akeys(self.active);
        let n = self.annots.clear_keys(&keys);
        self.message = trf!("현재 시리즈의 측정/주석 {n}개를 지웠습니다.", "Deleted {n} annotations in series.");
    }

    fn cmd_delete_all(&mut self) {
        for v in &mut self.views {
            v.cup_input = None;
        }
        let keys: Vec<AKey> = self
            .lib
            .all_series()
            .into_iter()
            .filter_map(|r| self.lib.series(r))
            .flat_map(|series| series.stack())
            .collect();
        let n = self.annots.clear_keys(&keys);
        self.message = trf!(
            "열려 있는 영상의 측정/주석 {n}개를 지웠습니다. (되돌리기: Ctrl+Z)",
            "Deleted {n} annotations (Ctrl+Z)"
        );
    }

    fn cmd_undo(&mut self) {
        for v in &mut self.views {
            v.cup_input = None;
        }
        if self.annots.undo() {
            self.message = tr!("측정/주석을 한 단계 되돌렸습니다.", "Undid annotation edit.").into();
        }
    }

    fn cmd_duplicate(&mut self) {
        if self
            .annots
            .selected
            .as_ref()
            .and_then(|(k, id)| self.annots.get(k, *id))
            .is_some_and(|a| matches!(a.shape, Shape::Cup(_)))
        {
            self.message = tr!("Cup 측정은 다른 영상에 복사할 수 없습니다.", "Cup measurements are image-specific.").into();
            return;
        }
        let keys = self.series_akeys(self.active);
        let n = self.annots.duplicate_selected(&keys);
        self.message = if n > 0 {
            trf!(
                "선택한 측정/주석을 시리즈의 다른 영상 {n}장에 복사했습니다.",
                "Copied to {n} images."
            )
        } else {
            tr!("복사할 선택 항목이 없습니다.", "No selection to copy.").into()
        };
    }

    fn cmd_export_view(&mut self, ctx: &egui::Context) {
        let rect = self.views[self.active].last_rect;
        if rect.width() <= 0.0 {
            return;
        }
        if let Some(path) = rfd::FileDialog::new()
            .set_file_name(tr!("영상.png", "image.png"))
            .add_filter(tr!("PNG 그림", "PNG image"), &["png"])
            .save_file()
        {
            self.export_req = Some((rect, path));
            ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot);
        }
    }

    fn cmd_save_tags(&mut self) {
        let Some(img) = self.current_image(self.active) else { return };
        let Some(path) = rfd::FileDialog::new()
            .set_file_name(tr!("dicom-태그.txt", "dicom-tags.txt"))
            .add_filter(tr!("텍스트", "Text"), &["txt"])
            .save_file()
        else {
            return;
        };
        let mut s = String::new();
        for t in &img.tags {
            s += &format!("{}{} {} {} = {}\n", "  ".repeat(t.depth), t.tag, t.vr, t.name, t.value);
        }
        self.message = match std::fs::write(&path, s) {
            Ok(_) => trf!("태그를 저장했습니다: {}", "Saved tags {}", path.display()),
            Err(e) => trf!("태그를 저장하지 못했습니다: {e}", "Tag save failed {e}"),
        };
    }

    fn commit_markers(&mut self, key: &AKey, g: u64, kind: Kind, pts: &[Pos2], spacing: Option<(f64, f64)>) -> bool {
        if pts.iter().enumerate().any(|(i, a)| pts[..i].iter().any(|b| a.distance(*b) < 0.01)) { return false; }
        let Some(mut fit) = Cup::fit(kind, pts, spacing) else { return false };
        fit.group = g;
        self.annots.put_cup(key.clone(), fit);
        self.annots.selected = None;
        self.clear_cup_notice();
        self.message = tr!("마커 수정 완료 · Ctrl+Z 되돌리기", "Markers updated · Ctrl+Z to undo").into();
        true
    }

    fn set_tool(&mut self, t: Tool) {
        self.tool = t;
        for v in &mut self.views {
            v.marker_drag = None;
            v.repair = None;
        }
        if matches!(t, Tool::Cup(_) | Tool::CupPair | Tool::CupEdit) {
            self.show_annots = true;
            self.annots.selected = None;
        }
        for v in &mut self.views {
            v.cup_input = None;
            if matches!(t, Tool::Cup(_) | Tool::CupPair | Tool::CupEdit) {
                v.playing = false;
            }
            v.draft = None;
        }
    }

    fn problems_panel(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading(tr!("문제 목록", "Issues"));
            ui.label(trf!(
                "읽은 영상 파일 {} · 실패 {} · DICOM 아님(건너뜀) {}",
                "Images {} · Failed {} · Skipped {}",
                self.lib.ok_files,
                self.lib.failed_files,
                self.lib.skipped
            ));
            ui.checkbox(&mut self.errors_only, tr!("오류만 보기", "Errors only"));
            if ui.button(tr!("💾 보고서 저장...", "Save report...")).clicked() {
                self.save_report();
            }
            if ui.button(tr!("목록 비우기", "Clear list")).clicked() {
                self.lib.problems.clear();
            }
        });
        ui.label(
            RichText::new(tr!("원본 프로그램은 읽지 못한 파일을 대체 그림(default.dcm)으로 바꿔 보여줘서 원인을 알 수 없었습니다. 여기서는 파일마다 이유를 보여줍니다.","This report shows why individual files could not be opened."))
                .small()
                .weak(),
        );
        ui.separator();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            egui::Grid::new("problems").striped(true).num_columns(3).show(ui, |ui| {
                for p in &self.lib.problems {
                    if self.errors_only && p.kind != ProblemKind::Error {
                        continue;
                    }
                    let (txt, col) = match p.kind {
                        ProblemKind::Error => (tr!("오류", "Error"), Color32::from_rgb(255, 110, 100)),
                        ProblemKind::Warning => (tr!("주의", "Warning"), Color32::from_rgb(240, 200, 90)),
                        ProblemKind::Info => (tr!("정보", "Info"), Color32::from_rgb(150, 190, 230)),
                    };
                    ui.label(RichText::new(txt).color(col).strong());
                    ui.label(RichText::new(&p.path).small());
                    ui.label(&p.reason);
                    ui.end_row();
                }
            });
            if self.lib.problems.is_empty() {
                ui.label(tr!("문제가 없습니다.", "No issues."));
            }
        });
    }

    fn tags_window(&mut self, ctx: &egui::Context) {
        let img = self.current_image(self.active);
        let mut open = self.show_tags;
        egui::Window::new(tr!("DICOM 태그", "DICOM tags"))
            .open(&mut open)
            .default_size([620.0, 520.0])
            .show(ctx, |ui| {
                let Some(img) = img else {
                    ui.label(tr!("선택된 화면에 영상이 없습니다.", "No image in active pane."));
                    return;
                };
                ui.horizontal(|ui| {
                    ui.label(tr!("찾기:", "Find"));
                    ui.text_edit_singleline(&mut self.tag_filter);
                    ui.label(trf!(
                        "전송 구문: {}",
                        "Transfer syntax {}",
                        crate::dicom_load::ts_name(&img.transfer_syntax)
                    ));
                });
                if !img.notes.is_empty() {
                    for n in &img.notes {
                        ui.label(RichText::new(format!("⚠ {n}")).color(Color32::from_rgb(240, 200, 90)));
                    }
                }
                ui.separator();
                let f = self.tag_filter.to_lowercase();
                egui::ScrollArea::both().auto_shrink([false, false]).show(ui, |ui| {
                    egui::Grid::new("tags").striped(true).num_columns(4).show(ui, |ui| {
                        for t in &img.tags {
                            if !f.is_empty()
                                && !t.name.to_lowercase().contains(&f)
                                && !t.tag.to_lowercase().contains(&f)
                                && !t.value.to_lowercase().contains(&f)
                            {
                                continue;
                            }
                            let indent = "    ".repeat(t.depth);
                            ui.label(RichText::new(format!("{indent}{}", t.tag)).monospace());
                            ui.label(RichText::new(&t.vr).monospace().weak());
                            ui.label(&t.name);
                            ui.label(&t.value);
                            ui.end_row();
                        }
                    });
                });
            });
        self.show_tags = open;
    }

    fn keyboard(&mut self, ctx: &egui::Context) {
        if self.hip.review || ctx.wants_keyboard_input() || self.screenshot.is_some() {
            return;
        }
        let (del, undo, esc, open, save, fit, help, tool_key) = ctx.input(|i| {
            let cmd = i.modifiers.command;
            let tool_key = if cmd {
                None
            } else if i.key_pressed(Key::W) {
                Some(Tool::WindowLevel)
            } else if i.key_pressed(Key::P) {
                Some(Tool::Pan)
            } else if i.key_pressed(Key::Z) {
                Some(Tool::Zoom)
            } else if i.key_pressed(Key::M) {
                Some(Tool::Magnify)
            } else if i.key_pressed(Key::S) {
                Some(Tool::Select)
            } else if i.key_pressed(Key::L) {
                Some(Tool::Annot(AnnTool::Line))
            } else if i.key_pressed(Key::G) {
                Some(Tool::Annot(AnnTool::Angle))
            } else if i.key_pressed(Key::B) {
                Some(Tool::Annot(AnnTool::Rect))
            } else if i.key_pressed(Key::E) {
                Some(Tool::Annot(AnnTool::Ellipse))
            } else if i.key_pressed(Key::T) {
                Some(Tool::Annot(AnnTool::Text))
            } else if i.key_pressed(Key::D) {
                Some(Tool::Annot(AnnTool::Freehand))
            } else if i.key_pressed(Key::X) {
                Some(Tool::Erase)
            } else if i.key_pressed(Key::C) {
                Some(Tool::Annot(AnnTool::Cobb))
            } else {
                None
            };
            (
                i.key_pressed(Key::Delete) || i.key_pressed(Key::Backspace),
                cmd && i.key_pressed(Key::Z),
                i.key_pressed(Key::Escape),
                cmd && i.key_pressed(Key::O),
                cmd && i.key_pressed(Key::S),
                !cmd && i.key_pressed(Key::F),
                i.key_pressed(Key::F1),
                tool_key,
            )
        });
        if ctx.input(|i| i.modifiers.command && i.key_pressed(Key::T)) && !self.lib.patients.is_empty() {
            let on = !self.nav.timeline;
            self.nav_set_timeline(on);
        }
        if del || undo {
            let vi = self.active;
            let repairing = self.views[vi].repair.take().is_some();
            if repairing { self.views[vi].cup_input = None; }
            let mut handled = repairing || self.tool == Tool::CupPair && self.views[vi].cup_input.take().is_some();
            if let Tool::Cup(kind) = self.tool {
                let key = self.current_akey(vi);
                let group = key.as_ref().and_then(|k| self.hip.selected(k)).unwrap_or(0);
                let spacing = self.views[vi].last_image.as_ref().and_then(|im| im.pixel_spacing);
                if let Some((k, pts)) = &mut self.views[vi].cup_input {
                    if key.as_ref() == Some(k) && !pts.is_empty() {
                        let committed = self
                            .annots
                            .list(k)
                            .iter()
                            .any(|a| matches!(&a.shape,Shape::Cup(c) if c.group==group && c.kind==kind && c.points.len()==pts.len() && c.marks()==*pts));
                        if undo
                            && self
                                .annots
                                .list(k)
                                .iter()
                                .any(|a| matches!(&a.shape,Shape::Cup(c) if c.group==group && c.kind==kind))
                        {
                            if committed {
                                self.annots.undo();
                            }
                            self.views[vi].cup_input = None;
                            handled = true;
                        } else if !committed || ctx.input(|i| i.key_pressed(Key::Backspace)) {
                            pts.pop();
                            if committed {
                                if let Some(mut c) = Cup::fit(kind, pts, spacing) {
                                    c.group = group;
                                    self.annots.put_cup(k.clone(), c);
                                }
                            }
                            handled = true;
                        }
                    }
                }
            }
            if !handled {
                self.views[vi].cup_input = None;
                if undo {
                    self.cmd_undo();
                } else {
                    self.cmd_delete_selected();
                }
            }
        }
        if esc {
            if matches!(self.tool, Tool::Cup(_) | Tool::CupPair | Tool::CupEdit) {
                self.clear_cup_notice();
                self.set_tool(Tool::Select);
            }
            for v in &mut self.views {
                v.draft = None;
            }
            self.annots.selected = None;
        }
        if open {
            self.cmd_open_files(ctx);
        }
        if save {
            self.cmd_export_view(ctx);
        }
        if fit {
            self.cmd_fit();
        }
        if help {
            self.show_help = true;
        }
        if let Some(t) = tool_key {
            self.set_tool(t);
        }
        let a = self.active;
        let (up, down, pgup, pgdn, home, end, inv, reset, auto, space, nums) = ctx.input(|i| {
            (
                i.key_pressed(Key::ArrowUp) || i.key_pressed(Key::ArrowLeft),
                i.key_pressed(Key::ArrowDown) || i.key_pressed(Key::ArrowRight),
                i.key_pressed(Key::PageUp),
                i.key_pressed(Key::PageDown),
                i.key_pressed(Key::Home),
                i.key_pressed(Key::End),
                !i.modifiers.command && i.key_pressed(Key::I),
                !i.modifiers.command && i.key_pressed(Key::R),
                !i.modifiers.command && i.key_pressed(Key::A),
                i.key_pressed(Key::Space),
                [Key::Num1, Key::Num2, Key::Num3, Key::Num4, Key::Num5, Key::Num6].map(|k| i.key_pressed(k)),
            )
        });
        let before = self.views[a].index;
        if up {
            self.views[a].step(-1);
        }
        if down {
            self.views[a].step(1);
        }
        if pgup {
            self.views[a].step(-10);
        }
        if pgdn {
            self.views[a].step(10);
        }
        if home {
            self.views[a].index = 0;
        }
        if end {
            self.views[a].index = self.views[a].stack.len().saturating_sub(1);
        }
        if self.views[a].index != before {
            self.sync_from(a);
        }
        if inv {
            self.views[a].invert = !self.views[a].invert;
        }
        if reset {
            self.views[a].reset_view();
        }
        if auto {
            if let Some(img) = self.current_image(a) {
                let fi = self.views[a].current().map(|c| c.1).unwrap_or(0) as usize;
                if let Some(f) = img.frames.get(fi) {
                    self.views[a].wl = Some(render::auto_window_percentile(f));
                }
            }
        }
        if space {
            self.views[a].playing = !self.views[a].playing;
        }
        for (i, pressed) in nums.iter().enumerate() {
            if *pressed {
                if let Some((_, c, w)) = PRESETS.get(i) {
                    self.views[a].wl = Some((*c, *w));
                }
            }
        }
    }

    fn view_pane(&mut self, ui: &mut egui::Ui, vi: usize, rect: Rect) {
        let id = egui::Id::new(("view", vi));
        let resp = ui.interact(rect, id, Sense::click_and_drag());
        let painter = ui.painter_at(rect);
        painter.rect_filled(rect, 0.0, Color32::BLACK);
        let is_active = vi == self.active;
        if resp.clicked() || resp.drag_started() || resp.secondary_clicked() {
            if self.active != vi && matches!(self.tool, Tool::Cup(_) | Tool::CupPair | Tool::CupEdit) {
                self.set_tool(Tool::Select);
            }
            self.active = vi;
        }

        // cine
        let now = ui.input(|i| i.time);
        if self.views[vi].playing && self.views[vi].stack.len() > 1 {
            let dt = 1.0 / self.cine_fps.max(1.0) as f64;
            if now - self.views[vi].last_step >= dt {
                let v = &mut self.views[vi];
                v.index = (v.index + 1) % v.stack.len();
                v.last_step = now;
                self.sync_from(vi);
            }
            ui.ctx().request_repaint();
        }

        let Some((key, frame_no)) = self.views[vi].current().cloned() else {
            painter.text(
                rect.center(),
                Align2::CENTER_CENTER,
                tr!("왼쪽 목록에서 시리즈를 고르세요", "Select a series on the left"),
                FontId::proportional(15.0),
                Color32::GRAY,
            );
            draw_border(&painter, rect, is_active);
            return;
        };

        // prefetch neighbours
        let entry = self.dec.get(&key, true);
        for d in [1i64, -1, 2, -2, 3, 4] {
            let j = self.views[vi].index as i64 + d;
            if j >= 0 {
                if let Some((k, _)) = self.views[vi].stack.get(j as usize) {
                    if *k != key {
                        self.dec.get(k, false);
                    }
                }
            }
        }

        let img = match entry {
            Entry::Ready(img) => img,
            Entry::Loading => {
                // keep showing the previous picture while the next one loads (no flicker)
                if let (Some(tex), Some(_)) = (&self.views[vi].texture, &self.views[vi].last_image) {
                    let _ = tex;
                } else {
                    painter.text(
                        rect.center(),
                        Align2::CENTER_CENTER,
                        tr!("불러오는 중...", "Loading..."),
                        FontId::proportional(16.0),
                        Color32::LIGHT_GRAY,
                    );
                }
                if let Some(prev) = self.views[vi].last_image.clone() {
                    self.draw_image(ui, vi, rect, &prev, &resp, false);
                }
                self.draw_overlay(&painter, vi, rect, None);
                draw_border(&painter, rect, is_active);
                self.scroll_input(ui, vi, &resp);
                return;
            }
            Entry::Failed(reason) => {
                self.views[vi].last_image = None;
                self.error_card(ui, vi, rect, &key, &reason);
                self.draw_overlay(&painter, vi, rect, None);
                draw_border(&painter, rect, is_active);
                self.scroll_input(ui, vi, &resp);
                return;
            }
        };
        self.views[vi].last_image = Some(img.clone());
        let fi = (frame_no as usize).min(img.frames.len().saturating_sub(1));
        let frame = &img.frames[fi];
        self.views[vi].last_rect = rect;
        self.views[vi].last_dims = (frame.width, frame.height);
        let unit = if self.views[vi].modality == "CT" {
            annot::ValueUnit {
                label: "CT",
                suffix: "HU",
                scale: 1.0,
            }
        } else {
            annot::ValueUnit {
                label: "Pixel",
                suffix: "",
                scale: 1.0,
            }
        };
        let (mut c, mut w) = {
            self.views[vi]
                .wl
                .or(img.window)
                .unwrap_or_else(|| if img.is_color { (127.5, 255.0) } else { render::auto_window(frame) })
        };
        let invert = self.views[vi].invert ^ img.monochrome1;
        let sig = TexSig {
            key: key.clone(),
            frame: fi as u32,
            c: (c * 100.0) as i64,
            w: (w * 100.0) as i64,
            invert,
        };
        if self.views[vi].tex_sig.as_ref() != Some(&sig) || self.views[vi].texture.is_none() {
            let ci = render::render(frame, c, w, invert);
            match &mut self.views[vi].texture {
                Some(t) => t.set(ci, TextureOptions::LINEAR),
                None => self.views[vi].texture = Some(ui.ctx().load_texture(format!("view-{vi}"), ci, TextureOptions::LINEAR)),
            }
            self.views[vi].tex_sig = Some(sig);
        }

        let range = (frame.max - frame.min).max(1.0) as f64;
        let wl_speed = (range / 1024.0).max(0.25);
        let delta = resp.drag_delta();
        let primary = resp.dragged_by(PointerButton::Primary);
        let secondary = resp.dragged_by(PointerButton::Secondary);
        let middle = resp.dragged_by(PointerButton::Middle);
        if primary && self.tool == Tool::Zoom {
            if let Some(origin) = ui.input(|i| i.pointer.press_origin()) {
                self.active = vi;
                self.views[vi].zoom_at(rect, origin, (-delta.y * 0.01).exp());
            }
        }
        if let Some(anchor) = resp.hover_pos() {
            let factor = ui.input(|i| i.zoom_delta());
            if factor != 1. {
                self.active = vi;
                self.views[vi].zoom_at(rect, anchor, factor);
            }
        }
        if secondary || (primary && self.tool == Tool::WindowLevel) {
            w = (w + delta.x as f64 * wl_speed).max(1.0);
            c += delta.y as f64 * wl_speed;
            if delta != Vec2::ZERO {
                self.views[vi].wl = Some((c, w));
            }
        } else if middle || (primary && self.tool == Tool::Pan) {
            self.views[vi].pan += delta;
        } else if primary && self.tool == Tool::Scroll {
            self.views[vi].scroll_accum += delta.y;
            while self.views[vi].scroll_accum.abs() >= 8.0 {
                let s = self.views[vi].scroll_accum.signum();
                self.views[vi].step(s as i64);
                self.views[vi].scroll_accum -= s * 8.0;
                self.sync_from(vi);
            }
        }
        // measurements / annotations: draw, select, move
        let img_rect = self.draw_image(ui, vi, rect, &img, &resp, true);
        let akey: AKey = (key.clone(), fi as u32);
        if self.views[vi].cup_input.as_ref().is_some_and(|(k, _)| k != &akey) {
            self.views[vi].cup_input = None;
            self.views[vi].repair = None;
        }
        if self.active == vi
            && self
                .annots
                .selected
                .as_ref()
                .is_some_and(|(k, id)| k != &akey && self.annots.get(k, *id).is_some_and(|a| matches!(a.shape, Shape::Cup(_))))
        {
            self.annots.selected = None;
        }
        let scale_px = {
            let dw = if self.views[vi].rotate % 2 == 1 {
                frame.height
            } else {
                frame.width
            } as f32;
            (img_rect.width() / dw.max(1.0)).max(1e-3)
        };
        let tol = 8.0 / scale_px;
        let ptr_img = resp
            .interact_pointer_pos()
            .or(resp.hover_pos())
            .and_then(|p| self.screen_to_image(vi, img_rect, p, frame.width, frame.height));
        let ann_tool = match self.tool {
            Tool::Annot(t) => Some(t),
            _ => None,
        };
        let ratio = img
            .pixel_spacing
            .filter(|&(y, x)| x > 0. && y > 0.)
            .map_or(1., |(y, x)| (y / x) as f32);
        let shift = ui.input(|i| i.modifiers.shift);
        let snap = |t, a, p| {
            if shift {
                constrained(t, a, p, ratio, Vec2::new(frame.width as f32, frame.height as f32))
            } else {
                p
            }
        };
        let angle_pending = matches!(&self.views[vi].draft, Some(d) if d.waiting);
        let dims = (frame.width, frame.height);
        let erasing = self.tool == Tool::Erase;
        let (brush_rx, brush_ry) = {
            let (rs, cs) = img.pixel_spacing.unwrap_or((1.0, 1.0));
            (self.erase_mm / cs.max(1e-3) as f32, self.erase_mm / rs.max(1e-3) as f32)
        };
        if erasing {
            let only = if self.erase_selected_only {
                self.annots.selected.as_ref().filter(|(k, _)| *k == akey).map(|(_, id)| *id)
            } else {
                None
            };
            let has_rois = self.annots.list(&akey).iter().any(|a| annot::is_area(&a.shape));
            if has_rois && resp.clicked_by(PointerButton::Primary) {
                if let Some(p) = ptr_img {
                    self.annots.begin_edit(&akey);
                    self.annots.erase(&akey, p, brush_rx, brush_ry, dims, only);
                }
            }
            if has_rois && resp.drag_started_by(PointerButton::Primary) {
                let origin = ui.input(|i| i.pointer.press_origin());
                if let Some(start) = origin.and_then(|o| self.screen_to_image(vi, img_rect, o, frame.width, frame.height)) {
                    self.annots.begin_edit(&akey);
                    self.annots.erase(&akey, start, brush_rx, brush_ry, dims, only);
                    self.views[vi].last_drag_img = Some(start);
                }
            }
            if resp.dragged_by(PointerButton::Primary) {
                if let (Some(p), Some(last)) = (ptr_img, self.views[vi].last_drag_img) {
                    // stamp the brush along the path so a quick stroke leaves no gaps
                    let step = (brush_rx.min(brush_ry) * 0.5).max(0.3);
                    let n = ((p - last).length() / step).ceil().max(1.0) as usize;
                    for s in 1..=n {
                        let q = last + (p - last) * (s as f32 / n as f32);
                        self.annots.erase(&akey, q, brush_rx, brush_ry, dims, only);
                    }
                    self.views[vi].last_drag_img = Some(p);
                }
            }
            if resp.drag_stopped() {
                self.views[vi].last_drag_img = None;
            }
        }
        let focus = self.hip.selected(&akey);
        let group = focus.unwrap_or(0);
        if focus.is_none() && self.active == vi && matches!(self.tool, Tool::Cup(_) | Tool::CupPair | Tool::CupEdit) {
            self.set_tool(Tool::Select);
            self.message = tr!(
                "영상이 변경되었습니다. 측정 카드 또는 새 측정을 선택하세요.",
                "Image changed. Choose a card or start a new measurement."
            )
            .into();
        }
        let mut removed_point = false;
        let editing = self.tool == Tool::CupEdit && focus.is_some() && self.active == vi && self.show_annots;
        if editing && self.views[vi].repair.is_none() {
            let origin = if resp.secondary_clicked() {
                removed_point = true;
                resp.interact_pointer_pos()
            } else if resp.drag_started_by(PointerButton::Primary) {
                ui.input(|i| i.pointer.press_origin())
            } else { None };
            if let Some(pointer) = origin {
                let project = |pt| self.image_to_screen(vi, img_rect, pt, frame.width, frame.height);
                let hit = [Kind::Circle, Kind::Ellipse].into_iter().filter_map(|kind| {
                    let pts = self.annots.cup(&akey, group, kind)?.marks();
                    let i = cup_point_at(&pts, pointer, project)?;
                    Some((kind, i, project(pts[i]).distance_sq(pointer)))
                }).min_by(|a, b| a.2.total_cmp(&b.2));
                if let Some((kind, i, _)) = hit {
                    if removed_point {
                        let mut pts = self.annots.cup(&akey, group, kind).unwrap().marks();
                        pts.remove(i);
                        if !self.commit_markers(&akey, group, kind, &pts, img.pixel_spacing) {
                            // Keep the last valid fit for Esc, but hide it and prevent stale saves.
                            self.views[vi].repair = Some(kind);
                            self.views[vi].cup_input = Some((akey.clone(), pts));
                        }
                    } else {
                        self.views[vi].marker_drag = Some((akey.clone(), group, kind, i));
                    }
                }
            }
            if resp.drag_stopped_by(PointerButton::Primary) {
                if let (Some((key, g, kind, i)), Some(p)) = (self.views[vi].marker_drag.take(), ptr_img) {
                    if key == akey && g == group {
                        if let Some(shape) = self.annots.cup(&akey, group, kind) {
                            let mut pts = shape.marks();
                            if i < pts.len() {
                                pts[i] = p;
                                if !self.commit_markers(&akey, group, kind, &pts, img.pixel_spacing) {
                                    self.message = tr!("도형을 계산할 수 없어 원래 위치로 복원했습니다.", "Invalid fit. Original point restored.").into();
                                }
                            }
                        }
                    }
                }
            }
        }
        if let (Tool::Cup(kind), true, Some(pointer)) = (
            self.tool,
            self.show_annots && resp.secondary_clicked(),
            resp.interact_pointer_pos().or(resp.hover_pos()),
        ) {
            let mut pts = match &self.views[vi].cup_input {
                Some((_, pts)) => pts.clone(),
                None => self
                    .annots
                    .list(&akey)
                    .iter()
                    .find_map(|a| match &a.shape {
                        Shape::Cup(c) if c.group == group && c.kind == kind => Some(c.marks()),
                        _ => None,
                    })
                    .unwrap_or_default(),
            };
            if let Some(index) = cup_point_at(&pts, pointer, |pt| {
                self.image_to_screen(vi, img_rect, pt, frame.width, frame.height)
            }) {
                removed_point = true;
                pts.remove(index);
                if let Some(mut c) = Cup::fit(kind, &pts, img.pixel_spacing) {
                    c.group = group;
                    self.annots.put_cup(akey.clone(), c);
                } else {
                    // Keep the last complete measurement on disk until the replacement is valid.
                    self.annots.selected = None;
                }
                self.views[vi].cup_input = Some((akey.clone(), pts));
                self.message = trf!(
                    "Cup {} · 선택한 점을 뺐습니다. 새 위치를 클릭하세요.",
                    "Cup {} · Point removed. Click a new location.",
                    kind.name()
                );
            }
        }
        if !editing && !removed_point && !erasing && (resp.clicked_by(PointerButton::Primary) || resp.secondary_clicked()) {
            if let Some(p) = ptr_img {
                let primary_click = resp.clicked_by(PointerButton::Primary);
                if primary_click && self.tool == Tool::CupPair {
                    self.views[vi].playing = false;
                    if let Some((circle, ellipse)) = self.annots.pair(&akey, group) {
                        let screen = |pt| self.image_to_screen(vi, img_rect, pt, frame.width, frame.height);
                        let (sy, sx) = ellipse.spacing.unwrap_or((1., 1.));
                        let physical = |pt: Pos2| [pt.x as f64 * sx, pt.y as f64 * sy];
                        let b = if ui.input(|i| i.modifiers.shift) { physical(p) } else { ellipse.pick(circle, p, &screen) };
                        if let Some((_, pts)) = &self.views[vi].cup_input {
                            let a = physical(pts[0]);
                            if a == b || screen(pts[0]).distance(screen(ellipse.pixel(b))) < 2. {
                                self.message = tr!("서로 다른 두 교점을 선택하세요.", "Choose two distinct intersections.").into();
                            } else {
                                let mut updated = ellipse.clone();
                                updated.use_pair_angle = true;
                                updated.manual = Some([a, b]);
                                self.annots.put_cup(akey.clone(), updated);
                                self.clear_cup_notice();
                                self.set_tool(Tool::Select);
                                self.annots.selected = None;
                                self.message = tr!(
                                    "Cup · 교점 a, b 지정 완료 (Ctrl+Z로 되돌리기)",
                                    "Cup · Set a and b (Ctrl+Z to undo)"
                                )
                                .into();
                            }
                        } else {
                            self.views[vi].cup_input = Some((akey.clone(), vec![ellipse.pixel(b)]));
                        }
                    }
                } else if let (true, Tool::Cup(kind)) = (primary_click, self.tool) {
                    for (i, v) in self.views.iter_mut().enumerate() {
                        if i != vi {
                            v.cup_input = None;
                        }
                    }
                    self.views[vi].playing = false;
                    let (_, pts) = self.views[vi].cup_input.get_or_insert_with(|| (akey.clone(), vec![]));
                    if !pts.iter().any(|q| q.distance(p) < 0.01) {
                        pts.push(p);
                        if let Some(mut c) = Cup::fit(kind, pts, img.pixel_spacing) {
                            c.group = group;
                            self.annots.put_cup(akey.clone(), c);
                            self.hip.notice.clear();
                            self.message = if matches!(key, ImgKey::Demo(_)) {
                                tr!("연습 영상 · 저장되지 않습니다", "Demo · Not saved").into()
                            } else {
                                trf!(
                                    "Cup {} · {}점 · 보관하려면 HIP 저장",
                                    "Cup {} · {} points · Save HIP to keep",
                                    kind.name(),
                                    pts.len()
                                )
                            };
                        }
                    }
                } else if primary_click && angle_pending {
                    if let Some(d) = self.views[vi].draft.take() {
                        if d.tool == AnnTool::Cobb {
                            // the second Cobb line is dragged, not clicked
                            self.views[vi].draft = Some(d);
                            self.message = tr!(
                                "Cobb 각: 둘째 종판 선을 끌어서 그리세요 (Esc 취소)",
                                "Cobb · Drag second line (Esc to cancel)"
                            )
                            .into();
                        } else {
                            self.annots.add(akey.clone(), Shape::Angle(d.pts[0], d.pts[1], p));
                        }
                    }
                } else if let Some(id) = if self.show_annots {
                    self.annots.hit_group(&akey, p, tol, focus)
                } else {
                    None
                } {
                    self.annots.selected = Some((akey.clone(), id));
                } else if primary_click {
                    match ann_tool {
                        Some(AnnTool::Text) => self.text_prompt = Some((akey.clone(), p, String::new())),
                        Some(AnnTool::Point) => {
                            self.annots.add(akey.clone(), Shape::Point(p));
                        }
                        _ => self.annots.selected = None,
                    }
                }
            }
        }
        if resp.drag_started_by(PointerButton::Primary) {
            let origin = ui.input(|i| i.pointer.press_origin());
            let start = origin.and_then(|o| self.screen_to_image(vi, img_rect, o, frame.width, frame.height));
            if let (Some(start), Some(now)) = (start, ptr_img) {
                let hit = if self.show_annots {
                    self.annots.hit_group(&akey, start, tol, focus)
                } else {
                    None
                };
                let movable = match hit {
                    Some(id) if self.tool == Tool::Select => Some(id),
                    Some(id) if ann_tool.is_some() && self.annots.is_selected(&akey, id) => Some(id),
                    _ => None,
                };
                if let (Some(id), false) = (movable, angle_pending) {
                    self.annots.selected = Some((akey.clone(), id));
                    self.annots.begin_move();
                    self.views[vi].moving = true;
                    self.views[vi].last_drag_img = Some(now);
                    self.annots.move_selected(now - start);
                } else if let Some(t) = ann_tool {
                    if !angle_pending
                        && matches!(
                            t,
                            AnnTool::Line
                                | AnnTool::Angle
                                | AnnTool::Rect
                                | AnnTool::Ellipse
                                | AnnTool::Arrow
                                | AnnTool::Freehand
                                | AnnTool::Cobb
                        )
                    {
                        self.views[vi].draft = Some(Draft {
                            tool: t,
                            pts: vec![start, now],
                            waiting: false,
                        });
                    } else if let Some(d) = self.views[vi]
                        .draft
                        .as_mut()
                        .filter(|d| d.tool == AnnTool::Cobb && d.waiting && d.pts.len() == 2)
                    {
                        // Cobb: the second line
                        d.pts.extend([start, now]);
                    }
                }
            }
        }
        if resp.dragged_by(PointerButton::Primary) {
            if let Some(p) = ptr_img {
                if self.views[vi].moving {
                    if let Some(last) = self.views[vi].last_drag_img {
                        self.annots.move_selected(p - last);
                    }
                    self.views[vi].last_drag_img = Some(p);
                } else if let Some(d) = &mut self.views[vi].draft {
                    if d.tool == AnnTool::Freehand {
                        if d.pts.last().map(|l| (*l - p).length() * scale_px > 2.0).unwrap_or(true) {
                            d.pts.push(p);
                        }
                    } else if !d.waiting && d.pts.len() == 2 {
                        d.pts[1] = snap(d.tool, d.pts[0], p);
                    } else if d.tool == AnnTool::Cobb && d.pts.len() == 4 {
                        d.pts[3] = snap(d.tool, d.pts[2], p);
                    }
                }
            }
        }
        if resp.drag_stopped() {
            if self.views[vi].moving {
                self.views[vi].moving = false;
                self.views[vi].last_drag_img = None;
            } else if let Some(mut d) = self.views[vi].draft.take() {
                if let Some(p) = ptr_img {
                    if !d.waiting && d.pts.len() == 2 && d.tool != AnnTool::Freehand {
                        d.pts[1] = snap(d.tool, d.pts[0], p)
                    } else if d.tool == AnnTool::Cobb && d.pts.len() == 4 {
                        d.pts[3] = snap(d.tool, d.pts[2], p)
                    }
                }
                if d.tool == AnnTool::Freehand {
                    if d.pts.len() >= 3 && annot::polygon_area(&d.pts) * (scale_px as f64).powi(2) > 20.0 {
                        self.add_roi(akey.clone(), Shape::Poly(d.pts));
                    }
                } else if d.waiting {
                    if d.tool == AnnTool::Cobb && d.pts.len() == 4 {
                        if (d.pts[3] - d.pts[2]).length() * scale_px > 3.0 {
                            self.annots.add(akey.clone(), Shape::Cobb(d.pts[0], d.pts[1], d.pts[2], d.pts[3]));
                            self.message = tr!(
                                "Cobb 각을 쟀습니다. 점선 호가 잰 각입니다.",
                                "Cobb measured. Dashed arc shows angle."
                            )
                            .into();
                        } else {
                            d.pts.truncate(2);
                            self.views[vi].draft = Some(d);
                        }
                    } else {
                        self.views[vi].draft = Some(d);
                    }
                } else if (d.pts[1] - d.pts[0]).length() * scale_px > 3.0 {
                    let (a, b) = (d.pts[0], d.pts[1]);
                    match d.tool {
                        AnnTool::Angle => {
                            d.waiting = true;
                            self.views[vi].draft = Some(d);
                            self.message = tr!("각도: 세 번째 점을 클릭하세요 (Esc 취소)", "Click the third point (Esc to cancel)").into();
                        }
                        AnnTool::Cobb => {
                            d.waiting = true;
                            self.views[vi].draft = Some(d);
                            self.message = tr!(
                                "Cobb 각: 이제 아래쪽 끝 척추의 종판을 따라 둘째 선을 끄세요 (Esc 취소)",
                                "Cobb · Drag second line along lower endplate (Esc to cancel)"
                            )
                            .into();
                        }
                        AnnTool::Line => {
                            self.add_roi(akey.clone(), Shape::Line(a, b));
                        }
                        AnnTool::Rect => {
                            self.add_roi(akey.clone(), Shape::Rect(a, b));
                        }
                        AnnTool::Ellipse => {
                            self.add_roi(akey.clone(), Shape::Ellipse(a, b));
                        }
                        AnnTool::Arrow => {
                            self.annots.add(akey.clone(), Shape::Arrow(a, b));
                        }
                        _ => {}
                    }
                }
            }
        }
        if resp.double_clicked() && matches!(self.tool, Tool::WindowLevel | Tool::Pan | Tool::Zoom | Tool::Scroll | Tool::Select) {
            // double click: this pane alone, or back to the grid
            if self.rows * self.cols > 1 {
                self.rows = 1;
                self.cols = 1;
                self.views.swap(0, vi);
                self.active = 0;
            }
        }
        self.scroll_input(ui, vi, &resp);

        // cross-reference lines: where the selected pane's image cuts this one
        if self.show_refs && vi != self.active {
            let a = self.active;
            let target = self.views[vi].geoms.get(self.views[vi].index).copied().flatten();
            let (fa, fb) = (&self.views[a].frame_of_ref, &self.views[vi].frame_of_ref);
            let same_space = fa.is_empty() || fb.is_empty() || fa == fb;
            if let (Some(tg), true) = (target, same_space) {
                let ag = &self.views[a].geoms;
                let cur = self.views[a].index;
                let mut lines: Vec<(usize, Color32, f32)> = Vec::new();
                // first / last image of the series, counting only images that face the same way as
                // the current one (some series carry a stray reference image of another direction)
                let cur_g = ag.get(cur).copied().flatten();
                let same_dir: Vec<usize> = (0..ag.len())
                    .filter(|i| matches!((ag[*i], cur_g), (Some(g), Some(c)) if g.parallel_to(&c)))
                    .collect();
                if self.show_ref_bounds && same_dir.len() > 1 {
                    let dim = Color32::from_rgba_unmultiplied(90, 160, 255, 150);
                    lines.push((same_dir[0], dim, 1.0));
                    lines.push((same_dir[same_dir.len() - 1], dim, 1.0));
                }
                lines.push((cur, Color32::from_rgb(255, 230, 60), 1.8));
                for (gi, col, width) in lines {
                    let Some(g) = ag.get(gi).copied().flatten() else { continue };
                    let Some(((x0, y0), (x1, y1))) = tg.intersect(&g) else { continue };
                    let pa = self.image_to_screen(vi, img_rect, Pos2::new(x0 as f32 + 0.5, y0 as f32 + 0.5), frame.width, frame.height);
                    let pb = self.image_to_screen(vi, img_rect, Pos2::new(x1 as f32 + 0.5, y1 as f32 + 0.5), frame.width, frame.height);
                    painter.line_segment([pa, pb], Stroke::new(width, col));
                    if gi == cur {
                        let label = format!("{}/{}", cur + 1, ag.len());
                        let left = if pa.x <= pb.x { pa } else { pb };
                        let at = Pos2::new(left.x.max(rect.left() + 4.0), left.y.clamp(rect.top() + 70.0, rect.bottom() - 70.0));
                        shadow_text(&painter, at + Vec2::new(4.0, -4.0), Align2::LEFT_BOTTOM, &label, 12.0, col);
                    }
                }
            }
        }

        // measurements / annotations
        if self.show_annots {
            let to_screen = |p: Pos2| self.image_to_screen(vi, img_rect, p, frame.width, frame.height);
            let mut lines = vec![];
            let mut groups = std::collections::BTreeMap::<u64, (Option<&Cup>, Option<&Cup>)>::new();
            for a in self.annots.list(&akey) {
                if let Shape::Cup(e) = &a.shape {
                    if e.model && e.kind == Kind::Ellipse && focus.is_none_or(|g| g == e.group) {
                        if let Some((c, _)) = self.annots.pair(&akey, e.group) {
                            crate::cup_overlay::Shell::new(c, e, &to_screen).paint(&painter);
                        }
                    }
                }
            }
            for a in self.annots.list(&akey) {
                if let Shape::Cup(c) = &a.shape {
                    if focus == Some(c.group)
                        && (self.tool == Tool::Cup(c.kind) || self.views[vi].repair == Some(c.kind))
                        && self.views[vi]
                            .cup_input
                            .as_ref()
                            .is_some_and(|(k, pts)| *k == akey && *pts != c.marks())
                    {
                        continue;
                    }
                    if focus.is_some_and(|id| id != c.group) {
                        painter.add(egui::Shape::line(
                            c.outline().into_iter().map(to_screen).collect(),
                            Stroke::new(1.3_f32, c.color().gamma_multiply(0.36)),
                        ));
                        continue;
                    }
                    let g = groups.entry(c.group).or_default();
                    match c.kind {
                        Kind::Circle => g.0 = Some(c),
                        Kind::Ellipse => g.1 = Some(c),
                    }
                }
                let labels = annot::measure(&a.shape, frame, img.pixel_spacing, self.annots.cm, &unit);
                annot::draw_with(
                    &painter,
                    &a.shape,
                    self.annots.is_selected(&akey, a.id),
                    a.tag.role.color(),
                    &labels,
                    &to_screen,
                );
            }
            for (&id, &(circle, ellipse)) in &groups {
                let first = circle.or(ellipse).unwrap();
                let title = format!(
                    "Cup {}  {}{}",
                    id + 1,
                    first.side.label(),
                    ellipse.map(|e| {
                        let pair = circle.and_then(|c| e.pair_angle(c)).map(|v| format!("  ·  a–b {v:.2}°")).unwrap_or_default();
                        format!("   {:.2}°{pair}", e.acute())
                    }).unwrap_or_default()
                );
                let anchor = first
                    .outline()
                    .into_iter()
                    .map(to_screen)
                    .min_by(|a, b| a.y.total_cmp(&b.y))
                    .unwrap();
                let g = painter.layout_no_wrap(title.clone(), FontId::proportional(14.), Color32::WHITE);
                let at = anchor - Vec2::new(g.size().x * 0.5, 27.);
                painter.rect_filled(
                    Rect::from_min_size(at, g.size()).expand(4.),
                    4.,
                    if focus == Some(id) {
                        Color32::from_rgb(14, 106, 144)
                    } else {
                        Color32::from_black_alpha(190)
                    },
                );
                painter.galley(at, g, Color32::WHITE);
                let mut measurements = vec![];
                for c in [circle, ellipse].into_iter().flatten() {
                    measurements.push(c.label(self.annots.cm));
                }
                if let (Some(c), Some(e)) = (circle, ellipse) {
                    measurements.push(crate::cup::guides(&painter, c, e, self.annots.cm, &to_screen));
                }
                if let Some(e) = ellipse {
                    crate::cup_overlay::Tip::selected(circle, e, &to_screen).paint(&painter);
                }
                if self.hip.panel && groups.len() > 1 {
                    continue;
                }
                if groups.len() == 1 {
                    for (i, t) in measurements.into_iter().enumerate() {
                        lines.push((t, [Color32::LIGHT_BLUE, Color32::GOLD, Color32::LIGHT_GREEN][i]));
                    }
                } else {
                    lines.push((format!("{}   {}", title, measurements.join("  ·  ")), Color32::WHITE));
                }
            }
            let (circle, ellipse) = groups.get(&group).copied().unwrap_or_default();
            if editing {
                for kind in [Kind::Circle, Kind::Ellipse] {
                    let Some(shape) = self.annots.cup(&akey, group, kind) else { continue };
                    let mut pts = shape.marks();
                    if self.views[vi].repair == Some(kind) {
                        if let Some((_, remaining)) = &self.views[vi].cup_input { pts.clone_from(remaining); }
                    }
                    if let (Some((k, g, which, index)), Some(pos)) = (&self.views[vi].marker_drag, ptr_img) {
                        if *k == akey && *g == group && *which == kind && *index < pts.len() {
                            pts[*index] = pos;
                            if let Some(fit) = Cup::fit(kind, &pts, img.pixel_spacing) {
                                painter.add(egui::Shape::line(fit.outline().into_iter().map(to_screen).collect(),
                                    Stroke::new(2.2_f32, Color32::WHITE)));
                            }
                        }
                    }
                    for pt in pts {
                        let center = to_screen(pt);
                        let hot = resp.hover_pos().is_some_and(|p| p.distance(center) <= 9.);
                        painter.circle(center, if hot { 7. } else { 4.5 }, shape.color(), Stroke::new(1.6_f32, Color32::BLACK));
                        if hot { painter.circle_stroke(center, 9., Stroke::new(1.5_f32, Color32::WHITE)); }
                    }
                }
            }
            if self.tool == Tool::CupPair && self.active == vi {
                let tip = if circle.is_none() || ellipse.is_none() {
                    tr!("먼저 원과 타원을 그리세요.", "Draw the circle and ellipse first.")
                } else if let Some((_, pts)) = &self.views[vi].cup_input {
                    let a = to_screen(pts[0]);
                    painter.circle_stroke(a, 6., Stroke::new(2_f32, Color32::LIGHT_GREEN));
                    shadow_text(
                        &painter,
                        a + Vec2::new(8., -8.),
                        Align2::LEFT_BOTTOM,
                        "a",
                        16.,
                        Color32::LIGHT_GREEN,
                    );
                    if let Some(p) = ptr_img {
                        painter.line_segment([a, to_screen(p)], Stroke::new(1_f32, Color32::LIGHT_GREEN));
                    }
                    tr!(
                        "두 번째 교점 b를 클릭하세요.  Esc 취소",
                        "Click second intersection b. Esc to cancel"
                    )
                } else {
                    tr!(
                        "교점 두 곳을 지정합니다. 첫 번째 교점 a를 클릭하세요.",
                        "Click first intersection a."
                    )
                };
                lines.push((tip.into(), Color32::WHITE));
            }
            if let Tool::Cup(kind) = self.tool {
                if self.active == vi {
                    let pts = self.views[vi].cup_input.as_ref().map(|(_, p)| p.as_slice()).unwrap_or_default();
                    let n = pts.len();
                    let tip = if n < kind.min() {
                        trf!("둘레에 {}점 더 클릭", "Click {} more points", kind.min() - n)
                    } else if Cup::fit(kind, pts, img.pixel_spacing).is_some() {
                        tr!(
                            "점 우클릭 삭제 · 추가 클릭 보정 · Esc 완료",
                            "Right-click to remove · Click to refine · Esc to finish"
                        )
                        .into()
                    } else {
                        tr!("배치 오류 · 점 추가 또는 점 우클릭 삭제", "Invalid fit · Add or remove a point").into()
                    };
                    lines.push((
                        trf!("Cup {}  {n}점 · {tip}", "Cup {}  {n} points · {tip}", kind.name()),
                        Color32::WHITE,
                    ));
                    let hover = resp.hover_pos().and_then(|p| cup_point_at(pts, p, to_screen));
                    for (i, &pt) in pts.iter().enumerate() {
                        if hover == Some(i) {
                            painter.circle_stroke(to_screen(pt), 8., Stroke::new(2_f32, Color32::from_rgb(255, 110, 90)));
                        }
                        painter.circle_stroke(to_screen(pt), 5., Stroke::new(1.3_f32, Color32::WHITE));
                    }
                }
            }
            for (i, (text, col)) in lines.iter().rev().enumerate() {
                let galley = painter.layout_no_wrap(text.clone(), FontId::proportional(14.), *col);
                let pos = rect.center_bottom() - Vec2::new(galley.size().x / 2., 30. + i as f32 * 22.);
                painter.rect_filled(
                    Rect::from_min_size(pos, galley.size()).expand(3.),
                    3.,
                    Color32::from_black_alpha(195),
                );
                painter.galley(pos, galley, *col);
            }
            if erasing {
                if let Some(hp) = resp.hover_pos().or(resp.interact_pointer_pos()) {
                    if let Some(ip) = self.screen_to_image(vi, img_rect, hp, frame.width, frame.height) {
                        let c = to_screen(ip);
                        let ex = (to_screen(ip + Vec2::new(brush_rx, 0.0)) - c).length();
                        let ey = (to_screen(ip + Vec2::new(0.0, brush_ry)) - c).length();
                        let pts: Vec<Pos2> = (0..40)
                            .map(|i| {
                                let t = i as f32 / 40.0 * std::f32::consts::TAU;
                                c + Vec2::new(ex * t.cos(), ey * t.sin())
                            })
                            .collect();
                        painter.add(egui::Shape::closed_line(
                            pts,
                            Stroke::new(1.5_f32, Color32::from_rgb(255, 120, 120)),
                        ));
                    }
                }
            }
            if let Some(d) = &self.views[vi].draft {
                let (a, b) = (d.pts[0], d.pts[1]);
                let preview = match d.tool {
                    AnnTool::Angle if d.waiting => ptr_img.map(|c| Shape::Angle(a, b, c)).unwrap_or(Shape::Line(a, b)),
                    AnnTool::Cobb if d.pts.len() == 4 => Shape::Cobb(a, b, d.pts[2], d.pts[3]),
                    AnnTool::Angle | AnnTool::Line | AnnTool::Cobb => Shape::Line(a, b),
                    AnnTool::Rect => Shape::Rect(a, b),
                    AnnTool::Ellipse => Shape::Ellipse(a, b),
                    AnnTool::Freehand => Shape::Poly(d.pts.clone()),
                    _ => Shape::Arrow(a, b),
                };
                let labels = if d.tool == AnnTool::Freehand {
                    vec![]
                } else {
                    annot::measure(&preview, frame, img.pixel_spacing, self.annots.cm, &unit)
                };
                annot::draw(&painter, &preview, true, &labels, &to_screen);
            }
        }

        // magnifying glass
        if self.tool == Tool::Magnify && resp.is_pointer_button_down_on() {
            if let (Some(p), Some(tex)) = (resp.interact_pointer_pos().or(resp.hover_pos()), &self.views[vi].texture) {
                let size = 260.0;
                let factor = 2.5;
                let lens = Rect::from_center_size(p, Vec2::splat(size));
                let src = Rect::from_center_size(p, Vec2::splat(size / factor));
                let src_clip = src.intersect(img_rect);
                painter.rect_filled(lens, 4.0, Color32::BLACK);
                if src_clip.is_positive() {
                    let dst = Rect::from_min_max(
                        lens.min + (src_clip.min - src.min) * factor,
                        lens.min + (src_clip.max - src.min) * factor,
                    );
                    let mut mesh = Mesh::with_texture(tex.id());
                    let sc = [
                        src_clip.left_top(),
                        src_clip.right_top(),
                        src_clip.right_bottom(),
                        src_clip.left_bottom(),
                    ];
                    let dc = [dst.left_top(), dst.right_top(), dst.right_bottom(), dst.left_bottom()];
                    for (s_pt, d_pt) in sc.iter().zip(dc.iter()) {
                        let dn = Pos2::new(
                            (s_pt.x - img_rect.min.x) / img_rect.width(),
                            (s_pt.y - img_rect.min.y) / img_rect.height(),
                        );
                        mesh.vertices.push(egui::epaint::Vertex {
                            pos: *d_pt,
                            uv: self.display_to_uv(vi, dn),
                            color: Color32::WHITE,
                        });
                    }
                    mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
                    painter.add(egui::Shape::mesh(mesh));
                }
                painter.rect_stroke(lens, 4.0, Stroke::new(1.5_f32, Color32::from_rgb(120, 190, 255)));
                shadow_text(
                    &painter,
                    lens.left_top() + Vec2::new(6.0, 4.0),
                    Align2::LEFT_TOP,
                    &format!("x{factor}"),
                    12.0,
                    Color32::from_rgb(160, 210, 255),
                );
            }
        }

        // right-click menu (a right-drag still changes W/L)
        if !editing && !removed_point {
            let menu_resp = resp.clone();
            menu_resp.context_menu(|ui| {
                ui.set_min_width(220.0);
                if ui
                    .add_enabled(
                        self.annots.has_selection(),
                        egui::Button::new(tr!("🗑 선택 항목 지우기    Delete", "Delete selected    Delete")),
                    )
                    .clicked()
                {
                    self.cmd_delete_selected();
                    ui.close_menu();
                }
                if ui
                    .button(tr!("이 영상의 측정/주석 모두 지우기", "Clear image annotations"))
                    .clicked()
                {
                    let n = self.annots.clear_image(&akey);
                    self.message = trf!("현재 영상의 측정/주석 {n}개를 지웠습니다.", "Deleted {n} annotations.");
                    ui.close_menu();
                }
                if ui
                    .button(tr!("이 시리즈의 측정/주석 모두 지우기", "Clear series annotations"))
                    .clicked()
                {
                    let keys = self.series_akeys(vi);
                    let n = self.annots.clear_keys(&keys);
                    self.message = trf!("현재 시리즈의 측정/주석 {n}개를 지웠습니다.", "Deleted {n} annotations in series.");
                    ui.close_menu();
                }
                if ui.button(tr!("모든 측정/주석 지우기", "Clear all annotations")).clicked() {
                    self.cmd_delete_all();
                    ui.close_menu();
                }
                if ui.button(tr!("⟲ 되돌리기    Ctrl+Z", "Undo    Ctrl+Z")).clicked() {
                    self.cmd_undo();
                    ui.close_menu();
                }
                if ui
                    .add_enabled(
                        self.annots.has_selection(),
                        egui::Button::new(tr!("선택 항목을 시리즈 전체에 복사", "Copy selection to series")),
                    )
                    .clicked()
                {
                    let keys = self.series_akeys(vi);
                    let n = self.annots.duplicate_selected(&keys);
                    self.message = trf!("선택한 측정/주석을 {n}장에 복사했습니다.", "Copied to {n} images.");
                    ui.close_menu();
                }
                ui.separator();
                if ui.button(tr!("자동 W/L", "Auto W/L")).clicked() {
                    self.cmd_auto_wl();
                    ui.close_menu();
                }
                if ui.button(tr!("화면에 맞춤", "Fit image")).clicked() {
                    self.cmd_fit();
                    ui.close_menu();
                }
                if ui.button(tr!("원래대로", "Reset")).clicked() {
                    self.views[vi].reset_view();
                    ui.close_menu();
                }
                if ui.button(tr!("🖼 이 화면을 그림으로 저장...", "Save screenshot...")).clicked() {
                    ui.close_menu();
                    let ctx = ui.ctx().clone();
                    self.cmd_export_view(&ctx);
                }
            });

            // pixel value under the mouse
        }
        let hover_val = resp.hover_pos().and_then(|p| {
            let ip = self.screen_to_image(vi, img_rect, p, frame.width, frame.height)?;
            let (x, y) = (ip.x.floor() as i64, ip.y.floor() as i64);
            if x < 0 || y < 0 || x >= frame.width as i64 || y >= frame.height as i64 {
                return None;
            }
            let i = y as usize * frame.width as usize + x as usize;
            Some(match &frame.pixels {
                Pixels::Mono(v) => {
                    if unit.label.is_empty() {
                        trf!("({x}, {y})  값: {:.1}", "({x}, {y})  Value {:.1}", v[i])
                    } else {
                        format!("({x}, {y})  {}: {}", unit.label, unit.fmt(v[i] as f64 * unit.scale))
                    }
                }
                Pixels::Rgb(v) => format!("({x}, {y})  RGB: {} {} {}", v[i * 3], v[i * 3 + 1], v[i * 3 + 2]),
            })
        });

        let (c2, w2) = self.views[vi].wl.or(img.window).unwrap_or((c, w));
        self.draw_overlay(&painter, vi, rect, Some((&img, c2, w2, hover_val)));
        if !img.notes.is_empty() {
            let badge = Rect::from_min_size(rect.center_top() + Vec2::new(-36.0, 4.0), Vec2::new(72.0, 20.0));
            painter.rect_filled(badge, 4.0, Color32::from_rgba_unmultiplied(120, 90, 10, 220));
            painter.text(
                badge.center(),
                Align2::CENTER_CENTER,
                tr!("⚠ 주의", "Warning"),
                FontId::proportional(12.0),
                Color32::WHITE,
            );
            let r = ui.interact(badge, egui::Id::new(("badge", vi)), Sense::hover());
            r.on_hover_text(img.notes.join("\n"));
        }
        draw_border(&painter, rect, is_active);
    }

    fn text_prompt_window(&mut self, ctx: &egui::Context) {
        let Some((k, p, mut txt)) = self.text_prompt.take() else { return };
        let mut keep = true;
        let mut commit = false;
        egui::Window::new(tr!("글자 넣기", "Insert text"))
            .collapsible(false)
            .resizable(false)
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .show(ctx, |ui| {
                ui.label(tr!("영상에 표시할 글자를 쓰세요", "Enter text to display"));
                let r = ui.add(egui::TextEdit::singleline(&mut txt).desired_width(260.0));
                r.request_focus();
                if r.lost_focus() && ui.input(|i| i.key_pressed(Key::Enter)) {
                    commit = true;
                }
                if ui.input(|i| i.key_pressed(Key::Escape)) {
                    keep = false;
                }
                ui.horizontal(|ui| {
                    if ui.button(tr!("확인", "OK")).clicked() {
                        commit = true;
                    }
                    if ui.button(tr!("취소", "Cancel")).clicked() {
                        keep = false;
                    }
                });
            });
        if commit {
            if !txt.trim().is_empty() {
                self.annots.add(k, Shape::Text(p, txt.trim().to_string()));
            }
        } else if keep {
            self.text_prompt = Some((k, p, txt));
        }
    }
    fn help_window(&mut self, ctx: &egui::Context) {
        let mut open = self.show_help;
        egui::Window::new(tr!("마우스 · 단축키 안내", "Mouse and shortcuts"))
            .open(&mut open)
            .default_width(460.0)
            .show(ctx, |ui| {
                ui.collapsing(
                    tr!("개발 배경 및 이용 조건 · Freeware", "Development and license · Freeware"),
                    |ui| {
                        egui::ScrollArea::vertical().max_height(210.).show(ui, |ui| {
                            ui.set_max_width(580.);
                            ui.label(crate::development_credits());
                            ui.separator();
                            ui.label(include_str!("../LICENSE"));
                        });
                    },
                );
                egui::Grid::new("help").striped(true).num_columns(2).show(ui, |ui| {
                    for (k, d) in [
                        (tr!("마우스 휠", "Wheel"), tr!("영상 넘기기", "Scroll images")),
                        (tr!("Ctrl + 휠", "Ctrl + wheel"), tr!("확대 / 축소", "Zoom in / out")),
                        (tr!("오른쪽 버튼 끌기", "Right drag"), tr!("밝기/대비 (W/L)", "Window / level")),
                        (tr!("오른쪽 클릭", "Right click"), tr!("지우기·되돌리기 등 메뉴", "Edit menu")),
                        (tr!("가운데 버튼 끌기", "Middle drag"), tr!("영상 이동", "Pan image")),
                        (tr!("더블클릭", "Double-click"), tr!("이 화면만 크게", "Maximize pane")),
                        ("↑ ↓ / PgUp PgDn / Home End", tr!("영상 넘기기", "Scroll images")),
                        ("W  P  Z  M", tr!("W/L · 이동 · 확대 · 돋보기 도구", "Window · Pan · Zoom · Lens")),
                        ("S", tr!("선택 도구 (측정/주석 고르기·옮기기)", "Select and move")),
                        (
                            "L  G  B  E  D  T  X",
                            tr!(
                                "길이 · 각도 · 사각형 · 타원 · 자유 ROI · 글자 · 부분 지우기",
                                "Length · Angle · Rectangle · Ellipse · ROI · Text · Eraser"
                            ),
                        ),
                        (
                            "C",
                            tr!(
                                "Cobb 각 (종판 선 두 개를 차례로 끌기, 점선 호 = 잰 각)",
                                "Cobb angle (drag two lines, dashed arc indicates angle)"
                            ),
                        ),
                        ("Delete", tr!("선택한 측정/주석 지우기", "Delete selection")),
                        ("Ctrl + Z", tr!("측정/주석 되돌리기", "Undo annotation")),
                        ("Esc", tr!("그리기 취소 / 선택 해제", "Cancel drawing / deselect")),
                        ("A  /  1~6", tr!("자동 W/L  /  W/L 프리셋", "Auto window / presets")),
                        ("I  R  F", tr!("반전 · 원래대로 · 화면에 맞춤", "Invert · Reset · Fit")),
                        ("Space", tr!("연속 재생 / 정지", "Play / Pause")),
                        (
                            "Shift + Drag",
                            tr!("길이·Cobb 수평/수직 · 정사각형·정원", "Length/Cobb axis lock · Square / circle"),
                        ),
                        (
                            "Ctrl + O  /  Ctrl + S",
                            tr!("파일 열기  /  현재 화면 그림 저장", "Open files / Save screenshot"),
                        ),
                        (
                            "Ctrl + T",
                            tr!("타임라인 열기 / 닫기 (검사를 누르면 그 영상으로)", "Toggle timeline"),
                        ),
                    ] {
                        ui.label(RichText::new(k).strong());
                        ui.label(d);
                        ui.end_row();
                    }
                });
            });
        if ctx.input(|i| i.key_pressed(Key::Escape)) {
            open = false;
        }
        self.show_help = open;
    }
    fn add_roi(&mut self, k: AKey, s: Shape) {
        self.annots.add(k, s);
    }
    fn scroll_input(&mut self, ui: &egui::Ui, vi: usize, resp: &egui::Response) {
        if !resp.hovered() || self.screenshot.is_some() {
            return;
        }
        let (dy, ctrl) = ui.input(|i| (i.raw_scroll_delta.y, i.modifiers.ctrl));
        if ctrl || dy == 0.0 {
            return;
        }
        self.active = vi;
        let v = &mut self.views[vi];
        v.scroll_accum += dy;
        let mut moved = false;
        while v.scroll_accum.abs() >= 20.0 {
            let s = -v.scroll_accum.signum();
            v.step(s as i64);
            v.scroll_accum += s * 20.0;
            moved = true;
        }
        if moved {
            self.sync_from(vi);
        }
    }

    /// Draws the texture for view `vi`, returns the screen rect of the displayed image.
    fn draw_image(&self, ui: &egui::Ui, vi: usize, rect: Rect, img: &Image, _resp: &egui::Response, _fresh: bool) -> Rect {
        let v = &self.views[vi];
        let Some(tex) = &v.texture else { return rect };
        let fi = v
            .current()
            .map(|c| c.1 as usize)
            .unwrap_or(0)
            .min(img.frames.len().saturating_sub(1));
        let f = &img.frames[fi];
        let disp = self.display_rect(vi, rect, f.width, f.height);
        let painter = ui.painter_at(rect);
        let corners = [Pos2::new(0.0, 0.0), Pos2::new(1.0, 0.0), Pos2::new(1.0, 1.0), Pos2::new(0.0, 1.0)];
        let mut mesh = Mesh::with_texture(tex.id());
        for d in corners {
            let pos = Pos2::new(disp.min.x + d.x * disp.width(), disp.min.y + d.y * disp.height());
            let uv = self.display_to_uv(vi, d);
            mesh.vertices.push(egui::epaint::Vertex {
                pos,
                uv,
                color: Color32::WHITE,
            });
        }
        mesh.indices.extend_from_slice(&[0, 1, 2, 0, 2, 3]);
        painter.add(egui::Shape::mesh(mesh));
        disp
    }

    fn display_rect(&self, vi: usize, rect: Rect, w: u32, h: u32) -> Rect {
        let v = &self.views[vi];
        let (dw, dh) = v.display_dims(w, h);
        let fit = (rect.width() / dw).min(rect.height() / dh) * v.zoom;
        Rect::from_center_size(rect.center() + v.pan, Vec2::new(dw * fit, dh * fit))
    }

    /// Display-normalised position -> image-normalised (u, v).
    fn display_to_uv(&self, vi: usize, d: Pos2) -> Pos2 {
        let v = &self.views[vi];
        let mut s = d.x;
        let mut t = d.y;
        if v.flip_h {
            s = 1.0 - s;
        }
        if v.flip_v {
            t = 1.0 - t;
        }
        match v.rotate % 4 {
            1 => Pos2::new(t, 1.0 - s),
            2 => Pos2::new(1.0 - s, 1.0 - t),
            3 => Pos2::new(1.0 - t, s),
            _ => Pos2::new(s, t),
        }
    }

    fn uv_to_display(&self, vi: usize, uv: Pos2) -> Pos2 {
        let v = &self.views[vi];
        let (u, w) = (uv.x, uv.y);
        let (mut s, mut t) = match v.rotate % 4 {
            1 => (1.0 - w, u),
            2 => (1.0 - u, 1.0 - w),
            3 => (w, 1.0 - u),
            _ => (u, w),
        };
        if v.flip_h {
            s = 1.0 - s;
        }
        if v.flip_v {
            t = 1.0 - t;
        }
        Pos2::new(s, t)
    }

    fn screen_to_image(&self, vi: usize, disp: Rect, p: Pos2, w: u32, h: u32) -> Option<Pos2> {
        if disp.width() <= 0.0 || disp.height() <= 0.0 {
            return None;
        }
        let d = Pos2::new((p.x - disp.min.x) / disp.width(), (p.y - disp.min.y) / disp.height());
        let uv = self.display_to_uv(vi, d);
        Some(Pos2::new(uv.x * w as f32, uv.y * h as f32))
    }

    fn image_to_screen(&self, vi: usize, disp: Rect, ip: Pos2, w: u32, h: u32) -> Pos2 {
        let uv = Pos2::new(ip.x / w.max(1) as f32, ip.y / h.max(1) as f32);
        let d = self.uv_to_display(vi, uv);
        Pos2::new(disp.min.x + d.x * disp.width(), disp.min.y + d.y * disp.height())
    }

    fn error_card(&mut self, ui: &mut egui::Ui, vi: usize, rect: Rect, key: &ImgKey, reason: &str) {
        let card = Rect::from_center_size(
            rect.center(),
            Vec2::new((rect.width() - 40.0).clamp(200.0, 560.0), 190.0_f32.min(rect.height() - 20.0)),
        );
        let mut child = ui.new_child(egui::UiBuilder::new().max_rect(card));
        egui::Frame::none()
            .fill(Color32::from_rgb(58, 24, 24))
            .stroke(Stroke::new(1.0_f32, Color32::from_rgb(200, 80, 70)))
            .rounding(6.0)
            .inner_margin(12.0)
            .show(&mut child, |ui| {
                ui.set_width(card.width() - 24.0);
                ui.label(
                    RichText::new(tr!("⚠ 이 영상을 열 수 없습니다", "Cannot open image"))
                        .size(17.0)
                        .strong()
                        .color(Color32::from_rgb(255, 160, 150)),
                );
                ui.add_space(4.0);
                ui.label(RichText::new(reason).color(Color32::WHITE));
                ui.add_space(4.0);
                ui.label(RichText::new(key.label()).small().weak());
                ui.add_space(6.0);
                ui.horizontal(|ui| {
                    if ui.button(tr!("다시 시도", "Retry")).clicked() {
                        self.dec.forget(key);
                        self.views[vi].tex_sig = None;
                    }
                    if ui.button(tr!("다음 영상 ▶", "Next image ▶")).clicked() {
                        self.views[vi].step(1);
                    }
                    if ui.button(tr!("문제 목록", "Issues")).clicked() {
                        self.show_problems = true;
                    }
                });
            });
    }

    fn draw_overlay(&self, painter: &egui::Painter, vi: usize, rect: Rect, info: Option<(&Image, f64, f64, Option<String>)>) {
        if !self.show_overlay {
            return;
        }
        let v = &self.views[vi];
        let col = Color32::from_rgb(230, 230, 210);
        let size = 13.0;
        let pad = 8.0;
        let uid = v.series_uid.clone().unwrap_or_default();
        let sref = self.find_series(&uid);
        let patient = sref.and_then(|r| self.lib.patient(r));
        let study = sref.and_then(|r| self.lib.study(r));
        let mut tl = Vec::new();
        if let Some(p) = patient {
            tl.push(if p.name.is_empty() {
                tr!("(이름 없음)", "(no name)").to_string()
            } else {
                p.name.clone()
            });
            tl.push(p.id.clone());
            let ext = format!("{} {}", fmt_date(&p.birth), p.sex).trim().to_string();
            if !ext.is_empty() {
                tl.push(ext);
            }
        }
        let mut tr = Vec::new();
        if let Some(s) = study {
            if !s.desc.is_empty() {
                tr.push(s.desc.clone());
            }
            let dt = format!("{} {}", fmt_date(&s.date), fmt_time(&s.time)).trim().to_string();
            if !dt.is_empty() {
                tr.push(dt);
            }
        }
        if !v.title.is_empty() {
            tr.push(v.title.clone());
        }
        let mut bl = Vec::new();
        let mut br = Vec::new();
        if let Some((img, c, w, hover)) = info {
            // same layout as the original's "W/L : %6d / %6d" status text (0x6cfaf2)
            bl.push(format!("W/L : {:6} / {:6}", w.round() as i64, c.round() as i64));
            bl.push(trf!("확대 : {:.0}%", "Zoom {:.0}%", v.zoom * 100.0));
            if let Some(h) = hover {
                bl.extend(h.lines().map(|l| l.to_string()));
            }
            let fi = v.current().map(|c| c.1).unwrap_or(0);
            if img.frames.len() > 1 {
                br.push(trf!("프레임 {}/{}", "Frame {}/{}", fi + 1, img.frames.len()));
            }
            if let Some(l) = img.slice_location {
                br.push(trf!("위치 : {l:.1} mm", "Position {l:.1} mm"));
            }
            if let Some(t) = img.slice_thickness {
                br.push(trf!("두께 : {t:.1} mm", "Thickness {t:.1} mm"));
            }
            if let Some(f) = img.frames.get(fi as usize) {
                br.push(format!("{} x {}", f.width, f.height));
            }
        }
        if !v.stack.is_empty() {
            br.push(trf!("영상 : {} / {}", "Image {} / {}", v.index + 1, v.stack.len()));
        }
        if v.invert {
            bl.push(tr!("반전", "Invert").into());
        }
        for (i, t) in tl.iter().enumerate() {
            shadow_text(
                painter,
                rect.left_top() + Vec2::new(pad, pad + i as f32 * 17.0),
                Align2::LEFT_TOP,
                t,
                size,
                col,
            );
        }
        for (i, t) in tr.iter().enumerate() {
            shadow_text(
                painter,
                rect.right_top() + Vec2::new(-pad, pad + i as f32 * 17.0),
                Align2::RIGHT_TOP,
                t,
                size,
                col,
            );
        }
        for (i, t) in bl.iter().rev().enumerate() {
            shadow_text(
                painter,
                rect.left_bottom() + Vec2::new(pad, -pad - i as f32 * 17.0),
                Align2::LEFT_BOTTOM,
                t,
                size,
                col,
            );
        }
        for (i, t) in br.iter().rev().enumerate() {
            shadow_text(
                painter,
                rect.right_bottom() + Vec2::new(-pad, -pad - i as f32 * 17.0),
                Align2::RIGHT_BOTTOM,
                t,
                size,
                col,
            );
        }
        // scroll position bar on the right edge
        if v.stack.len() > 1 {
            let h = rect.height() - 60.0;
            let x = rect.right() - 4.0;
            let y0 = rect.top() + 30.0;
            painter.line_segment(
                [Pos2::new(x, y0), Pos2::new(x, y0 + h)],
                Stroke::new(2.0_f32, Color32::from_gray(60)),
            );
            let y = y0 + h * v.index as f32 / (v.stack.len() - 1) as f32;
            painter.line_segment(
                [Pos2::new(x, y - 6.0), Pos2::new(x, y + 6.0)],
                Stroke::new(4.0_f32, Color32::from_rgb(120, 170, 230)),
            );
        }
    }
}

#[cfg(test)]
fn sync_target(src: &Geom, current: Option<&Geom>, geoms: &[Option<Geom>]) -> Option<usize> {
    sync_target_from(src, current, None, geoms)
}

/// As `sync_target`; with several images at the same position (b0 / b1000 or echoes of one
/// series) the one nearest the current index wins, so a pane stays on its own b-value / echo.
fn sync_target_from(src: &Geom, current: Option<&Geom>, cur_index: Option<usize>, geoms: &[Option<Geom>]) -> Option<usize> {
    if !current?.parallel_to(src) {
        return None;
    }
    let n = src.normal();
    let target = src.position_along(n);
    let cand: Vec<(usize, f64)> = geoms
        .iter()
        .enumerate()
        .filter_map(|(i, g)| g.filter(|g| g.parallel_to(src)).map(|g| (i, (g.position_along(n) - target).abs())))
        .collect();
    let best = cand.iter().map(|c| c.1).fold(f64::INFINITY, f64::min);
    cand.into_iter()
        .filter(|c| c.1 <= best + 0.05)
        .min_by_key(|c| cur_index.map(|k| c.0.abs_diff(k)).unwrap_or(c.0))
        .map(|x| x.0)
}
fn screenshot_mode_off(app: &ViewerApp) -> bool {
    app.screenshot.is_none()
}

fn draw_border(p: &egui::Painter, rect: Rect, active: bool) {
    let c = if active {
        Color32::from_rgb(70, 150, 240)
    } else {
        Color32::from_gray(55)
    };
    p.rect_stroke(rect.shrink(0.5), 0.0, Stroke::new(if active { 2.0_f32 } else { 1.0 }, c));
}

fn shadow_text(p: &egui::Painter, pos: Pos2, align: Align2, text: &str, size: f32, col: Color32) {
    p.text(pos + Vec2::new(1.0, 1.0), align, text, FontId::proportional(size), Color32::BLACK);
    p.text(pos, align, text, FontId::proportional(size), col);
}

fn fmt_date(d: &str) -> String {
    let d = d.trim();
    if d.len() == 8 && d.chars().all(|c| c.is_ascii_digit()) {
        format!("{}-{}-{}", &d[0..4], &d[4..6], &d[6..8])
    } else {
        d.to_string()
    }
}

fn fmt_time(t: &str) -> String {
    let t = t.trim();
    if t.len() >= 4 && t[..4].chars().all(|c| c.is_ascii_digit()) {
        format!("{}:{}", &t[0..2], &t[2..4])
    } else {
        t.to_string()
    }
}

impl eframe::App for ViewerApp {
    fn raw_input_hook(&mut self, ctx: &egui::Context, raw: &mut egui::RawInput) {
        // DV_TEST_NAV=...,click<n>: click the header of the n-th card on screen of the time line
        if let Some((n, step)) = self.nav.test_click {
            if self.lib.scanning == 0 && !self.lib.has_demo() && self.nav.timeline && self.frame_count > 30 {
                if let Some(r) = self.nav.tl_cards.get(n).or(self.nav.tl_cards.last()).copied() {
                    let pos = r.min + egui::Vec2::new(r.width() * 0.5, 12.0);
                    let ev = match step {
                        0 => egui::Event::PointerMoved(pos),
                        1 => egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed: true,
                            modifiers: Default::default(),
                        },
                        _ => egui::Event::PointerButton {
                            pos,
                            button: egui::PointerButton::Primary,
                            pressed: false,
                            modifiers: Default::default(),
                        },
                    };
                    raw.events.push(ev);
                    self.nav.test_click = if step >= 2 { None } else { Some((n, step + 1)) };
                    eprintln!("test click on time line card at {pos:?} (step {step})");
                }
            } else if !self.nav.timeline && self.lib.scanning == 0 && !self.lib.has_demo() && self.frame_count > 30 {
                self.nav.test_click = None;
            }
            ctx.request_repaint();
        }
    }

    fn save(&mut self, storage: &mut dyn eframe::Storage) {
        if self.screenshot.is_none() {
            eframe::set_value(storage, "recent", &self.recent);
            eframe::set_value(storage, "ribbon_tab", &self.ribbon_tab.to_u8());
            eframe::set_value(storage, "ribbon_collapsed", &self.ribbon_collapsed);
            eframe::set_value(storage, "nav_mode", &self.nav.mode.to_u8());
            eframe::set_value(storage, "nav_order", &self.nav.order.to_u8());
        }
    }

    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        self.frame_count += 1;

        // screenshot check: draw ~120 frames, save the window, exit
        if let Some(path) = self.screenshot.clone() {
            ctx.request_repaint();
            // wait for folders given on the command line to be read and shown
            let busy = self.lib.scanning > 0 || !self.pick.is_empty() || self.nav.test_click.is_some() || !self.hip.idle();
            if busy {
                self.shot_ready_at = self.frame_count + 90;
            }
            if self.frame_count >= 120 && self.frame_count >= self.shot_ready_at && !self.shot_requested {
                self.shot_requested = true;
                ctx.send_viewport_cmd(egui::ViewportCommand::Screenshot);
            }
            let shot = ctx.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Screenshot { image, .. } => Some(image.clone()),
                    _ => None,
                })
            });
            if let Some(img) = shot {
                let [w, h] = img.size;
                let mut bytes = Vec::with_capacity(w * h * 4);
                for p in &img.pixels {
                    bytes.extend_from_slice(&[p.r(), p.g(), p.b(), 255]);
                }
                if let Some(dir) = path.parent() {
                    let _ = std::fs::create_dir_all(dir);
                }
                if let Some(buf) = image::RgbaImage::from_raw(w as u32, h as u32, bytes) {
                    if let Err(e) = buf.save(&path) {
                        eprintln!("screenshot save failed: {e}");
                    }
                }
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
            if self.frame_count > 20000 {
                ctx.send_viewport_cmd(egui::ViewportCommand::Close);
            }
        }

        // "save this pane as a picture": crop the window screenshot to the pane
        if self.screenshot.is_none() && self.export_req.is_some() {
            let shot = ctx.input(|i| {
                i.events.iter().find_map(|e| match e {
                    egui::Event::Screenshot { image, .. } => Some(image.clone()),
                    _ => None,
                })
            });
            if let Some(img) = shot {
                if let Some((rect, path)) = self.export_req.take() {
                    let part = img.region(&rect, Some(ctx.pixels_per_point()));
                    let [w, h] = part.size;
                    let mut bytes = Vec::with_capacity(w * h * 4);
                    for p in &part.pixels {
                        bytes.extend_from_slice(&[p.r(), p.g(), p.b(), 255]);
                    }
                    self.message = match image::RgbaImage::from_raw(w as u32, h as u32, bytes).map(|b| b.save(&path)) {
                        Some(Ok(_)) => trf!("그림으로 저장했습니다: {}", "Image saved {}", path.display()),
                        Some(Err(e)) => trf!("그림을 저장하지 못했습니다: {e}", "Image save failed {e}"),
                        None => tr!("그림을 저장하지 못했습니다.", "Image save failed").into(),
                    };
                }
            }
        }

        // files dropped onto the window
        let dropped: Vec<PathBuf> = ctx.input(|i| i.raw.dropped_files.iter().filter_map(|f| f.path.clone()).collect());
        if !dropped.is_empty() {
            self.open_paths(dropped, ctx);
        }
        self.nav_take_inbox(ctx);

        if self.lib.poll() {
            if !self.lib.reopened.is_empty() {
                let files = std::mem::take(&mut self.lib.reopened);
                self.annots.forget_files(&files);
                self.hip.forget_files(&files);
                if self.text_prompt.as_ref().is_some_and(|(k, _, _)| files.contains(&k.0)) {
                    self.text_prompt = None;
                }
                for v in &mut self.views {
                    if v.current().is_some_and(|k| files.contains(&k.0)) {
                        v.draft = None;
                        v.moving = false;
                        v.last_drag_img = None;
                    }
                    if v.cup_input.as_ref().is_some_and(|(k, _)| files.contains(&k.0)) {
                        v.cup_input = None;
                    }
                }
            }
            self.refresh_views();
            self.nav_focus_step();
            self.nav_test_step();
            if self.lib.scanning == 0 {
                self.message = trf!(
                    "읽기 완료: 영상 파일 {}개{}",
                    "Loaded {} images{}",
                    self.lib.ok_files,
                    if self.lib.failed_files > 0 {
                        trf!(
                            ", 열 수 없는 파일 {}개 (문제 목록 참고)",
                            ", {} failed (see Issues)",
                            self.lib.failed_files
                        )
                    } else {
                        String::new()
                    }
                );
            }
        }

        if !self.pick.is_empty() && self.lib.scanning == 0 && !self.lib.has_demo() {
            let picks = std::mem::take(&mut self.pick);
            for (vi, t) in picks.iter().enumerate().take(4) {
                let t = t.to_lowercase();
                if let Some(r) = self
                    .lib
                    .all_series()
                    .into_iter()
                    .find(|r| self.lib.series(*r).map(|s| s.desc.to_lowercase().contains(&t)).unwrap_or(false))
                {
                    self.assign(vi, r);
                    let n = self.views[vi].stack.len();
                    self.views[vi].index = n / 2;
                }
            }
            let a = self.active;
            self.sync_from(a);
        }
        if let Some(t) = self.start_tab.take() {
            if t == 3 {
                self.select_tab(RibbonTab::Measure);
                self.hip.panel = true;
                self.ribbon_collapsed = false;
            } else {
                self.select_tab(RibbonTab::from_u8(t));
            }
        }
        self.hip.poll(ctx);
        self.apply_restore();
        if self.hip.review && self.ribbon_tab != RibbonTab::Home {
            self.select_tab(RibbonTab::Home);
        }
        self.keyboard(ctx);

        egui::TopBottomPanel::top("ribbon")
            .frame(egui::Frame::none().fill(ribbon::TAB_BG).inner_margin(egui::Margin {
                left: 0.0,
                right: 0.0,
                top: 4.0,
                bottom: 0.0,
            }))
            .show(ctx, |ui| {
                ui.spacing_mut().item_spacing.y = 0.0;
                self.ribbon(ui, ctx);
            });

        egui::TopBottomPanel::bottom("status").show(ctx, |ui| {
            ui.horizontal(|ui| {
                if self.lib.scanning > 0 {
                    ui.spinner();
                    ui.label(trf!("읽는 중 {} / {}", "Reading {} / {}", self.lib.scan_done, self.lib.scan_total));
                    if self.lib.scan_total > 0 {
                        ui.add(egui::ProgressBar::new(self.lib.scan_done as f32 / self.lib.scan_total as f32).desired_width(160.0));
                    }
                } else {
                    if self.hip.review {
                        ui.label(trf!(
                            "HIP 검토   ·   파일 {}개   ·   측정 {}건",
                            "HIP review · {} files · {} cards",
                            self.hip.files.len(),
                            self.hip.files.iter().map(|f| f.data.cards.len()).sum::<usize>()
                        ));
                    } else {
                        ui.label(&self.message);
                    }
                }
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    ui.label(RichText::new(trf!("메모리 {} MB", "Memory {} MB", self.dec.memory_used() / (1024 * 1024))).weak());
                    ui.label(
                        RichText::new(tr!(
                            "DICOMcraft Ortho · 의료기기 미인증",
                            "DICOMcraft Ortho · Uncertified medical device"
                        ))
                        .small()
                        .color(Color32::from_rgb(130, 200, 140)),
                    );
                    if !self.font_ok {
                        ui.label(RichText::new(tr!("한글 글꼴을 찾지 못했습니다", "Korean font missing")).color(Color32::YELLOW));
                    }
                });
            });
        });

        if self.show_problems {
            egui::TopBottomPanel::bottom("problems")
                .resizable(true)
                .default_height(200.0)
                .show(ctx, |ui| {
                    self.problems_panel(ui);
                });
        }
        // never more than 60 % of the window, so the images (or the time line) keep their room
        self.hip_messages(ctx);
        if self.hip.review && !self.hip.files.is_empty() {
            self.hip.review_ui(ctx);
            return;
        }
        if self.hip.panel && !self.nav.timeline {
            egui::SidePanel::right("cup_work")
                .default_width(335.)
                .width_range(295.0..=480.0)
                .resizable(true)
                .show(ctx, |ui| self.cup_panel(ui));
        }
        let max_w = (ctx.screen_rect().width() * 0.6).max(300.0);
        egui::SidePanel::left("series")
            .resizable(true)
            .default_width(260.0)
            .max_width(max_w)
            .show(ctx, |ui| {
                self.series_panel(ui);
            });

        if self.show_tags {
            self.tags_window(ctx);
        }
        self.text_prompt_window(ctx);
        self.help_window(ctx);
        if self.screenshot.is_none() {
            self.updates.show(ctx, !self.hip.idle());
        }

        if self.lib.patients.is_empty() {
            self.nav.timeline = false;
        }
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(Color32::BLACK))
            .show(ctx, |ui| {
                if self.nav.timeline {
                    self.timeline_view(ui);
                    return;
                }
                let full = ui.max_rect();
                let gap = 2.0;
                let cw = (full.width() - gap * (self.cols as f32 - 1.0)) / self.cols as f32;
                let rh = (full.height() - gap * (self.rows as f32 - 1.0)) / self.rows as f32;
                for r in 0..self.rows {
                    for c in 0..self.cols {
                        let vi = r * self.cols + c;
                        let rect = Rect::from_min_size(
                            Pos2::new(full.left() + c as f32 * (cw + gap), full.top() + r as f32 * (rh + gap)),
                            Vec2::new(cw, rh),
                        );
                        self.view_pane(ui, vi, rect);
                    }
                }
            });

        // MicroDicom-style synchronisation of windowing and zoom between panes
        let a = self.active;
        let visible = self.rows * self.cols;
        if self.sync_wl {
            if let Some(wl) = self.views[a].wl {
                let m = self.views[a].modality.clone();
                for vi in 0..visible {
                    if vi != a && self.views[vi].modality == m {
                        self.views[vi].wl = Some(wl);
                    }
                }
            }
        }
        if self.sync_zoom {
            let (z, p) = (self.views[a].zoom, self.views[a].pan);
            for vi in 0..visible {
                if vi != a {
                    self.views[vi].zoom = z;
                    self.views[vi].pan = p;
                }
            }
        }
        // a background job started by a button this frame (3-D surface, whole-series auto-ROI)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn zoom_keeps_off_center_landmark_fixed_with_pan_and_limits() {
        let pane = Rect::from_min_size(Pos2::new(320., 55.), Vec2::new(700., 480.));
        let anchor = Pos2::new(421., 388.);
        let mut v = View::default();
        v.pan = Vec2::new(32., -41.);
        v.zoom = 1.3;
        let image_point = (anchor - pane.center() - v.pan) / v.zoom;
        for factor in [1.2, 1.8, 0.5, 100., 2., 0.0001, 0.1, 4.] {
            v.zoom_at(pane, anchor, factor);
            let actual = pane.center() + v.pan + image_point * v.zoom;
            assert!(actual.distance(anchor) < 0.01);
            assert!((0.05..=40.).contains(&v.zoom));
        }
    }

    #[test]
    fn cup_hit_only_removes_closest_point_after_screen_transform() {
        let mut pts = vec![Pos2::new(3., 4.), Pos2::new(8., 9.), Pos2::new(8., 10.)];
        let project = |p: Pos2| Pos2::new(300. - 5. * p.y, 20. + 5. * p.x);
        assert_eq!(cup_point_at(&pts, Pos2::new(200., 102.), project), None);
        let hit = cup_point_at(&pts, Pos2::new(254., 62.), project).unwrap();
        assert_eq!(hit, 1);
        pts.remove(hit);
        assert!(Cup::fit(Kind::Circle, &pts, None).is_none());
        pts.push(Pos2::new(10., 8.));
        let c = Cup::fit(Kind::Circle, &pts, None).unwrap();
        assert_eq!(c.marks(), pts);
    }

    fn geom(row: [f64; 3], col: [f64; 3], ipp: [f64; 3]) -> Geom {
        Geom {
            ipp,
            row,
            col,
            row_sp: 1.0,
            col_sp: 1.0,
            rows: 64,
            cols: 64,
        }
    }
    fn axial(z: f64) -> Geom {
        geom([1.0, 0.0, 0.0], [0.0, 1.0, 0.0], [0.0, 0.0, z])
    }
    fn sagittal(x: f64) -> Geom {
        geom([0.0, 1.0, 0.0], [0.0, 0.0, -1.0], [x, 0.0, 0.0])
    }

    /// An axial series that also holds one sagittal reference image (as Siemens MPR series do).
    #[test]
    fn a_stray_image_of_another_direction_does_not_drag_the_pane() {
        let mut axl: Vec<Option<Geom>> = vec![Some(sagittal(3.0))];
        axl.extend((0..10).map(|i| Some(axial(i as f64 * 5.0))));
        // the axial pane shows an axial image; a sagittal pane scrolls: the axial pane stays
        assert_eq!(sync_target(&sagittal(20.0), axl[4].as_ref(), &axl), None);
        // another axial pane scrolls: follow to the nearest axial plane (z = 20 -> index 5)
        assert_eq!(sync_target(&axial(21.0), axl[4].as_ref(), &axl), Some(5));
        // no geometry for the shown image: stay
        assert_eq!(sync_target(&axial(21.0), None, &axl), None);
    }
}

fn constrained(t: AnnTool, a: Pos2, p: Pos2, ratio: f32, bounds: Vec2) -> Pos2 {
    let d = p - a;
    let (x, y) = (d.x.abs(), d.y.abs() * ratio);
    match t {
        AnnTool::Line | AnnTool::Cobb => {
            if x >= y {
                Pos2::new(p.x, a.y)
            } else {
                Pos2::new(a.x, p.y)
            }
        }
        AnnTool::Rect | AnnTool::Ellipse => {
            let limit = |a: f32, d: f32, w: f32| if d < 0. { a } else { w - a };
            let l = x
                .max(y)
                .min(limit(a.x, d.x, bounds.x))
                .min(limit(a.y, d.y, bounds.y) * ratio)
                .max(0.);
            a + Vec2::new(l.copysign(d.x), (l / ratio).copysign(d.y))
        }
        _ => p,
    }
}
#[test]
fn shift_drag() {
    let a = Pos2::new(20., 20.);
    let b = Vec2::splat(100.);
    for t in [AnnTool::Line, AnnTool::Cobb] {
        assert_eq!(constrained(t, a, Pos2::new(30., 17.), 2., b), Pos2::new(30., 20.));
        assert_eq!(constrained(t, a, Pos2::new(30., 12.), 2., b), Pos2::new(20., 12.));
    }
    for t in [AnnTool::Rect, AnnTool::Ellipse] {
        assert_eq!(constrained(t, a, Pos2::new(10., 28.), 2., b), Pos2::new(4., 28.));
    }
}
