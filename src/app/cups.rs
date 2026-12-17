use super::*;
use crate::{cup::Laterality, hip};
use std::sync::mpsc::{self, Receiver};

const MINT: Color32 = Color32::from_rgb(86, 223, 206);
const MUTED: Color32 = Color32::from_rgb(161, 178, 198);
const WARN: Color32 = Color32::from_rgb(255, 195, 104);
const CARD: Color32 = Color32::from_rgb(39, 47, 58);
type Selection = (AKey, u64);
enum ResultMsg {
    Saved(String),
    Updated(hip::Opened),
    Restored(Result<hip::Restored, String>),
    Opened(Vec<hip::Opened>, Vec<String>),
}
#[derive(Default)]
pub(super) struct State {
    pub panel: bool,
    sessions: Vec<(tempfile::TempDir, String, Vec<hip::Instance>)>,
    ready: Option<hip::Restored>,
    pub review: bool,
    pub files: Vec<hip::Opened>,
    focus: Option<Selection>,
    remove: Option<Selection>,
    job: Option<Receiver<ResultMsg>>,
    pub(super) notice: String,
    last_completed: u64,
    pulse: Option<f64>,
    report: String,
    file: usize,
    card: usize,
    full: bool,
    preview: Option<(usize, usize, bool, TextureHandle)>,
}
fn surface(on: bool) -> egui::Frame {
    egui::Frame::none()
        .fill(if on { Color32::from_rgb(25, 63, 73) } else { CARD })
        .stroke(Stroke::new(1_f32, if on { MINT } else { Color32::from_rgb(61, 74, 89) }))
        .rounding(7.)
        .inner_margin(10.)
}
fn keep_both(conflicts: usize) -> Option<bool> {
    let answer = rfd::MessageDialog::new()
        .set_title(tr!("같은 이름의 파일이 있습니다", "File name conflict"))
        .set_description(trf!("파일 {conflicts}개가 이미 있습니다. 기존 파일을 유지하고 새 이름으로 저장할까요?\n\n예  ·  새 파일명에 (2), (3) 등을 붙입니다.\n아니요  ·  같은 이름의 파일을 덮어씁니다.\n취소  ·  저장하지 않습니다.",
            "{conflicts} file(s) already exist. Save with new names?\n\nYes  ·  Add (2), (3) etc. and keep the originals.\nNo  ·  Overwrite matching files.\nCancel  ·  Stop saving."))
        .set_buttons(rfd::MessageButtons::YesNoCancel)
        .show();
    match answer {
        rfd::MessageDialogResult::Yes => Some(true),
        rfd::MessageDialogResult::No => Some(false),
        _ => None,
    }
}
fn save_as(ext: &str, name: &str) -> Option<PathBuf> {
    let mut path = rfd::FileDialog::new().add_filter(ext, &[ext]).set_file_name(name).save_file()?;
    if !path.extension().is_some_and(|e| e.eq_ignore_ascii_case(ext)) {
        path.as_mut_os_string().push(format!(".{ext}"));
    }
    if path.exists() && keep_both(1)? {
        let base = hip::name(&path);
        let parent = path.parent()?;
        return Some(parent.join(hip::unique_name(&base, |s| parent.join(s).exists())));
    }
    Some(path)
}
impl State {
    pub fn idle(&self) -> bool {
        self.job.is_none()
    }
    pub fn forget_files(&mut self, files: &std::collections::HashSet<ImgKey>) {
        if self.focus.as_ref().is_some_and(|(k, _)| files.contains(&k.0)) {
            self.focus = None;
            self.notice.clear();
        }
        if self.remove.as_ref().is_some_and(|(k, _)| files.contains(&k.0)) {
            self.remove = None;
        }
    }
    pub fn clear(&mut self) {
        self.files.clear();
        self.notice.clear();
        self.report.clear();
        self.sessions.clear();
        self.ready = None;
        self.job = None;
        self.review = false;
        self.focus = None;
        self.panel = false;
        self.preview = None;
        self.file = 0;
        self.card = 0;
        self.remove = None;
    }
    pub fn selected(&self, k: &AKey) -> Option<u64> {
        self.focus.as_ref().filter(|(key, _)| key == k).map(|(_, g)| *g)
    }
    fn run(&mut self, task: impl FnOnce() -> ResultMsg + Send + 'static) {
        let (tx, rx) = mpsc::channel();
        self.job = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(task());
        });
    }
    pub fn open(&mut self, paths: Vec<PathBuf>) {
        if !self.idle() {
            self.report = tr!("작업이 끝나면 다시 열어 주세요.", "Try again when the current task ends.").into();
            return;
        }
        self.run(move || {
            let mut loaded = vec![];
            let mut failed = vec![];
            for path in paths {
                match hip::open(path.clone()) {
                    Ok(file) => loaded.push(file),
                    Err(e) => failed.push(format!("{} · {e}", hip::name(&path))),
                }
            }
            ResultMsg::Opened(loaded, failed)
        });
    }
    pub fn poll(&mut self, ctx: &egui::Context) {
        let Some(rx) = &self.job else { return };
        let mut restore = false;
        match rx.try_recv() {
            Err(mpsc::TryRecvError::Empty) => {
                ctx.request_repaint_after(std::time::Duration::from_millis(100));
                return;
            }
            Err(_) => {
                self.report = tr!(
                    "파일 처리가 중단되었습니다. 원본을 확인해 주세요.",
                    "File operation interrupted. Check the original."
                )
                .into()
            }
            Ok(ResultMsg::Restored(res)) => match res {
                Ok(v) => self.ready = Some(v),
                Err(e) => self.report = e,
            },
            Ok(ResultMsg::Updated(f)) => {
                self.report = trf!("HIP 저장 완료 · {}", "HIP saved · {}", f.path.display());
                if let Some(old) = self.files.iter_mut().find(|o| o.path == f.path) {
                    *old = f;
                    self.preview = None;
                    self.card = 0;
                }
            }
            Ok(ResultMsg::Saved(message)) => self.report = message,
            Ok(ResultMsg::Opened(files, mut failed)) => {
                let mut count = 0;
                for f in files {
                    if let Some(index) = self.files.iter().position(|x| x.path == f.path) {
                        self.files[index] = f;
                        self.file = index;
                    } else if self
                        .files
                        .iter()
                        .any(|x| hip::name(&x.path).eq_ignore_ascii_case(&hip::name(&f.path)))
                    {
                        failed.push(trf!(
                            "{} · 동일한 파일명이 이미 있습니다. 파일명을 구분해 주세요.",
                            "{} · Duplicate name. Use distinct file names.",
                            hip::name(&f.path)
                        ));
                        continue;
                    } else {
                        self.file = self.files.len();
                        self.files.push(f);
                    }
                    count += 1;
                }
                if count > 0 {
                    restore = count == 1 && failed.is_empty() && self.files[self.file].data.version == 2;
                    self.card = 0;
                    self.review = true;
                    self.preview = None;
                    self.full = false;
                }
                if !failed.is_empty() {
                    self.report = trf!(
                        "열린 파일 {count}개 · 제외 {}개\n{}",
                        "Opened {count} · skipped {}\n{}",
                        failed.len(),
                        failed.join("\n")
                    );
                }
            }
        }
        self.job = None;
        if restore {
            self.restore(false);
        }
        ctx.request_repaint();
    }
    fn restore(&mut self, selected: bool) {
        if !self.idle() {
            return;
        }
        let mut f = self.files[self.file].clone();
        if selected {
            if let Some(c) = f.data.cards.get(self.card) {
                f.data.view.index = c.image - 1;
                f.data.view.focus = Some(c.circle.group);
            }
        }
        self.run(move || ResultMsg::Restored(hip::restore(&f)));
    }
    pub fn export_jpg(&mut self) {
        if !self.idle() || self.files.is_empty() { return; }
        if let Some(folder) = rfd::FileDialog::new().pick_folder() {
            let files = self.files.clone();
            let mut batch = hip::Batch::new(&folder, &files);
            if batch.conflicts() > 0 {
                match keep_both(batch.conflicts()) {
                    Some(true) => batch.rename(&folder),
                    Some(false) => (),
                    None => return,
                }
            }
            self.run(move || {
                ResultMsg::Saved(match hip::export_jpg(&folder, &files, &batch) {
                    Ok(n) => trf!("JPG {n}건 + CSV · {}", "{n} JPGs + CSV · {}", folder.join(&batch.table).display()),
                    Err(e) => trf!("내보내기 실패 · {e}", "Export failed · {e}"),
                })
            });
        }
    }
    pub fn export_xlsx(&mut self) {
        if !self.idle() || self.files.is_empty() {
            return;
        }
        let Some(path) = save_as("xlsx", &hip::report_name("xlsx")) else {
            return;
        };
        let files = self.files.clone();
        self.run(move || {
            ResultMsg::Saved(match crate::xlsx::export(&path, &files) {
                Ok(n) => trf!(
                    "HIP {}개 · 측정 {n}건 엑셀 저장 완료\n{}",
                    "{} HIP files · {n} measurements saved to Excel\n{}",
                    files.len(),
                    path.display()
                ),
                Err(e) => trf!("XLSX 저장 실패 · {e}", "XLSX export failed · {e}"),
            })
        });
    }
    pub fn export(&mut self) {
        if self.files.is_empty() || !self.idle() {
            return;
        }
        let Some(path) = save_as("csv", &hip::report_name("csv")) else {
            return;
        };
        self.report = match hip::atomic(&path, hip::csv(&self.files).as_bytes()) {
            Ok(()) => trf!(
                "{}개 HIP 파일을 내보냈습니다.\n{}",
                "Exported {} HIP files\n{}",
                self.files.len(),
                path.display()
            ),
            Err(e) => trf!("CSV 저장 실패 · {e}", "CSV failed · {e}"),
        };
    }
    pub fn review_ui(&mut self, ctx: &egui::Context) {
        egui::SidePanel::left("hip_files")
            .default_width(295.)
            .min_width(245.)
            .show(ctx, |ui| {
                ui.add_space(9.);
                ui.horizontal(|ui| {
                    ui.heading(trf!("HIP 파일  {}", "HIP files  {}", self.files.len()));
                    if ui.button(tr!("뷰어로 돌아가기", "Back to viewer")).clicked() {
                        self.review = false;
                    }
                });
                ui.add_space(6.);
                if ui
                    .add_enabled(
                        self.idle(),
                        egui::Button::new(tr!("사진과 측정값 내보내기 · XLSX", "Export images and data · XLSX"))
                            .fill(Color32::from_rgb(20, 111, 82))
                            .min_size(Vec2::new(ui.available_width(), 34.)),
                    )
                    .clicked()
                {
                    self.export_xlsx();
                }
                if ui
                    .add_enabled(
                        self.idle(),
                        egui::Button::new(tr!("측정값 일괄 내보내기  ·  CSV", "Export all  ·  CSV"))
                            .fill(Color32::from_rgb(17, 108, 112))
                            .min_size(Vec2::new(ui.available_width(), 34.)),
                    )
                    .clicked()
                {
                    self.export();
                }
                ui.label(
                    RichText::new(tr!("아래 목록 전체가 내보내기에 포함됩니다.", "Export includes every file below."))
                        .small()
                        .color(MUTED),
                );
                ui.separator();
                ui.colored_label(
                    WARN,
                    tr!(
                        "CSV·XLSX에 환자 식별정보가 포함됩니다.",
                        "CSV and XLSX include patient identifiers."
                    ),
                );
                let mut remove = None;
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for (i, f) in self.files.iter().enumerate() {
                        ui.horizontal(|ui| {
                            if ui
                                .small_button("×")
                                .on_hover_text(tr!("목록에서만 제외", "Remove from list only"))
                                .clicked()
                            {
                                remove = Some(i);
                            }
                            if ui
                                .selectable_label(
                                    i == self.file,
                                    trf!("{}   ·   {}건", "{}   ·   {} cards", hip::name(&f.path), f.data.cards.len()),
                                )
                                .on_hover_text(f.path.display().to_string())
                                .clicked()
                            {
                                self.file = i;
                                self.card = 0;
                            }
                        });
                    }
                });
                if let Some(i) = remove {
                    self.files.remove(i);
                    self.preview = None;
                    self.file = 0;
                    self.card = 0;
                    self.review = !self.files.is_empty();
                }
            });
        if self.files.get(self.file).is_some_and(|f| f.data.version == 2) {
            egui::TopBottomPanel::top("hip_edit").show(ctx, |ui| {
                if ui
                    .add_enabled(
                        self.idle(),
                        egui::Button::new(tr!("DICOM 시리즈 열기 · 재측정", "Open DICOM series · Edit")),
                    )
                    .clicked()
                {
                    self.restore(true);
                }
            });
        }
        let Some(f) = self.files.get(self.file) else { return };
        egui::SidePanel::right("hip_cards")
            .default_width(304.)
            .min_width(260.)
            .show(ctx, |ui| {
                ui.visuals_mut().override_text_color = Some(Color32::from_gray(226));
                ui.add_space(10.);
                ui.heading(tr!("저장된 측정", "Saved measurements"));
                ui.label(RichText::new(tr!("읽기 전용", "Preview only")).color(MUTED));
                ui.separator();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for (i, c) in f.data.cards.iter().enumerate() {
                        let r = surface(i == self.card)
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.label(
                                    RichText::new(trf!(
                                        "영상 {}   /   Cup {}    {}",
                                        "Image {}   /   Cup {}    {}",
                                        c.image,
                                        c.circle.group + 1,
                                        c.circle.side.label()
                                    ))
                                    .strong()
                                    .color(MINT),
                                );
                                ui.label(c.values());
                                angle_warning(ui, Some(&c.circle), Some(&c.ellipse));
                                ui.label(c.ab());
                                ui.label(RichText::new(&c.source).small().color(MUTED));
                                if !c.circle.memo.is_empty() {
                                    ui.label(&c.circle.memo);
                                }
                            })
                            .response;
                        if ui.interact(r.rect, ui.id().with(i), Sense::click()).clicked() {
                            self.card = i;
                        }
                        ui.add_space(6.);
                    }
                });
            });
        let Some(c) = f.data.cards.get(self.card) else {
            egui::CentralPanel::default().show(ctx, |ui| {
                ui.label(tr!(
                    "일반 주석은 시리즈 열기에서 확인하세요.",
                    "Open the series to see annotations."
                ));
            });
            return;
        };
        egui::CentralPanel::default()
            .frame(egui::Frame::none().fill(Color32::BLACK))
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.selectable_value(&mut self.full, false, tr!("측정 확대", "Detail"));
                    ui.selectable_value(&mut self.full, true, tr!("전체 영상", "Full image"));
                    ui.label(trf!("{}   ·   영상 {}", "{}   ·   Image {}", hip::name(&f.path), c.image));
                });
                let key = if self.full { &c.full } else { &c.crop };
                if !self
                    .preview
                    .as_ref()
                    .is_some_and(|(a, b, d, _)| (*a, *b, *d) == (self.file, self.card, self.full))
                {
                    self.preview = None;
                    match f.preview(key) {
                        Ok(im) => {
                            let im = if im.width().max(im.height()) > 3200 {
                                im.thumbnail(3200, 3200)
                            } else {
                                im
                            }
                            .into_rgba8();
                            let ci = ColorImage::from_rgba_unmultiplied([im.width() as usize, im.height() as usize], im.as_raw());
                            self.preview = Some((
                                self.file,
                                self.card,
                                self.full,
                                ctx.load_texture("hip-preview", ci, TextureOptions::LINEAR),
                            ));
                        }
                        Err(e) => {
                            ui.colored_label(WARN, e);
                            return;
                        }
                    }
                }
                if let Some((_, _, _, t)) = &self.preview {
                    let rect = ui.available_rect_before_wrap();
                    let size = t.size_vec2();
                    let fit = (rect.width() / size.x).min(rect.height() / size.y);
                    ui.painter().image(
                        t.id(),
                        Rect::from_center_size(rect.center(), size * fit),
                        Rect::from_min_max(Pos2::ZERO, Pos2::new(1., 1.)),
                        Color32::WHITE,
                    );
                }
            });
    }
}
fn angle_warning(ui: &mut egui::Ui, circle: Option<&Cup>, e: Option<&Cup>) {
    if let Some(e) = e {
        ui.label(
            RichText::new(trf!("장축 끝점 예각   {:.2}°", "Major-axis tip angle   {:.2}°", e.acute()))
                .strong()
                .color(MINT),
        )
        .on_hover_text(tr!(
            "장축과 장축 끝점에서 단축 끝점으로 이은 선 사이의 각도",
            "Angle between the major axis and the segment joining major and minor tips"
        ));
        if let Some(c) = circle {
            let source = if e.manual.is_some() { tr!("직접", "Manual") } else { tr!("자동", "Auto") };
            if let Some(angle) = e.pair_angle(c) {
                ui.colored_label(Color32::from_rgb(164, 215, 255),
                    trf!("교점 기준 예각 · {source}   {angle:.2}°", "Intersection tip · {source}   {angle:.2}°"))
                    .on_hover_text(tr!("a–b와 한 끝점에서 수직이등분선의 아래쪽 타원 교점까지 이은 선 사이의 각도",
                    "Angle from a–b to the lower ellipse crossing of its perpendicular bisector"));
            } else {
                ui.colored_label(WARN, tr!("교점 기준 예각  —  교점 확인", "Intersection tip  —  Check points"));
            }
        }
    }
    ui.colored_label(
        WARN,
        tr!(
            "주의 · X-ray 길이 및 축은 확대율 미보정",
            "Caution · X-ray lengths and axes are uncorrected for magnification"
        ),
    );
}
impl ViewerApp {
    pub(super) fn apply_restore(&mut self) {
        let Some(hip::Restored { dir, headers, data, title }) = self.hip.ready.take() else {
            return;
        };
        let id = format!("hip-session-{}", self.hip.sessions.len());
        for (i, mut h) in headers.into_iter().enumerate() {
            h.series_uid = id.clone();
            h.series_desc = format!("HIP · {title}");
            h.instance_number = Some(i as i64);

            self.lib.insert(h);
        }
        self.hip.sessions.push((dir, data.series, data.instances));
        let Some(series) = self.find_series(&id) else {
            self.hip.report = tr!("시리즈 없음", "Series missing").into();
            return;
        };
        self.assign(self.active, series);
        let v = &mut self.views[self.active];
        let state = data.view;
        v.zoom = state.zoom;
        v.pan = Vec2::from(state.pan);
        v.flip_h = state.flip_h;
        v.flip_v = state.flip_v;
        v.rotate = state.rotate;
        v.wl = state.wl;
        v.invert = state.invert;
        v.index = state.index;
        self.annots.cm = state.cm;
        for c in data.cards {
            self.annots.import(
                v.stack[c.image - 1].clone(),
                vec![
                    (Shape::Cup(c.circle), Default::default()),
                    (Shape::Cup(c.ellipse), Default::default()),
                ],
            );
        }
        for (i, shape, tag) in data.annotations {
            if let Some(shape) = crate::roi_file::from_s(shape) {
                self.annots
                    .import(v.stack[i].clone(), vec![(shape, crate::roi_file::tag_from_s(&tag))]);
            }
        }
        self.hip.focus = state.focus.map(|g| (v.stack[v.index].clone(), g));
        self.hip.review = false;
        self.hip.panel = true;
        self.ribbon_collapsed = false;
        self.show_annots = true;
        self.nav.timeline = false;
        self.select_tab(RibbonTab::Measure);
        self.set_tool(Tool::Select);
        self.hip.notice = tr!("변경 후 HIP 파일을 다시 저장하세요.", "Save HIP again after editing.").into();
    }
    pub(super) fn hip_messages(&mut self, ctx: &egui::Context) {
        if !self.hip.idle() {
            egui::Window::new(tr!("HIP 파일 처리 중", "Processing HIP"))
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                .collapsible(false)
                .show(ctx, |ui| {
                    ui.spinner();
                    ui.label(tr!("완료될 때까지 앱을 열어 두세요.", "Keep the app open until finished."));
                });
        }
        if !self.hip.report.is_empty() {
            let mut open = true;
            egui::Window::new(tr!("HIP 작업 결과", "HIP results"))
                .open(&mut open)
                .collapsible(false)
                .default_width(430.)
                .anchor(Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    egui::ScrollArea::vertical().max_height(330.).show(ui, |ui| {
                        ui.label(&self.hip.report);
                    });
                    if ui.button(tr!("확인", "OK")).clicked() {
                        self.hip.report.clear();
                    }
                });
            if !open {
                self.hip.report.clear();
            }
        }
    }
    pub(super) fn toggle_cups(&mut self) {
        self.hip.review = false;
        self.nav.timeline = false;
        self.hip.panel = !self.hip.panel;
        self.hip.notice.clear();
        self.hip.focus = None;
        self.show_annots = true;
        self.set_tool(Tool::Select);
    }
    fn focus_card(&mut self, k: AKey, g: u64) {
        self.set_tool(Tool::Select);
        self.annots.selected = None;
        self.show_annots = true;
        self.hip.focus = Some((k, g));
        self.hip.notice.clear();
        self.hip.remove = None;
    }
    pub(super) fn clear_cup_notice(&mut self) {
        self.hip.notice.clear();
    }
    pub(super) fn cup_start(&mut self, t: Tool) {
        let Some(k) = self.current_akey(self.active) else { return };
        let groups = self.annots.groups(&k);
        let g = match self.hip.selected(&k) {
            Some(g) => g,
            None if groups.len() == 1 => groups[0],
            None if groups.is_empty() => 0,
            _ => {
                self.hip.notice = tr!(
                    "수정할 카드를 고르거나 새 측정을 누르세요.",
                    "Select a card to edit or start a measurement."
                )
                .into();
                return;
            }
        };
        if let Some(kind) = self.views[self.active].repair {
            if t == Tool::Cup(kind) {
                let remaining = self.views[self.active].cup_input.take();
                self.set_tool(t);
                self.views[self.active].cup_input = remaining;
                self.hip.notice.clear();
            } else {
                self.hip.notice = trf!("{} 도구로 점을 보충하거나 Esc로 복원하세요.", "Use {} to replace a point, or Esc to restore.", kind.name());
            }
            return;
        }
        if t == Tool::CupEdit && self.annots.cup(&k, g, Kind::Circle).is_none() && self.annots.cup(&k, g, Kind::Ellipse).is_none() {
            self.hip.notice = tr!("먼저 원 또는 타원을 완성하세요.", "Complete an outline before editing markers.").into();
            return;
        }
        if let (Tool::Cup(kind), Some((key, pts))) = (self.tool, &self.views[self.active].cup_input) {
            if *key == k && !pts.is_empty() && self.annots.cup(&k, g, kind).is_none_or(|c| c.marks() != *pts) {
                self.hip.notice = tr!("수정 중인 점을 완성하거나 Esc로 취소하세요.", "Finish editing the points or cancel with Esc.").into();
                return;
            }
        }
        if t == Tool::CupPair && self.annots.pair(&k, g).is_none() {
            self.hip.notice = tr!(
                "원과 타원을 모두 그린 뒤 교점을 지정하세요.",
                "Draw both outlines before setting intersections."
            )
            .into();
            return;
        }
        if t == Tool::CupPair {
            let (circle, ellipse) = self.annots.pair(&k, g).unwrap();
            if ellipse.intersections(circle).is_some_and(|points| points.len() == 2) {
                let answer = rfd::MessageDialog::new()
                    .set_title(trf!("Cup {} · 교점 선택", "Cup {} · Intersections", g + 1))
                    .set_description(tr!("자동 교점 두 개를 직접 지정한 점으로 바꾸시겠습니까?\n\n예  ·  영상에서 두 점을 다시 선택합니다.\n아니요  ·  자동 교점으로 예각을 계산합니다.\n취소  ·  현재 측정을 유지합니다.",
                        "Override the two automatic intersections?\n\nYes  ·  Pick two points on the image.\nNo  ·  Use the automatic points for the angle.\nCancel  ·  Keep this measurement."))
                    .set_buttons(rfd::MessageButtons::YesNoCancel).show();
                match answer {
                    rfd::MessageDialogResult::No => {
                        let mut auto = ellipse.clone();
                        auto.manual = None;
                        auto.use_pair_angle = true;
                        self.annots.put_cup(k.clone(), auto);
                        self.focus_card(k, g);
                        self.hip.notice = tr!("자동 교점을 적용했습니다.", "Automatic intersections applied.").into();
                        return;
                    }
                    rfd::MessageDialogResult::Yes => (),
                    _ => return,
                }
            }
        }
        self.focus_card(k.clone(), g);
        self.set_tool(t);
        if let Tool::Cup(kind) = t {
            if let Some(shape) = self.annots.cup(&k, g, kind) {
                self.views[self.active].cup_input = Some((k, shape.marks()));
            }
        } else if t == Tool::CupPair {
            self.hip.notice = tr!("두 교점을 선택하세요. Shift로 자동 맞춤을 끕니다.", "Select two points. Hold Shift to disable snapping.").into();
        }
    }
    pub(super) fn save_hip(&mut self) {
        if !self.hip.idle() {
            return;
        }
        let v = &self.views[self.active];
        let Some(uid) = v.series_uid.clone() else { return };
        let session = uid
            .strip_prefix("hip-session-")
            .and_then(|s| s.parse::<usize>().ok())
            .and_then(|i| self.hip.sessions.get(i));
        let uid = session
            .map(|s| s.1.clone())
            .unwrap_or_else(|| if uid.starts_with("folder:") { String::new() } else { uid });
        let mut src = hip::SeriesSave {
            view: hip::ViewState {
                index: v.index,
                zoom: v.zoom,
                pan: [v.pan.x, v.pan.y],
                flip_h: v.flip_h,
                flip_v: v.flip_v,
                wl: v.wl,
                invert: v.invert,
                rotate: v.rotate,
                focus: v
                    .current()
                    .and_then(|k| self.hip.selected(k))
                    .filter(|&g| self.annots.pair(v.current().unwrap(), g).is_some()),
                cm: self.annots.cm,
            },
            ..Default::default()
        };
        let mut jobs = vec![];
        for (i, k) in v.stack.iter().enumerate() {
            let ImgKey::File(file) = &k.0 else { return };
            if k.1 == 0 {
                let source = session
                    .and_then(|s| s.2.get(src.paths.len()))
                    .map(|it| it.source.clone())
                    .unwrap_or_else(|| hip::name(file));
                src.paths.push((file.clone(), source));
            }
            for a in self.annots.list(k) {
                if !matches!(a.shape, Shape::Cup(_)) {
                    src.annotations
                        .push((i, crate::roi_file::to_s(&a.shape), crate::roi_file::tag_to_s(&a.tag)));
                }
            }
            for g in self.annots.groups(k) {
                let Some((c, e)) = self.annots.pair(k, g) else {
                    self.hip.notice = trf!(
                        "영상 {} · Cup {}의 원과 타원을 완성하세요.",
                        "Image {} · Complete both outlines for Cup {}.",
                        i + 1,
                        g + 1
                    );
                    return;
                };
                let ImgKey::File(path) = &k.0 else {
                    self.hip.notice = tr!("연습 영상은 HIP 파일로 저장할 수 없습니다.", "Demo images cannot be saved to HIP.").into();
                    return;
                };
                let card = hip::Card::new(i + 1, k.1, src.paths.last().unwrap().1.clone(), c, e);
                jobs.push(hip::Job {
                    card,
                    path: path.clone(),
                    wl: v.wl,
                    invert: v.invert,
                });
            }
        }
        if jobs.is_empty() && src.annotations.is_empty() {
            self.hip.notice = tr!("저장할 측정이나 주석이 없습니다.", "No measurements or annotations to save.").into();
            return;
        }
        if let Some((k, pts)) = &v.cup_input {
            let incomplete = match self.tool {
                Tool::Cup(kind) => self
                    .hip
                    .selected(k)
                    .and_then(|g| self.annots.cup(k, g, kind))
                    .is_none_or(|c| c.marks() != *pts),
                Tool::CupPair | Tool::CupEdit => true,
                _ => false,
            };
            if incomplete {
                self.hip.notice = tr!(
                    "입력 중인 점을 완성하거나 Esc로 취소하세요.",
                    "Finish entering points or press Esc."
                )
                .into();
                return;
            }
        }
        let latest = jobs
            .iter()
            .filter_map(|job| {
                job.card
                    .circle
                    .measured_at
                    .as_deref()
                    .max(job.card.ellipse.measured_at.as_deref())
                    .map(|time| (time, &job.path))
            })
            .max_by_key(|(time, _)| *time);
        let (stamp, source) = latest.unwrap_or(("", jobs.first().map(|j| &j.path).unwrap_or(&src.paths[0].0)));
        let h = match crate::dicom_load::read_header(source) {
            Ok(h) => h,
            Err(e) => {
                self.hip.report = e;
                return;
            }
        };
        let suggested = hip::suggested_name(&h, v.stack.len(), stamp);
        let Some(path) = save_as("hip", &suggested) else {
            return;
        };
        self.hip.notice.clear();
        self.hip
            .run(move || match hip::save(&path, uid, jobs, src).and_then(|_| hip::open(path)) {
                Ok(f) => ResultMsg::Updated(f),
                Err(e) => ResultMsg::Saved(trf!("HIP 저장 실패 · {e}", "HIP save failed · {e}")),
            });
    }
    pub(super) fn cup_panel(&mut self, ui: &mut egui::Ui) {
        ui.visuals_mut().override_text_color = Some(Color32::from_gray(226));
        let vi = self.active;
        let key = self.current_akey(vi);
        if self.hip.focus.as_ref().is_some_and(|(k, _)| Some(k) != key.as_ref()) {
            self.hip.focus = None;
            self.hip.remove = None;
            self.hip.notice.clear();
            if matches!(self.tool, Tool::Cup(_) | Tool::CupPair | Tool::CupEdit) {
                self.set_tool(Tool::Select);
            }
        }
        ui.add_space(8.);
        ui.horizontal(|ui| {
            ui.label(RichText::new(tr!("Hip · Cup 측정", "Hip · Cup")).strong().size(19.));
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                if ui.button(tr!("닫기", "Close")).clicked() {
                    self.toggle_cups();
                }
            });
        });
        let Some(k) = key else {
            ui.label(tr!("왼쪽에서 시리즈를 선택하세요.", "Choose a series on the left."));
            return;
        };
        let focus = self.hip.selected(&k);
        let v = &self.views[vi];
        let rows: Vec<_> = v
            .stack
            .iter()
            .enumerate()
            .flat_map(|(i, key)| self.annots.groups(key).into_iter().map(move |g| (i, key.clone(), g)))
            .collect();
        let n = rows.len();
        ui.label(
            RichText::new(trf!(
                "영상 {} / {}    ·    {}",
                "Image {} / {}    ·    {}",
                v.index + 1,
                v.stack.len(),
                v.title
            ))
            .small()
            .color(MUTED),
        );
        ui.add_space(6.);
        surface(false).show(ui, |ui| {
            ui.set_width(ui.available_width());
            ui.horizontal(|ui| {
                let button_width = (ui.available_width() - ui.spacing().item_spacing.x) / 2.;
                if ui
                    .add(
                        egui::Button::new(RichText::new(tr!("＋ 새 측정", "＋ New")).strong())
                            .fill(Color32::from_rgb(14, 102, 111))
                            .min_size(Vec2::new(button_width, 30.)),
                    )
                    .clicked()
                {
                    let id = self.annots.groups(&k).last().map_or(0, |g| g + 1);
                    self.focus_card(k.clone(), id);
                    self.set_tool(Tool::Cup(Kind::Circle));
                }
                if ui
                    .add(
                        egui::Button::new(tr!("모두 보기", "Show all"))
                            .selected(focus.is_none())
                            .min_size(Vec2::new(button_width, 30.)),
                    )
                    .clicked()
                {
                    self.hip.focus = None;
                    self.hip.notice.clear();
                    self.hip.remove = None;
                    self.set_tool(Tool::Select);
                    self.show_annots = true;
                    self.annots.selected = None;
                }
            });
            ui.add_space(4.);
            self.cup_tools(ui);
            if let (Tool::Cup(kind), Some(g)) = (self.tool, self.hip.selected(&k)) {
                if self.annots.cup(&k, g, kind).is_some()
                    && ui.small_button(trf!("{} 다시 그리기", "Redraw {}", kind.name())).clicked()
                {
                    self.views[vi].cup_input = Some((k.clone(), Vec::new()));
                    self.hip.notice = tr!("새 윤곽을 완성하세요. Esc로 복원합니다.", "Finish the new outline or press Esc to restore.").into();
                }
            }
            let status = if let Some(kind) = self.views[vi].repair {
                trf!("{} 버튼으로 점 보충 · Esc 복원", "Use {} to add a point · Esc restores", kind.name())
            } else if self.tool == Tool::CupEdit {
                tr!("점 드래그 이동 · 우클릭 삭제 · Esc 종료", "Drag to move · Right-click to remove · Esc to exit").into()
            } else if let Some(g) = self.hip.selected(&k) {
                trf!(
                    "Cup {} 선택  ·  점 우클릭으로 수정",
                    "Cup {} selected · Right-click to remove a point",
                    g + 1
                )
            } else {
                tr!("새 측정을 시작하거나 카드를 선택하세요.", "Start a measurement or choose a card.").into()
            };
            ui.label(RichText::new(status).size(12.5).color(MINT));
        });
        ui.add_space(6.);
        let unassigned = rows
            .iter()
            .filter(|(_, key, g)| {
                self.annots
                    .cup(key, *g, Kind::Circle)
                    .or_else(|| self.annots.cup(key, *g, Kind::Ellipse))
                    .is_some_and(|c| c.side == Laterality::Unset)
            })
            .count();
        let incomplete = rows.iter().filter(|(_, key, g)| self.annots.pair(key, *g).is_none()).count();
        let other = self.views[vi]
            .stack
            .iter()
            .map(|k| self.annots.list(k).iter().filter(|a| !matches!(a.shape, Shape::Cup(_))).count())
            .sum::<usize>();
        let pending = self.views[vi].cup_input.as_ref().is_some_and(|(key, pts)| {
            match self.tool {
                Tool::Cup(kind) => self.hip.selected(key).and_then(|g| self.annots.cup(key, g, kind))
                    .is_none_or(|shape| shape.marks() != *pts),
                Tool::CupEdit | Tool::CupPair => true,
                _ => false,
            }
        });
        let enabled = n + other > 0 && incomplete == 0 && !pending && self.hip.idle()
            && self.lib.scanning == 0 && !self.lib.has_demo();
        let now = ui.input(|i| i.time);
        if self.hip.last_completed != self.annots.completed {
            self.hip.last_completed = self.annots.completed;
            self.hip.pulse = enabled.then_some(now);
        }
        let elapsed = self.hip.pulse.map_or(2., |start| now - start);
        let glow = if enabled && (0.0..1.6).contains(&elapsed) {
            ui.ctx().request_repaint_after(std::time::Duration::from_millis(25));
            (std::f64::consts::PI * elapsed / 0.8).sin().powi(2) as f32
        } else { 0. };
        let title = trf!("시리즈 HIP 저장   ·   Cup {n} / 주석 {other}", "Save HIP series   ·   {n} Cups / {other} notes");
        ui.add_space(4.);
        let button = ui.add_enabled(enabled, egui::Button::new(
            RichText::new(title).strong().size(15.).color(if enabled { Color32::WHITE } else { MUTED }))
            .min_size(Vec2::new(ui.available_width(), 47.))
            .rounding(8.)
            .fill(if enabled { Color32::from_rgb(0, 105 + (glow * 27.) as u8, 72) } else { Color32::from_rgb(37, 65, 61) })
            .stroke(Stroke::new(1.5 + glow, if enabled { Color32::from_rgb(91, 237, 171) } else { Color32::from_rgb(76, 109, 105) })))
            .on_hover_text(tr!("이 시리즈의 모든 DICOM, 주석, 카드 및 JPG를 저장합니다.",
                "Save all DICOM files, annotations, cards and JPGs in this series."));
        if enabled {
            let color = Color32::from_rgba_unmultiplied(111, 255, 188, (glow * 175.) as u8);
            ui.painter().rect_stroke(button.rect.expand(2. + glow), 10., Stroke::new(2., color));
            let base = button.rect.left_bottom() + Vec2::new(9., -2.);
            ui.painter().line_segment([base, base + Vec2::new(button.rect.width()-18., 0.)],
                Stroke::new(2., Color32::from_rgb(1, 74, 53)));
        }
        if button.clicked() {
            self.hip.pulse = None;
            self.save_hip();
        }
        ui.add_space(4.);
        ui.label(
            RichText::new(tr!(
                "주석은 HIP에만 저장됩니다. DICOM 재열기 시 초기화됩니다.",
                "Only HIP saves annotations. Reopening DICOM clears them."
            ))
            .small()
            .color(MINT),
        );
        ui.colored_label(
            WARN,
            tr!(
                "원본 DICOM 및 파일명에 환자정보 포함",
                "Original DICOM and file name include patient data"
            ),
        );
        if !self.hip.notice.is_empty() {
            ui.colored_label(WARN, &self.hip.notice);
        }
        if incomplete > 0 {
            ui.colored_label(
                WARN,
                trf!(
                    "미완성 {incomplete}건 · 원과 타원을 완성하세요.",
                    "{incomplete} incomplete · Finish both outlines."
                ),
            );
        }
        if unassigned > 0 {
            ui.colored_label(
                WARN,
                trf!(
                    "좌우 미지정 {unassigned}건 · 저장 전 확인하세요.",
                    "Check {unassigned} unset sides before saving."
                ),
            );
        }
        ui.separator();
        ui.label(
            RichText::new(trf!("시리즈 측정  {n}", "Series measurements  {n}"))
                .strong()
                .color(MUTED),
        );
        if rows.is_empty() {
            ui.add_space(12.);
            ui.label(tr!(
                "원을 3점 이상, 타원을 5점 이상 찍으세요.\n측정마다 좌우와 메모를 기록할 수 있습니다.",
                "Circle ≥ 3 points, ellipse ≥ 5. Add side and notes per card."
            ));
        }
        egui::ScrollArea::vertical().id_salt("cup_cards").show(ui, |ui| {
            for (index, key, g) in rows {
                let selected = self.hip.selected(&key) == Some(g);
                let c = self.annots.cup(&key, g, Kind::Circle);
                let e = self.annots.cup(&key, g, Kind::Ellipse);
                let Some(base) = c.or(e) else { continue };
                let mut side = base.side;
                let mut memo = base.memo.clone();
                let mut labels = base.labels;
                let mut model = base.model;
                let mut display = false;
                let mut click = false;
                let mut changed = false;
                let mut remove = false;
                ui.push_id((&key, g), |ui| {
                    surface(selected).show(ui, |ui| {
                        ui.set_width(ui.available_width());
                        let info = ui
                            .vertical(|ui| {
                                ui.set_width(ui.available_width());
                                ui.label(
                                    RichText::new(trf!(
                                        "Cup {}    ·    영상 {}     {}",
                                        "Cup {}    ·    Image {}     {}",
                                        g + 1,
                                        index + 1,
                                        side.label()
                                    ))
                                    .strong()
                                    .size(15.)
                                    .color(if selected { MINT } else { Color32::WHITE }),
                                );
                                if let (Some(c), Some(e)) = (c, e) {
                                    let card = hip::Card::new(index + 1, key.1, String::new(), c, e);
                                    ui.label(card.values());
                                    ui.colored_label(if card.distance.is_some() { MINT } else { WARN }, card.ab());
                                } else {
                                    ui.colored_label(
                                        WARN,
                                        if c.is_some() {
                                            tr!("타원 필요", "Ellipse required")
                                        } else {
                                            tr!("원 필요", "Circle required")
                                        },
                                    );
                                }
                                angle_warning(ui, c, e);
                            })
                            .response;
                        click = ui
                            .interact(info.rect, ui.id().with("select"), Sense::click())
                            .on_hover_text(tr!(
                                "해당 영상으로 이동하고 이 측정을 강조합니다.",
                                "Go to image and highlight this measurement."
                            ))
                            .clicked();
                        ui.horizontal(|ui| {
                            ui.add_enabled_ui(c.is_some() && e.is_some(), |ui| {
                                display |= ui.toggle_value(&mut labels, tr!("라벨 보기", "Labels")).changed();
                                display |= ui.toggle_value(&mut model, tr!("3D 보기", "3D view")).changed();
                            });
                        });
                        if model {
                            ui.colored_label(
                                WARN,
                                tr!("3D 추정 모형 · 깊이 방향 미확정", "3D estimate · Depth direction unknown"),
                            );
                        }
                        ui.horizontal(|ui| {
                            for s in [Laterality::Rt, Laterality::Lt, Laterality::Unset] {
                                changed |= ui.selectable_value(&mut side, s, s.label()).changed();
                            }
                            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                                if ui.small_button(tr!("삭제", "Delete")).clicked() {
                                    self.hip.remove = Some((key.clone(), g));
                                }
                            });
                        });
                        changed |= ui
                            .add(
                                egui::TextEdit::singleline(&mut memo)
                                    .hint_text(tr!("메모 입력", "Add note"))
                                    .char_limit(500)
                                    .desired_width(f32::INFINITY),
                            )
                            .changed();
                        if self.hip.remove.as_ref() == Some(&(key.clone(), g)) {
                            ui.horizontal(|ui| {
                                if ui.button(tr!("이 측정 삭제", "Delete measurement")).clicked() {
                                    remove = true
                                }
                                if ui.button(tr!("취소", "Cancel")).clicked() {
                                    self.hip.remove = None;
                                }
                            });
                        }
                    });
                });
                if display {
                    self.annots.display_options(&key, g, labels, model);
                    click = true;
                }
                if changed {
                    self.annots.note(&key, g, side, memo);
                }
                if click {
                    self.views[vi].index = index;
                    self.views[vi].playing = false;
                    self.focus_card(key.clone(), g);
                    self.sync_from(vi);
                }
                if remove {
                    self.annots.remove_group(&key, g);
                    self.hip.remove = None;
                    if selected {
                        self.hip.focus = None;
                        self.set_tool(Tool::Select);
                    }
                }
                ui.add_space(7.);
            }
        });
    }
}
