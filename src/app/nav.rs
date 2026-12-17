//! Left panel: the list of what is open.
//!
//! Three ways to look at it:
//! * tr!("날짜순","By date") (the default): every study of everything opened on one list, study by study, sorted
//!   by its own date whatever patient ID each hospital gave: everything opened together is read
//!   as one person's record. Each study block is tinted with its hospital's colour.
//! * tr!("병원별","By site"): one block per hospital, each on its own clearly different background colour, with
//!   that hospital's studies inside.
//! * tr!("환자별","By patient"): the patient / study / series tree.
//! Order (all three): newest first, oldest first, or the reader's own order: ▲ ▼ on a study
//! (or its right-click menu) moves it, starting from what is on the list. Filters: hospital,
//! kind of study (CT, MR ...). When the names, IDs or birth dates in the files differ, a warning
//! says so. [📅 타임라인] shows everything on a time line in the image area (timeline.rs).

use egui::collapsing_header::CollapsingState;

use super::*;
use crate::library::{Series, Study};

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub(super) enum NavMode {
    /// every study on one list, by its own date
    #[default]
    Date,
    /// one block per hospital, each on its own background colour
    Site,
    /// patient / study / series tree
    Patient,
}

impl NavMode {
    pub fn to_u8(self) -> u8 {
        match self {
            NavMode::Date => 0,
            NavMode::Site => 1,
            NavMode::Patient => 2,
        }
    }
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => NavMode::Site,
            2 => NavMode::Patient,
            _ => NavMode::Date,
        }
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default, Debug)]
pub(super) enum NavOrder {
    #[default]
    NewFirst,
    OldFirst,
    /// the reader's own order (`NavState::custom`)
    Custom,
}

impl NavOrder {
    pub fn to_u8(self) -> u8 {
        match self {
            NavOrder::NewFirst => 0,
            NavOrder::OldFirst => 1,
            NavOrder::Custom => 2,
        }
    }
    /// The reader's own order is not kept between sessions (it names studies of that session).
    pub fn from_u8(v: u8) -> Self {
        match v {
            1 => NavOrder::OldFirst,
            _ => NavOrder::NewFirst,
        }
    }
    fn label(self) -> &'static str {
        match self {
            NavOrder::NewFirst => tr!("최신 날짜 먼저", "Newest first"),
            NavOrder::OldFirst => tr!("오래된 날짜 먼저", "Oldest first"),
            NavOrder::Custom => tr!("직접 정한 순서", "Custom"),
        }
    }
}

#[derive(Default)]
pub(super) struct NavState {
    pub mode: NavMode,
    pub order: NavOrder,
    /// study UIDs in the order the reader put them (NavOrder::Custom); studies opened later
    /// follow, newest first
    pub custom: Vec<String>,
    /// only this hospital (Some("") = studies without a hospital name)
    pub site: Option<String>,
    /// only studies containing this modality
    pub modality: Option<String>,
    /// the time line fills the image area
    pub timeline: bool,
    /// the time line was just opened: scroll it to the newest study
    pub tl_fresh: bool,
    /// study to open and scroll to in the list (after a click on the time line)
    pub reveal: Option<String>,
    /// (checks) card rectangles of the time line last drawn, chronological, and the step of a
    /// simulated click on one of them (DV_TEST_NAV=...,click<n>)
    pub tl_cards: Vec<Rect>,
    pub test_click: Option<(usize, u32)>,
}

impl NavState {
    /// Settings for the screenshot checks: DV_TEST_NAV = comma list of
    /// date | site | patient | old | timeline | move (2nd study to the top) | click<n> (click
    /// the n-th card of the time line, 1 = oldest).
    pub fn from_env() -> Self {
        let mut s = NavState::default();
        if let Ok(v) = std::env::var("DV_TEST_NAV") {
            for t in v.split(',').map(str::trim) {
                match t {
                    "date" => s.mode = NavMode::Date,
                    "site" => s.mode = NavMode::Site,
                    "patient" => s.mode = NavMode::Patient,
                    "old" => s.order = NavOrder::OldFirst,
                    "timeline" => {
                        s.timeline = true;
                        s.tl_fresh = true;
                    }
                    "move" => s.custom = vec!["\u{0}test-move".into()],
                    _ => {
                        if let Some(n) = t.strip_prefix("click").and_then(|n| n.parse::<usize>().ok()) {
                            s.test_click = Some((n.max(1) - 1, 0));
                        }
                    }
                }
            }
        }
        s
    }
}

#[derive(Clone, Copy)]
enum Move {
    Up,
    Down,
    Top,
    Bottom,
}

/// What a click in the list asks for.
enum Act {
    Show(SeriesRef),
    Compare(SeriesRef),
    /// move a study among `peers` (the studies shown beside it, in list order)
    Move {
        uid: String,
        peers: Vec<String>,
        to: Move,
    },
    Timeline,
}

/// One colour pair per hospital: a bright one for text and lines, a dark one for backgrounds.
/// The dark ones are far apart in hue (the first four most of all), so two hospitals' blocks are
/// never mistaken.
const SITE_PAL: [((u8, u8, u8), (u8, u8, u8)); 8] = [
    ((120, 190, 255), (26, 52, 120)), // blue
    ((255, 180, 90), (124, 48, 0)),   // orange
    ((130, 225, 140), (22, 82, 40)),  // green
    ((240, 140, 215), (94, 28, 80)),  // magenta
    ((100, 225, 215), (0, 84, 96)),   // teal
    ((250, 130, 120), (116, 24, 32)), // red
    ((240, 225, 110), (96, 100, 0)),  // olive yellow
    ((180, 160, 255), (78, 34, 128)), // violet
];
/// studies without a hospital name: grey
const NO_SITE: ((u8, u8, u8), (u8, u8, u8)) = ((190, 190, 190), (56, 58, 64));

/// (bright, dark background) colour of a hospital; `sites` = `Library::institutions()`.
pub(super) fn site_pal(sites: &[String], name: &str) -> (Color32, Color32) {
    let ((r, g, b), (br, bg, bb)) = if name.is_empty() {
        NO_SITE
    } else {
        let i = sites.iter().filter(|s| !s.is_empty()).position(|s| s == name).unwrap_or(0);
        SITE_PAL[i % SITE_PAL.len()]
    };
    (Color32::from_rgb(r, g, b), Color32::from_rgb(br, bg, bb))
}

/// The same colour, darker (f < 1) or lighter (f > 1).
pub(super) fn shade(c: Color32, f: f32) -> Color32 {
    let m = |v: u8| (v as f32 * f).round().clamp(0.0, 255.0) as u8;
    Color32::from_rgb(m(c.r()), m(c.g()), m(c.b()))
}

pub(super) fn site_name(s: &str) -> &str {
    if s.is_empty() {
        tr!("병원 정보 없음", "Unknown site")
    } else {
        s
    }
}

/// Days since 1970-01-01 of a DICOM date (YYYYMMDD).
pub(super) fn days(d: &str) -> Option<i64> {
    let d = d.trim();
    if d.len() != 8 || !d.chars().all(|c| c.is_ascii_digit()) {
        return None;
    }
    let (y, m, dd): (i64, i64, i64) = (d[0..4].parse().ok()?, d[4..6].parse().ok()?, d[6..8].parse().ok()?);
    if !(1..=12).contains(&m) || !(1..=31).contains(&dd) {
        return None;
    }
    // civil-to-days (H. Hinnant)
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let mp = (m + 9) % 12;
    let doy = (153 * mp + 2) / 5 + dd - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    Some(era * 146_097 + doe - 719_468)
}

/// Time between two studies, e.g. "3주", "5개월", "2년 1개월".
pub(super) fn gap_text(newer: &str, older: &str) -> Option<String> {
    let n = days(newer)? - days(older)?;
    if n <= 0 {
        return None;
    }
    Some(if n < 14 {
        trf!("{n}일", "{n} days")
    } else if n < 61 {
        trf!("{}주", "{} wk", n / 7)
    } else if n < 365 {
        trf!("{}개월", "{} mo", (n as f64 / 30.44).round() as i64)
    } else {
        let months = (n as f64 / 30.44).round() as i64;
        let (y, m) = (months / 12, months % 12);
        if m == 0 {
            trf!("{y}년", "{y} yr")
        } else {
            trf!("{y}년 {m}개월", "{y} yr {m} mo")
        }
    })
}

/// Time between two dates in either order.
fn gap_either(a: &str, b: &str) -> Option<String> {
    gap_text(a, b).or_else(|| gap_text(b, a))
}

pub(super) fn weekday(d: &str) -> &'static str {
    match days(d) {
        // 1970-01-01 was a Thursday
        Some(n) => [
            tr!("목", "Thu"),
            tr!("금", "Fri"),
            tr!("토", "Sat"),
            tr!("일", "Sun"),
            tr!("월", "Mon"),
            tr!("화", "Tue"),
            tr!("수", "Wed"),
        ][n.rem_euclid(7) as usize],
        None => "",
    }
}

/// "2026-12-01 (화)", or the date as written when it is not a full date.
pub(super) fn date_long(d: &str) -> String {
    if days(d).is_some() {
        format!("{} ({})", fmt_date(d), weekday(d))
    } else if d.trim().is_empty() {
        tr!("날짜 없음", "Undated").into()
    } else {
        fmt_date(d)
    }
}

const ARROW_W: f32 = 18.0;

/// Small borderless ▲ / ▼ button, ARROW_W wide.
fn arrow(ui: &mut egui::Ui, glyph: &str, enabled: bool, tip: &str) -> bool {
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(ARROW_W, 15.0), if enabled { Sense::click() } else { Sense::hover() });
    let col = if !enabled {
        Color32::from_gray(80)
    } else if resp.hovered() {
        Color32::WHITE
    } else {
        Color32::from_gray(185)
    };
    if enabled && resp.hovered() {
        ui.painter().rect_filled(rect, 3.0, Color32::from_white_alpha(25));
    }
    ui.painter()
        .text(rect.center(), Align2::CENTER_CENTER, glyph, FontId::proportional(10.0), col);
    enabled && resp.on_hover_text(tip).clicked()
}

impl ViewerApp {
    pub(super) fn series_panel(&mut self, ui: &mut egui::Ui) {
        ui.horizontal(|ui| {
            ui.heading(tr!("환자 / 검사","Patient / Study"));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                let on = self.nav.timeline;
                let b = egui::Button::new(RichText::new(tr!("📅 타임라인","Timeline")).strong().color(Color32::WHITE))
                    .fill(if on { Color32::from_rgb(46, 120, 205) } else { Color32::from_rgb(30, 60, 98) })
                    .stroke(Stroke::new(1.0_f32, Color32::from_rgb(95, 165, 245)))
                    .rounding(4.0);
                let tip = if on {
                    tr!("타임라인을 닫고 영상으로 돌아갑니다 (Esc)","Back to viewer (Esc)")
                } else {
                    tr!("열린 모든 검사를 날짜순 타임라인으로 크게 봅니다 (병원마다 다른 색 줄).\n검사나 시리즈를 누르면 그 영상으로 돌아갑니다. (Ctrl+T)","Browse studies by date and site (Ctrl+T)")
                };
                if ui.add_enabled(!self.lib.patients.is_empty(), b).on_hover_text(tip).clicked() {
                    self.nav_set_timeline(!on);
                }
            });
        });
        let demo = self.lib.has_demo();
        if !demo {
            ui.horizontal(|ui| {
                for (m, label, tip) in [
                    (
                        NavMode::Date,
                        tr!("날짜순", "By date"),
                        tr!(
                            "모든 검사를 검사 날짜대로 한 줄로 정렬합니다 (환자·병원과 상관없이 검사 단위)",
                            "Sort all studies by date"
                        ),
                    ),
                    (
                        NavMode::Site,
                        tr!("병원별", "By site"),
                        tr!(
                            "병원마다 따로 묶어, 병원별로 배경색을 완전히 다르게 보여줍니다",
                            "Group studies by hospital"
                        ),
                    ),
                    (
                        NavMode::Patient,
                        tr!("환자별", "By patient"),
                        tr!("환자 → 검사 → 시리즈 목록", "Patient → Study → Series"),
                    ),
                ] {
                    if ui
                        .selectable_label(self.nav.mode == m, RichText::new(label).strong())
                        .on_hover_text(tip)
                        .clicked()
                    {
                        self.nav.mode = m;
                    }
                }
            });
        }
        if self.lib.patients.is_empty() {
            ui.add_space(8.0);
            ui.label(tr!("열린 영상이 없습니다.", "No images open."));
        }
        if demo {
            ui.add_space(4.0);
            ui.label(
                RichText::new(tr!(
                    "파일이나 폴더를 이 창으로 끌어다 놓거나\n위의 [폴더 열기]를 누르세요.\n아래는 연습용 예시 영상입니다.",
                    "Drop files or folders here or open a folder. Demo below."
                ))
                .color(Color32::from_rgb(170, 190, 210)),
            );
        }
        if !self.nav.timeline {
            let vi = self.active;
            let v = &self.views[vi];
            let n = v.stack.len();
            if n > 1 {
                let mut next = v.index;
                let label = |i: usize| {
                    let measured = !self.annots.list(&v.stack[i]).is_empty();
                    format!("{} / {}{}", i + 1, n, if measured { tr!("  · 측정", "  · ROI") } else { "" })
                };
                ui.horizontal(|ui| {
                    ui.label(tr!("현재 영상", "Current image"));
                    if ui.add_enabled(next > 0, egui::Button::new("◀")).clicked() {
                        next -= 1;
                    }
                    egui::ComboBox::from_id_salt("image_index")
                        .selected_text(label(next))
                        .width(114.)
                        .show_ui(ui, |ui| {
                            egui::ScrollArea::vertical()
                                .max_height(240.)
                                .show_rows(ui, ui.spacing().interact_size.y, n, |ui, rows| {
                                    for i in rows {
                                        ui.selectable_value(&mut next, i, label(i));
                                    }
                                });
                        });
                    if ui.add_enabled(next + 1 < n, egui::Button::new("▶")).clicked() {
                        next += 1;
                    }
                });
                if next != v.index {
                    self.views[vi].playing = false;
                    self.views[vi].index = next;
                    self.sync_from(vi);
                }
            }
        }
        let mut act: Option<Act> = None;
        let mut want_thumbs: Vec<(String, ImgKey)> = Vec::new();
        if demo {
            ui.separator();
            let all = self.nav_order();
            let sites = self.lib.institutions();
            egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
                self.nav_by_patient(ui, &all, &sites, &mut act, &mut want_thumbs);
            });
        } else {
            self.nav_list(ui, &mut act, &mut want_thumbs);
        }
        match act {
            Some(Act::Show(r)) => {
                let a = self.active;
                self.assign(a, r);
                self.nav.timeline = false;
            }
            Some(Act::Compare(r)) => {
                self.nav.timeline = false;
                self.nav_compare(r);
            }
            Some(Act::Move { uid, peers, to }) => self.nav_move(&uid, &peers, to),
            Some(Act::Timeline) => self.nav_set_timeline(true),
            None => {}
        }
        self.nav_thumbs(ui.ctx(), want_thumbs);
    }

    /// Build the thumbnails whose image is ready and ask for the rest (a few per frame).
    pub(super) fn nav_thumbs(&mut self, ctx: &egui::Context, mut want: Vec<(String, ImgKey)>) {
        let mut seen = std::collections::HashSet::new();
        want.retain(|(uid, _)| seen.insert(uid.clone()));
        for (uid, key) in want.into_iter().take(6) {
            match self.dec.get(&key, false) {
                Entry::Ready(img) => {
                    if let Some(f) = img.frames.get(img.frames.len() / 2) {
                        let (c, w) = img.window.unwrap_or_else(|| render::auto_window(f));
                        let ci = render::thumbnail(f, c, w, img.monochrome1, 96);
                        let tex = ctx.load_texture(format!("thumb-{uid}"), ci, TextureOptions::LINEAR);
                        self.thumbs.insert(uid, tex);
                        if img.approx_bytes > 16 * 1024 * 1024 && !self.views.iter().any(|v| v.current().is_some_and(|k| k.0 == key)) {
                            self.dec.forget(&key);
                        }
                    }
                }
                Entry::Failed(_) => {
                    let ci = ColorImage::new([8, 8], Color32::from_rgb(120, 40, 40));
                    let tex = ctx.load_texture(format!("thumb-{uid}"), ci, TextureOptions::NEAREST);
                    self.thumbs.insert(uid, tex);
                }
                Entry::Loading => {}
            }
        }
    }

    /// The thumbnail of a series; when there is none yet, asks for it (None for the very large
    /// images of the CTA v2 tab, which are not decoded only for a thumbnail).
    pub(super) fn nav_thumb(&self, r: &Series, want: &mut Vec<(String, ImgKey)>) -> Option<TextureHandle> {
        if let Some(t) = self.thumbs.get(&r.uid) {
            return Some(t.clone());
        }
        if let Some(mid) = r.items.get(r.items.len() / 2) {
            want.push((r.uid.clone(), mid.key.clone()));
        }
        None
    }

    /// Every study, in the order the list shows them (before filters).
    pub(super) fn nav_order(&self) -> Vec<(usize, usize)> {
        let line = self.lib.timeline();
        let study = |k: &(usize, usize)| &self.lib.patients[k.0].studies[k.1];
        match self.nav.order {
            NavOrder::NewFirst => line,
            NavOrder::OldFirst => {
                // oldest first; studies without a date stay at the end
                let (mut dated, undated): (Vec<_>, Vec<_>) = line.into_iter().partition(|k| !study(k).date.trim().is_empty());
                dated.reverse();
                dated.extend(undated);
                dated
            }
            NavOrder::Custom => {
                let mut v = line;
                v.sort_by_key(|k| self.nav.custom.iter().position(|u| *u == study(k).uid).unwrap_or(usize::MAX));
                v
            }
        }
    }

    /// Move a study up / down among the studies shown beside it; the list then keeps the
    /// reader's own order.
    fn nav_move(&mut self, uid: &str, peers: &[String], to: Move) {
        let Some(i) = peers.iter().position(|u| u == uid) else { return };
        let j = match to {
            Move::Up => i.checked_sub(1),
            Move::Down => (i + 1 < peers.len()).then_some(i + 1),
            Move::Top => (i > 0).then_some(0),
            Move::Bottom => (i + 1 < peers.len()).then(|| peers.len() - 1),
        };
        let Some(j) = j else { return };
        let mut full: Vec<String> = self
            .nav_order()
            .iter()
            .map(|k| self.lib.patients[k.0].studies[k.1].uid.clone())
            .collect();
        let (Some(a), Some(b)) = (full.iter().position(|u| u == uid), full.iter().position(|u| *u == peers[j])) else {
            return;
        };
        match to {
            Move::Up | Move::Down => full.swap(a, b),
            Move::Top | Move::Bottom => {
                let x = full.remove(a);
                let b = full.iter().position(|u| *u == peers[j]).unwrap_or(0);
                full.insert(if matches!(to, Move::Top) { b } else { b + 1 }, x);
            }
        }
        self.nav.custom = full;
        self.nav.order = NavOrder::Custom;
        self.message = tr!(
            "검사 순서를 바꿨습니다. [정렬]에서 날짜순으로 되돌릴 수 있습니다.",
            "Order changed. Use Sort to restore date order."
        )
        .into();
    }

    /// Show a series in a second pane beside the one in use, to compare two dates.
    pub(super) fn nav_compare(&mut self, r: SeriesRef) {
        if self.rows * self.cols < 2 {
            self.rows = 1;
            self.cols = 2;
        }
        let target = if self.active == 0 { 1 } else { 0 };
        self.assign(target, r);
        let n = self.views[target].stack.len();
        self.views[target].index = n / 2;
        let a = self.active;
        self.sync_from(a);
        if let (Some(st), Some(se)) = (self.lib.study(r), self.lib.series(r)) {
            self.message = trf!(
                "비교: {} {} 을(를) {}번 칸에 열었습니다.",
                "Compare {} {} in pane {}",
                fmt_date(&st.date),
                if se.desc.is_empty() { &se.modality } else { &se.desc },
                target + 1
            );
        }
    }

    /// Who the images belong to: everything is read as one person; say so when the files disagree.
    fn nav_who(&self, ui: &mut egui::Ui) {
        let mut ids: Vec<(String, String, String)> = Vec::new();
        for p in &self.lib.patients {
            let k = (p.name.clone(), p.id.clone(), p.birth.clone());
            if !ids.contains(&k) {
                ids.push(k);
            }
        }
        if let Some(p) = self.lib.patients.first() {
            let mut head = if p.name.is_empty() {
                tr!("(이름 없음)", "(no name)").to_string()
            } else {
                p.name.clone()
            };
            if !p.sex.is_empty() {
                head += &format!("  {}", p.sex);
            }
            if !p.birth.is_empty() {
                head += &format!("  {}", fmt_date(&p.birth));
            }
            ui.label(RichText::new(head).strong().size(15.0));
        }
        if ids.len() > 1 {
            let mut births: Vec<&str> = ids.iter().map(|k| k.2.as_str()).filter(|b| !b.is_empty()).collect();
            births.sort();
            births.dedup();
            let names: std::collections::BTreeSet<&str> = ids.iter().map(|k| k.0.as_str()).filter(|n| !n.is_empty()).collect();
            let serious = births.len() > 1 || names.len() > 1;
            let (fill, txt) = if serious {
                (
                    Color32::from_rgb(120, 30, 30),
                    tr!(
                        "환자 이름 또는 생년월일이 서로 다른 자료가 섞여 있습니다. 같은 사람의 영상인지 꼭 확인하세요.",
                        "Patient names or birth dates differ. Verify patient identity."
                    ),
                )
            } else {
                (
                    Color32::from_rgb(90, 70, 20),
                    tr!(
                        "병원마다 등록번호가 달라 환자 번호가 여러 개입니다. 함께 연 영상을 한 환자 자료로 보고 같이 보여줍니다.",
                        "Multiple patient IDs. Check these studies belong together."
                    ),
                )
            };
            let list: Vec<String> = ids
                .iter()
                .map(|(n, i, b)| {
                    format!(
                        "{}  {}  {}",
                        if n.is_empty() { tr!("(이름 없음)", "(no name)") } else { n },
                        if i.is_empty() { "-" } else { i },
                        fmt_date(b)
                    )
                })
                .collect();
            egui::Frame::none()
                .fill(fill)
                .rounding(4.0)
                .inner_margin(6.0)
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    ui.label(RichText::new(format!("⚠ {txt}")).color(Color32::WHITE).small());
                })
                .response
                .on_hover_text(trf!(
                    "파일에 적힌 환자 정보 (이름 · 번호 · 생년월일):\n{}",
                    "Patient name, ID and date of birth\n{}",
                    list.join("\n")
                ));
        }
    }

    /// Summary, order and filters, then the list in the chosen mode.
    fn nav_list(&mut self, ui: &mut egui::Ui, act: &mut Option<Act>, want: &mut Vec<(String, ImgKey)>) {
        let order = self.nav_order();
        let sites = self.lib.institutions();
        let study = |&(pi, si): &(usize, usize)| -> &Study { &self.lib.patients[pi].studies[si] };
        if self.nav.mode != NavMode::Patient {
            self.nav_who(ui);
        }

        // --- summary
        let mut dates: Vec<&str> = order
            .iter()
            .map(|k| study(k).date.as_str())
            .filter(|d| !d.trim().is_empty())
            .collect();
        dates.sort();
        let span = match (dates.first(), dates.last()) {
            (Some(a), Some(b)) if a != b => format!(" · {} ~ {}", fmt_date(a), fmt_date(b)),
            (Some(a), _) => format!(" · {}", fmt_date(a)),
            _ => String::new(),
        };
        let named = sites.iter().filter(|s| !s.is_empty()).count();
        ui.label(
            RichText::new(trf!(
                "검사 {}건{span} · 병원 {}곳",
                "{} studies{span} · {} sites",
                order.len(),
                named.max(if sites.is_empty() { 0 } else { 1 })
            ))
            .small()
            .weak(),
        );

        // --- order and filters
        let mut mods: Vec<String> = Vec::new();
        for k in &order {
            for m in Library::study_modalities(study(k)) {
                if !mods.contains(&m) {
                    mods.push(m);
                }
            }
        }
        mods.sort();
        let count_site = |s: &str| order.iter().filter(|k| study(k).institution == s).count();
        let mut site = self.nav.site.clone();
        let mut modality = self.nav.modality.clone();
        let mut ord = self.nav.order;
        ui.horizontal_wrapped(|ui| {
            egui::ComboBox::from_id_salt("nav-order")
                .width(118.0)
                .selected_text(trf!(
                    "정렬: {}",
                    "Sort · {}",
                    match ord {
                        NavOrder::NewFirst => tr!("최신 먼저", "Newest"),
                        NavOrder::OldFirst => tr!("오래된 먼저", "Oldest"),
                        NavOrder::Custom => tr!("직접", "Custom order"),
                    }
                ))
                .show_ui(ui, |ui| {
                    ui.selectable_value(&mut ord, NavOrder::NewFirst, NavOrder::NewFirst.label());
                    ui.selectable_value(&mut ord, NavOrder::OldFirst, NavOrder::OldFirst.label());
                    if ui
                        .add_enabled(
                            !self.nav.custom.is_empty(),
                            egui::SelectableLabel::new(ord == NavOrder::Custom, NavOrder::Custom.label()),
                        )
                        .on_hover_text(tr!(
                            "검사 옆 ▲ ▼ (또는 오른쪽 클릭)으로 순서를 바꾸면 그 순서가 됩니다",
                            "Use ▲ ▼ or right-click to reorder"
                        ))
                        .on_disabled_hover_text(tr!(
                            "검사 옆 ▲ ▼ (또는 오른쪽 클릭)으로 순서를 바꾸면 그 순서가 됩니다",
                            "Use ▲ ▼ or right-click to reorder"
                        ))
                        .clicked()
                    {
                        ord = NavOrder::Custom;
                    }
                })
                .response
                .on_hover_text(tr!("검사 순서. 검사 옆 ▲ ▼로 직접 바꿀 수도 있습니다", "Reorder studies using ▲ ▼"));
            if sites.len() > 1 {
                egui::ComboBox::from_id_salt("nav-site")
                    .width(118.0)
                    .selected_text(match &site {
                        None => tr!("병원: 전체", "All sites").to_string(),
                        Some(s) => site_name(s).to_string(),
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut site, None, trf!("전체 ({})", "All ({})", order.len()));
                        for s in &sites {
                            let t = RichText::new(format!("● {} ({})", site_name(s), count_site(s))).color(site_pal(&sites, s).0);
                            ui.selectable_value(&mut site, Some(s.clone()), t);
                        }
                    });
            }
            if mods.len() > 1 {
                egui::ComboBox::from_id_salt("nav-mod")
                    .width(80.0)
                    .selected_text(modality.clone().unwrap_or_else(|| tr!("종류: 전체", "All types").into()))
                    .show_ui(ui, |ui| {
                        ui.selectable_value(&mut modality, None, tr!("전체", "All"));
                        for m in &mods {
                            ui.selectable_value(&mut modality, Some(m.clone()), m);
                        }
                    });
            }
        });
        // a filter left over from files that were closed
        if site.as_ref().is_some_and(|s| !sites.contains(s)) {
            site = None;
        }
        if modality.as_ref().is_some_and(|m| !mods.contains(m)) {
            modality = None;
        }
        let pass = |k: &(usize, usize), site: &Option<String>, modality: &Option<String>| {
            site.as_ref().map_or(true, |s| &study(k).institution == s)
                && modality.as_ref().map_or(true, |m| Library::study_modalities(study(k)).contains(m))
        };
        // a study picked on the time line must not be hidden by a filter
        if let Some(u) = &self.nav.reveal {
            if order.iter().any(|k| &study(k).uid == u && !pass(k, &site, &modality)) {
                site = None;
                modality = None;
            }
        }
        ui.separator();

        let shown: Vec<(usize, usize)> = order.iter().copied().filter(|k| pass(k, &site, &modality)).collect();
        egui::ScrollArea::vertical().auto_shrink([false, false]).show(ui, |ui| {
            match self.nav.mode {
                NavMode::Date => self.nav_by_date(ui, &shown, &sites, act, want),
                NavMode::Site => self.nav_by_site(ui, &shown, &sites, act, want),
                NavMode::Patient => self.nav_by_patient(ui, &shown, &sites, act, want),
            }
            if shown.is_empty() && !order.is_empty() {
                ui.label(RichText::new(tr!("고른 조건에 맞는 검사가 없습니다.", "No matching studies.")).weak());
            }
        });
        if ord != self.nav.order {
            self.nav.order = ord;
        }
        self.nav.site = site;
        self.nav.modality = modality;
        self.nav.reveal = None;
    }

    /// tr!("날짜순","By date"): one list of studies; year headings and the time between studies when the order
    /// is by date.
    fn nav_by_date(
        &self,
        ui: &mut egui::Ui,
        shown: &[(usize, usize)],
        sites: &[String],
        act: &mut Option<Act>,
        want: &mut Vec<(String, ImgKey)>,
    ) {
        let by_date = self.nav.order != NavOrder::Custom;
        let peers: Vec<String> = shown.iter().map(|k| self.lib.patients[k.0].studies[k.1].uid.clone()).collect();
        if !by_date {
            ui.label(
                RichText::new(tr!("직접 정한 순서 (▲ ▼로 바꿈)", "Custom (▲ ▼)"))
                    .small()
                    .color(Color32::from_rgb(150, 190, 240)),
            );
        }
        let mut year: Option<String> = None;
        let mut prev: Option<&Study> = None;
        for (pos, k) in shown.iter().enumerate() {
            let s = &self.lib.patients[k.0].studies[k.1];
            if by_date {
                let y = s.date.get(0..4).unwrap_or("").to_string();
                if year.as_deref() != Some(y.as_str()) {
                    ui.add_space(4.0);
                    ui.label(
                        RichText::new(if y.trim().is_empty() {
                            tr!("날짜 없음", "Undated").to_string()
                        } else {
                            trf!("{y}년", "{y} yr")
                        })
                        .strong()
                        .color(Color32::from_gray(200)),
                    );
                    year = Some(y);
                } else if let Some(gap) = prev.and_then(|p| gap_either(&p.date, &s.date)) {
                    ui.label(RichText::new(format!("   ↕ {gap}")).small().color(Color32::from_gray(120)));
                }
            }
            prev = Some(s);
            let (accent, bg) = site_pal(sites, &s.institution);
            let open = pos == 0;
            self.study_block(ui, *k, &peers, pos, accent, bg, true, open, act, want);
            ui.add_space(3.0);
        }
    }

    /// tr!("병원별","By site"): one block per hospital on its own background colour, the studies inside in
    /// list order. Hospitals follow the order of their first study on the list.
    fn nav_by_site(
        &self,
        ui: &mut egui::Ui,
        shown: &[(usize, usize)],
        sites: &[String],
        act: &mut Option<Act>,
        want: &mut Vec<(String, ImgKey)>,
    ) {
        let study = |k: &(usize, usize)| &self.lib.patients[k.0].studies[k.1];
        let mut groups: Vec<(String, Vec<(usize, usize)>)> = Vec::new();
        for k in shown {
            let n = &study(k).institution;
            match groups.iter_mut().find(|g| &g.0 == n) {
                Some(g) => g.1.push(*k),
                None => groups.push((n.clone(), vec![*k])),
            }
        }
        let by_date = self.nav.order != NavOrder::Custom;
        for (gi, (name, ks)) in groups.iter().enumerate() {
            let (accent, bg) = site_pal(sites, name);
            let peers: Vec<String> = ks.iter().map(|k| study(k).uid.clone()).collect();
            let mut ds: Vec<&str> = ks.iter().map(|k| study(k).date.as_str()).filter(|d| !d.trim().is_empty()).collect();
            ds.sort();
            let span = match (ds.first(), ds.last()) {
                (Some(a), Some(b)) if a != b => format!(" · {} ~ {}", fmt_date(a), fmt_date(b)),
                (Some(a), _) => format!(" · {}", fmt_date(a)),
                _ => String::new(),
            };
            let reveal_here = self.nav.reveal.as_ref().is_some_and(|u| peers.contains(u));
            egui::Frame::none()
                .fill(bg)
                .stroke(Stroke::new(2.0_f32, accent))
                .rounding(7.0)
                .inner_margin(egui::Margin::same(6.0))
                .show(ui, |ui| {
                    ui.set_width(ui.available_width());
                    let id = ui.make_persistent_id(("nav-site-block", name));
                    let mut st = CollapsingState::load_with_default_open(ui.ctx(), id, true);
                    if reveal_here {
                        st.set_open(true);
                    }
                    let mut clicked = false;
                    let mut hr = st.show_header(ui, |ui| {
                        let mut job = egui::text::LayoutJob::default();
                        let f = |size: f32, c: Color32| egui::TextFormat {
                            font_id: FontId::proportional(size),
                            color: c,
                            ..Default::default()
                        };
                        job.append("● ", 0.0, f(15.0, accent));
                        job.append(site_name(name), 0.0, f(15.0, Color32::WHITE));
                        job.append(&trf!("\n검사 {}건{span}", "\n{} studies{span}", ks.len()), 0.0, f(11.5, accent));
                        let r = ui.add(egui::Label::new(job).wrap().sense(Sense::click()));
                        if r.on_hover_text(trf!(
                            "{} 의 검사만 모았습니다. 누르면 접고 폅니다.",
                            "{} studies. Click to expand or collapse.",
                            site_name(name)
                        ))
                        .clicked()
                        {
                            clicked = true;
                        }
                    });
                    if clicked {
                        hr.toggle();
                    }
                    hr.body_unindented(|ui| {
                        ui.add_space(4.0);
                        let mut prev: Option<&Study> = None;
                        for (pos, k) in ks.iter().enumerate() {
                            let s = study(k);
                            if by_date {
                                if let Some(gap) = prev.and_then(|p| gap_either(&p.date, &s.date)) {
                                    ui.label(RichText::new(format!("   ↕ {gap}")).small().color(shade(accent, 0.8)));
                                }
                            }
                            prev = Some(s);
                            self.study_block(ui, *k, &peers, pos, accent, shade(bg, 0.6), false, gi == 0 && pos == 0, act, want);
                            ui.add_space(3.0);
                        }
                    });
                });
            ui.add_space(8.0);
        }
    }

    /// tr!("환자별","By patient"): patient → studies (in list order) → series.
    fn nav_by_patient(
        &self,
        ui: &mut egui::Ui,
        shown: &[(usize, usize)],
        sites: &[String],
        act: &mut Option<Act>,
        want: &mut Vec<(String, ImgKey)>,
    ) {
        for (pi, p) in self.lib.patients.iter().enumerate() {
            let ks: Vec<(usize, usize)> = shown.iter().copied().filter(|k| k.0 == pi).collect();
            if ks.is_empty() && !p.studies.is_empty() {
                continue;
            }
            let peers: Vec<String> = ks.iter().map(|k| p.studies[k.1].uid.clone()).collect();
            let reveal_here = self.nav.reveal.as_ref().is_some_and(|u| peers.contains(u));
            let head = format!(
                "{}  {}{}",
                if p.name.is_empty() {
                    tr!("(이름 없음)", "(no name)")
                } else {
                    &p.name
                },
                p.id,
                if p.sex.is_empty() { String::new() } else { format!("  {}", p.sex) }
            );
            let mut h = egui::CollapsingHeader::new(RichText::new(head).strong())
                .id_salt(("pat", &p.id, &p.name))
                .default_open(true);
            if reveal_here {
                h = h.open(Some(true));
            }
            h.show(ui, |ui| {
                for (pos, k) in ks.iter().enumerate() {
                    let (accent, bg) = site_pal(sites, &p.studies[k.1].institution);
                    self.study_block(ui, *k, &peers, pos, accent, bg, true, true, act, want);
                    ui.add_space(3.0);
                }
            });
        }
    }

    /// One study: a block on its hospital's colour with date, kinds of image, hospital,
    /// description; ▲ ▼ to move it; the series inside.
    #[allow(clippy::too_many_arguments)]
    fn study_block(
        &self,
        ui: &mut egui::Ui,
        k: (usize, usize),
        peers: &[String],
        pos: usize,
        accent: Color32,
        fill: Color32,
        show_site: bool,
        open_default: bool,
        act: &mut Option<Act>,
        want: &mut Vec<(String, ImgKey)>,
    ) {
        let (pi, si) = k;
        let p = &self.lib.patients[pi];
        let s = &p.studies[si];
        let active_uid = self.views[self.active].series_uid.as_deref();
        let has_active = s.series.iter().any(|r| Some(r.uid.as_str()) == active_uid);
        let reveal = self.nav.reveal.as_deref() == Some(s.uid.as_str());
        let mods = Library::study_modalities(s);

        let mut job = egui::text::LayoutJob::default();
        let f = |size: f32, c: Color32| egui::TextFormat {
            font_id: FontId::proportional(size),
            color: c,
            ..Default::default()
        };
        job.append(&date_long(&s.date), 0.0, f(13.0, Color32::from_gray(240)));
        job.append(&format!("  {}", mods.join("·")), 0.0, f(13.0, Color32::from_rgb(170, 210, 255)));
        let mut second = String::new();
        if show_site {
            job.append(&format!("\n● {}", site_name(&s.institution)), 0.0, f(11.5, accent));
        } else {
            second.push('\n');
        }
        if !s.desc.is_empty() {
            second += &format!("{}{}", if show_site { "  " } else { "" }, s.desc);
        }
        second += &format!("{}({})", if second.trim().is_empty() { "" } else { "  " }, s.series.len());
        job.append(&second, 0.0, f(11.5, Color32::from_gray(195)));
        let tip = trf!(
            "{} {}\n병원: {}\n환자: {} {}\n폴더: {}\n▲ ▼ 또는 오른쪽 클릭: 순서 바꾸기",
            "{} {}\nSite {}\nPatient {} {}\nFolder {}\n▲ ▼ or right-click to reorder",
            fmt_date(&s.date),
            fmt_time(&s.time),
            site_name(&s.institution),
            if p.name.is_empty() {
                tr!("(이름 없음)", "(no name)")
            } else {
                &p.name
            },
            p.id,
            s.folder
        );
        let movable = peers.len() > 1;
        let n = peers.len();
        let uid = s.uid.clone();
        let mv = |to: Move| Act::Move {
            uid: uid.clone(),
            peers: peers.to_vec(),
            to,
        };

        let resp = egui::Frame::none()
            .fill(fill)
            .stroke(Stroke::new(
                if has_active { 2.0_f32 } else { 1.0 },
                if has_active { accent } else { accent.gamma_multiply(0.5) },
            ))
            .rounding(5.0)
            .inner_margin(egui::Margin {
                left: 2.0,
                right: 3.0,
                top: 3.0,
                bottom: 3.0,
            })
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                let id = ui.make_persistent_id(("nav-study", &s.uid));
                let mut st = CollapsingState::load_with_default_open(ui.ctx(), id, open_default || has_active);
                if reveal {
                    st.set_open(true);
                }
                let mut clicked = false;
                let mut hr = st.show_header(ui, |ui| {
                    // room for the ▲ ▼ column and the gap before it (exactly, or the panel grows
                    // a little every frame)
                    let bw = if movable {
                        ARROW_W + ui.spacing().item_spacing.x + 1.0
                    } else {
                        0.0
                    };
                    let lw = (ui.available_width() - bw).max(40.0);
                    let r = ui
                        .allocate_ui_with_layout(Vec2::new(lw, 0.0), egui::Layout::top_down(egui::Align::Min), |ui| {
                            ui.set_width(lw);
                            ui.add(egui::Label::new(job).wrap().sense(Sense::click()))
                        })
                        .inner;
                    if r.clicked() {
                        clicked = true;
                    }
                    r.on_hover_text(tip).context_menu(|ui| {
                        if movable {
                            for (to, label, ok) in [
                                (Move::Up, tr!("▲ 위로", "▲ Up"), pos > 0),
                                (Move::Down, tr!("▼ 아래로", "▼ Down"), pos + 1 < n),
                                (Move::Top, tr!("맨 위로", "Move to top"), pos > 0),
                                (Move::Bottom, tr!("맨 아래로", "Move to bottom"), pos + 1 < n),
                            ] {
                                if ui.add_enabled(ok, egui::Button::new(label)).clicked() {
                                    *act = Some(mv(to));
                                    ui.close_menu();
                                }
                            }
                            ui.separator();
                        }
                        if ui.button(tr!("📅 타임라인으로 보기", "Open timeline")).clicked() {
                            *act = Some(Act::Timeline);
                            ui.close_menu();
                        }
                    });
                    if movable {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 0.0;
                            if arrow(ui, "▲", pos > 0, tr!("이 검사를 위로", "Move study up")) {
                                *act = Some(mv(Move::Up));
                            }
                            if arrow(ui, "▼", pos + 1 < n, tr!("이 검사를 아래로", "Move study down")) {
                                *act = Some(mv(Move::Down));
                            }
                        });
                    }
                });
                if clicked {
                    hr.toggle();
                }
                hr.body_unindented(|ui| {
                    ui.add_space(2.0);
                    for (ri, r) in s.series.iter().enumerate() {
                        self.series_card(
                            ui,
                            r,
                            SeriesRef {
                                patient: pi,
                                study: si,
                                series: ri,
                            },
                            act,
                            want,
                        );
                    }
                });
            })
            .response;
        if reveal {
            ui.scroll_to_rect(resp.rect, Some(egui::Align::Min));
        }
    }

    /// One series in the list: thumbnail, number, description, image count.
    fn series_card(&self, ui: &mut egui::Ui, r: &Series, this: SeriesRef, act: &mut Option<Act>, want: &mut Vec<(String, ImgKey)>) {
        let sel = self.views[self.active].series_uid.as_deref() == Some(r.uid.as_str());
        let (fill, text, sub) = match sel {
            true => (Color32::from_rgb(38, 70, 110), Color32::from_gray(235), Color32::from_gray(170)),
            false => (Color32::from_rgb(36, 40, 47), Color32::from_gray(220), Color32::from_gray(150)),
        };
        let frame = egui::Frame::none()
            .fill(fill)
            .stroke(if sel {
                Stroke::new(2.0_f32, Color32::from_rgb(70, 150, 240))
            } else {
                Stroke::NONE
            })
            .rounding(4.0)
            .inner_margin(4.0);
        let resp = frame
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let size = Vec2::splat(56.0);
                    if let Some(t) = self.nav_thumb(r, want) {
                        let ts = t.size_vec2();
                        let s = (56.0 / ts.x.max(ts.y)).min(1.0);
                        ui.add_sized(size, egui::Image::new((t.id(), ts * s)));
                    } else {
                        let (rect, _) = ui.allocate_exact_size(size, Sense::hover());
                        ui.painter().rect_filled(rect, 3.0, Color32::from_rgb(20, 22, 26));
                    }
                    ui.vertical(|ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new(format!(
                                    "{}{}",
                                    r.number.map(|n| format!("Se {n} ")).unwrap_or_default(),
                                    r.modality
                                ))
                                .strong()
                                .color(text),
                            );
                        });
                        if !r.desc.is_empty() {
                            ui.label(RichText::new(&r.desc).small().color(text));
                        }
                        ui.label(RichText::new(trf!("{}장", "{} images", r.image_count())).small().color(sub));
                    });
                });
            })
            .response;
        let resp = ui.interact(
            resp.rect,
            egui::Id::new(("series", this.patient, this.study, this.series)),
            Sense::click(),
        );
        if resp.clicked() {
            *act = Some(Act::Show(this));
        }
        let tip = tr!(
            "클릭하면 선택한 칸에 표시합니다. 오른쪽 클릭으로 옆 칸에 열어 비교할 수 있습니다.",
            "Click to open, right-click to compare."
        );
        resp.clone().context_menu(|ui| {
            if ui
                .button(tr!("⊟ 옆 칸에 열기 (다른 날짜와 비교)", "Open beside current pane"))
                .clicked()
            {
                *act = Some(Act::Compare(this));
                ui.close_menu();
            }
        });
        resp.on_hover_text(tip);
        ui.add_space(3.0);
    }

    /// Paths handed over by copies started from Explorer, and the file to show first.
    pub(super) fn nav_take_inbox(&mut self, ctx: &egui::Context) {
        let Some(ib) = &self.inbox else { return };
        let reqs = ib.take();
        if reqs.is_empty() {
            return;
        }
        let mut paths = Vec::new();
        for r in reqs {
            // Explorer expands --folder-of to include neighbouring files. Already open
            // neighbours are context, not a request to discard work on those images.
            paths.extend(
                r.paths
                    .into_iter()
                    .filter(|p| r.focus.as_ref().is_none_or(|f| p == f || !self.lib.known.contains(p))),
            );
            if r.focus.is_some() {
                self.focus_file = r.focus;
            }
        }
        if self.lib.has_demo() {
            self.lib.remove_demo();
        }
        let n = paths.len();
        self.open_paths(paths, ctx);
        if self.nav.mode == NavMode::Patient {
            self.nav.mode = NavMode::Date;
        }
        self.message = trf!(
            "탐색기에서 {n}개 경로를 더 열었습니다. 함께 연 영상은 한 환자 자료로 날짜·병원별로 보여줍니다.",
            "Added {n} paths. Verify patient identity before comparison."
        );
        ctx.send_viewport_cmd(egui::ViewportCommand::Minimized(false));
        ctx.send_viewport_cmd(egui::ViewportCommand::Focus);
    }

    /// Once the clicked file has been read, show its series at that image.
    pub(super) fn nav_focus_step(&mut self) {
        let Some(f) = self.focus_file.clone() else { return };
        let key = ImgKey::File(f);
        let hit = self
            .lib
            .all_series()
            .into_iter()
            .find(|r| self.lib.series(*r).is_some_and(|s| s.items.iter().any(|it| it.key == key)));
        match hit {
            Some(r) => {
                let a = self.active;
                self.assign(a, r);
                if let Some(i) = self.views[a].stack.iter().position(|k| k.0 == key) {
                    self.views[a].index = i;
                }
                self.sync_from(a);
                if self.lib.scanning == 0 {
                    self.focus_file = None;
                }
            }
            None if self.lib.scanning == 0 => self.focus_file = None,
            None => {}
        }
    }

    /// (checks) DV_TEST_NAV "move": once everything is read, move the second study on the list
    /// to the top, as ▲ would.
    pub(super) fn nav_test_step(&mut self) {
        if self.lib.scanning > 0 || self.lib.has_demo() {
            return;
        }
        if self.nav.custom.first().is_some_and(|u| u == "\u{0}test-move") {
            self.nav.custom.clear();
            let order = self.nav_order();
            let peers: Vec<String> = order.iter().map(|k| self.lib.patients[k.0].studies[k.1].uid.clone()).collect();
            if let Some(u) = peers.get(1).cloned() {
                self.nav_move(&u, &peers, Move::Top);
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn gaps_and_weekdays() {
        assert_eq!(days("19700101"), Some(0));
        assert_eq!(days("20000301"), Some(11_017));
        assert_eq!(days("2024"), None);
        assert_eq!(gap_text("20261204", "20261201").as_deref(), Some("3일"));
        assert_eq!(gap_text("20261204", "20261023").as_deref(), Some("6주"));
        assert_eq!(gap_text("20261204", "20260604").as_deref(), Some("6개월"));
        assert_eq!(gap_text("20261204", "20241104").as_deref(), Some("2년 1개월"));
        assert_eq!(gap_text("20261204", "20261204"), None);
        assert_eq!(gap_either("20261201", "20261204").as_deref(), Some("3일"));
        assert_eq!(weekday("20261204"), tr!("금", "Fri"));
        assert_eq!(weekday("20261209"), tr!("수", "Wed"));
        assert_eq!(date_long("20261209"), "2026-12-09 (수)");
        assert_eq!(date_long(""), tr!("날짜 없음", "Undated"));
    }

    #[test]
    fn hospitals_get_different_backgrounds() {
        let sites: Vec<String> = ["A", "", "B", "C"].iter().map(|s| s.to_string()).collect();
        let a = site_pal(&sites, "A").1;
        let b = site_pal(&sites, "B").1;
        let c = site_pal(&sites, "C").1;
        let none = site_pal(&sites, "").1;
        assert!(a != b && b != c && a != c && none != a);
        // every pair of background colours is far apart
        let all: Vec<(u8, u8, u8)> = SITE_PAL.iter().map(|p| p.1).chain([NO_SITE.1]).collect();
        for (i, x) in all.iter().enumerate() {
            for y in all.iter().skip(i + 1) {
                let d = (x.0 as i32 - y.0 as i32).abs() + (x.1 as i32 - y.1 as i32).abs() + (x.2 as i32 - y.2 as i32).abs();
                assert!(d >= 60, "{x:?} vs {y:?}");
            }
        }
    }
}
