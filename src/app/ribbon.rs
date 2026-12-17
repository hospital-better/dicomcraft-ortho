use super::*;
use egui::{PopupCloseBehavior, Ui};

pub(super) const ACCENT: Color32 = Color32::from_rgb(64, 140, 230);
pub(super) const TAB_BG: Color32 = Color32::from_rgb(22, 24, 28);
const BODY_BG: Color32 = Color32::from_rgb(38, 42, 48);
const SEP: Color32 = Color32::from_rgb(64, 68, 76);
const CONTENT_H: f32 = 62.0;
const CAPTION_H: f32 = 16.0;

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(super) enum RibbonTab {
    Home,
    Measure,
    View,
}

impl RibbonTab {
    pub fn label(self) -> &'static str {
        match self {
            RibbonTab::Home => tr!("홈", "Home"),
            RibbonTab::Measure => tr!("측정", "Measure"),
            RibbonTab::View => tr!("보기", "View"),
        }
    }
    pub fn to_u8(self) -> u8 {
        self as u8
    }
    pub fn from_u8(v: u8) -> RibbonTab {
        Self::ALL.get(v as usize).copied().unwrap_or(Self::Home)
    }
    pub const ALL: [Self; 3] = [Self::Home, Self::Measure, Self::View];
}
// ------------------------------------------------------------------------------------------
// Widgets
// ------------------------------------------------------------------------------------------

fn text_w(ui: &Ui, s: &str, size: f32) -> f32 {
    ui.fonts(|f| f.layout_no_wrap(s.to_string(), FontId::proportional(size), Color32::WHITE).size().x)
}

/// Large button: icon above a label (one or two lines, split with '\n').
fn big(ui: &mut Ui, icon: &str, label: &str, on: bool, tip: &str) -> egui::Response {
    big_ex(ui, icon, label, on, true, tip)
}

/// A label ending in " ▾" marks a drop-down: the marker is drawn as a small triangle
/// (the ▾ glyph is not in the proportional fonts).
fn split_drop(label: &str) -> (&str, bool) {
    match label.strip_suffix(" ▾") {
        Some(l) => (l, true),
        None => (label, false),
    }
}

fn drop_mark(p: &egui::Painter, at: Pos2, col: Color32) {
    p.add(egui::Shape::convex_polygon(
        vec![at + Vec2::new(-3.5, -1.5), at + Vec2::new(3.5, -1.5), at + Vec2::new(0.0, 2.5)],
        col,
        Stroke::NONE,
    ));
}

fn big_ex(ui: &mut Ui, icon: &str, label: &str, on: bool, enabled: bool, tip: &str) -> egui::Response {
    let (label, drop) = split_drop(label);
    let lw = label.lines().map(|l| text_w(ui, l, 12.0)).fold(0.0, f32::max) + if drop { 12.0 } else { 0.0 };
    let w = (lw + 14.0).max(50.0);
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, CONTENT_H), if enabled { Sense::click() } else { Sense::hover() });
    let p = ui.painter();
    let fg = if enabled {
        ui.visuals().text_color()
    } else {
        ui.visuals().weak_text_color()
    };
    if on {
        p.rect(rect.shrink(1.0), 4.0, ACCENT.gamma_multiply(0.28), Stroke::new(1.0_f32, ACCENT));
    } else if enabled && resp.hovered() {
        p.rect_filled(rect.shrink(1.0), 4.0, Color32::from_white_alpha(16));
    }
    let icon_size = if icon.chars().count() > 1 && icon.is_ascii() { 17.0 } else { 22.0 };
    p.text(
        rect.center_top() + Vec2::new(0.0, 19.0),
        Align2::CENTER_CENTER,
        icon,
        FontId::proportional(icon_size),
        if on { Color32::WHITE } else { fg },
    );
    let shift = if drop { -6.0 } else { 0.0 };
    for (i, l) in label.lines().enumerate() {
        let c = rect.center_top() + Vec2::new(shift, 40.0 + i as f32 * 13.0);
        p.text(c, Align2::CENTER_CENTER, l, FontId::proportional(12.0), fg);
        if drop && i + 1 == label.lines().count() {
            drop_mark(p, c + Vec2::new(text_w(ui, l, 12.0) / 2.0 + 8.0, 0.0), fg);
        }
    }
    if tip.is_empty() {
        resp
    } else {
        resp.on_hover_text(tip)
    }
}

/// Small button: icon and label on one row.
fn small(ui: &mut Ui, icon: &str, label: &str, on: bool, tip: &str) -> egui::Response {
    let (label, drop) = split_drop(label);
    let w = text_w(ui, label, 12.0) + if icon.is_empty() { 12.0 } else { 30.0 } + if drop { 12.0 } else { 0.0 };
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 20.0), Sense::click());
    let p = ui.painter();
    let fg = ui.visuals().text_color();
    if on {
        p.rect(rect, 3.0, ACCENT.gamma_multiply(0.28), Stroke::new(1.0_f32, ACCENT));
    } else if resp.hovered() {
        p.rect_filled(rect, 3.0, Color32::from_white_alpha(16));
    }
    let mut x = rect.left() + 6.0;
    if !icon.is_empty() {
        p.text(
            Pos2::new(x + 8.0, rect.center().y),
            Align2::CENTER_CENTER,
            icon,
            FontId::proportional(14.0),
            fg,
        );
        x += 20.0;
    }
    p.text(
        Pos2::new(x, rect.center().y),
        Align2::LEFT_CENTER,
        label,
        FontId::proportional(12.0),
        fg,
    );
    if drop {
        drop_mark(p, Pos2::new(rect.right() - 9.0, rect.center().y), fg);
    }
    if tip.is_empty() {
        resp
    } else {
        resp.on_hover_text(tip)
    }
}

/// Icon of the Cobb button: two endplate lines closing in, the measured angle as a dashed arc.
fn cobb_icon(ui: &Ui, rect: Rect, on: bool) {
    let p = ui.painter();
    let col = if on { Color32::WHITE } else { ui.visuals().text_color() };
    let c = rect.center_top() + Vec2::new(0.0, 19.0);
    let s = Stroke::new(1.6_f32, col);
    p.line_segment([c + Vec2::new(-12.0, -8.0), c + Vec2::new(6.0, -3.0)], s);
    p.line_segment([c + Vec2::new(-12.0, 8.0), c + Vec2::new(6.0, 3.0)], s);
    let x = c + Vec2::new(17.0, 0.0);
    let arc: Vec<Pos2> = (0..=8)
        .map(|i| x + Vec2::angled(std::f32::consts::PI + (i as f32 / 8.0 - 0.5) * 0.55) * 9.0)
        .collect();
    p.extend(egui::Shape::dashed_line(
        &arc,
        Stroke::new(1.2_f32, col.gamma_multiply(0.7)),
        2.5,
        2.0,
    ));
}

/// A button that opens a drop-down below it.
fn dropdown<R>(ui: &mut Ui, id: &str, resp: egui::Response, add: impl FnOnce(&mut Ui) -> R) -> Option<R> {
    let pid = ui.make_persistent_id(("ribbon-pop", id));
    if resp.clicked() {
        ui.memory_mut(|m| m.toggle_popup(pid));
    }
    egui::popup_below_widget(ui, pid, &resp, PopupCloseBehavior::CloseOnClickOutside, |ui| {
        ui.set_min_width(200.0);
        add(ui)
    })
}

fn close_popup(ui: &mut Ui) {
    ui.memory_mut(|m| m.close_popup());
}

/// A column of small widgets (up to three rows), top-aligned.
fn column(ui: &mut Ui, add: impl FnOnce(&mut Ui)) {
    ui.vertical(|ui| {
        ui.spacing_mut().item_spacing.y = 1.0;
        add(ui);
    });
}

/// A labelled group of the ribbon, followed by a separator line.
fn group(ui: &mut Ui, caption: &str, add: impl FnOnce(&mut Ui)) {
    let cw = text_w(ui, caption, 11.0) + 8.0;
    let r = ui
        .vertical(|ui| {
            ui.spacing_mut().item_spacing.y = 0.0;
            let c = ui
                .horizontal_top(|ui| {
                    ui.spacing_mut().item_spacing.x = 6.0;
                    ui.set_min_height(CONTENT_H);
                    add(ui);
                })
                .response
                .rect;
            let (cap, _) = ui.allocate_exact_size(Vec2::new(c.width().max(cw), CAPTION_H), Sense::hover());
            ui.painter().text(
                cap.center(),
                Align2::CENTER_CENTER,
                caption,
                FontId::proportional(11.0),
                ui.visuals().weak_text_color(),
            );
        })
        .response
        .rect;
    ui.add_space(6.0);
    let x = ui.cursor().min.x;
    ui.painter().line_segment(
        [Pos2::new(x, r.top() + 4.0), Pos2::new(x, r.bottom() - 2.0)],
        Stroke::new(1.0_f32, SEP),
    );
    ui.add_space(7.0);
}

/// A tab of the tab row.
fn tab(ui: &mut Ui, label: &str, selected: bool) -> egui::Response {
    let w = text_w(ui, label, 13.0) + 26.0;
    let (rect, resp) = ui.allocate_exact_size(Vec2::new(w, 28.0), Sense::click());
    let p = ui.painter();
    if selected {
        p.rect_filled(
            Rect::from_min_max(rect.min + Vec2::new(0.0, 3.0), rect.max),
            egui::Rounding {
                nw: 4.0,
                ne: 4.0,
                sw: 0.0,
                se: 0.0,
            },
            BODY_BG,
        );
    } else if resp.hovered() {
        p.rect_filled(rect.shrink2(Vec2::new(0.0, 3.0)), 4.0, Color32::from_white_alpha(12));
    }
    let col = if selected { Color32::WHITE } else { ui.visuals().text_color() };
    p.text(
        rect.center() + Vec2::new(0.0, 1.0),
        Align2::CENTER_CENTER,
        label,
        FontId::proportional(13.0),
        col,
    );
    if selected {
        let tw = text_w(ui, label, 13.0);
        let y = rect.bottom() - 3.0;
        p.line_segment(
            [Pos2::new(rect.center().x - tw / 2.0, y), Pos2::new(rect.center().x + tw / 2.0, y)],
            Stroke::new(2.5_f32, ACCENT),
        );
    }
    resp
}

impl ViewerApp {
    pub(super) fn ribbon(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        // --- tab row
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 2.0;
            ui.add_space(4.0);
            let file = egui::Button::new(RichText::new(tr!("파일", "File")).color(Color32::WHITE).strong())
                .fill(ACCENT)
                .min_size(Vec2::new(58.0, 24.0));
            egui::menu::menu_custom_button(ui, file, |ui| {
                ui.set_min_width(240.0);
                self.file_menu(ui, ctx);
            });
            ui.add_space(6.0);
            let tabs = RibbonTab::ALL;
            for t in tabs {
                let r = tab(ui, t.label(), self.ribbon_tab == t && !self.ribbon_collapsed);
                if r.double_clicked() {
                    self.ribbon_collapsed = !self.ribbon_collapsed;
                } else if r.clicked() {
                    if self.ribbon_tab == t && !self.ribbon_collapsed {
                        // same tab again: nothing
                    } else {
                        self.ribbon_collapsed = false;
                    }
                    self.select_tab(t);
                }
            }
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.add_space(6.0);
                let mut en = crate::english();
                ui.selectable_value(&mut en, true, "English");
                ui.selectable_value(&mut en, false, "한국어");
                if en != crate::english() {
                    crate::ENGLISH.store(en, std::sync::atomic::Ordering::Relaxed);
                    self.message.clear();
                    ctx.request_repaint();
                }
                ui.add_space(10.);
                if ui.available_width() > 275. {
                    ui.label(
                        RichText::new(tr!("윤선진 작성 · Seon-Jin Yoon", "By Seon-Jin Yoon · 윤선진"))
                            .small()
                            .color(Color32::WHITE),
                    )
                    .on_hover_text(include_str!("../../LICENSE"));
                }
                if ui.available_width() > 240. {
                    ui.add_space(7.);
                    ui.label(
                        RichText::new("DICOMcraft Ortho")
                            .size(15.)
                            .strong()
                            .color(Color32::from_rgb(108, 209, 243)),
                    );
                    ui.add_space(7.);
                }
                let arrow = if self.ribbon_collapsed { "⏷" } else { "⏶" };
                if ui
                    .small_button(arrow)
                    .on_hover_text(tr!(
                        "리본 접기/펴기 (탭을 두 번 눌러도 됩니다)",
                        "Toggle ribbon (double-click a tab)"
                    ))
                    .clicked()
                {
                    self.ribbon_collapsed = !self.ribbon_collapsed;
                }
                if ui
                    .small_button("?")
                    .on_hover_text(tr!("마우스·단축키 안내 (F1)", "Mouse and shortcuts (F1)"))
                    .clicked()
                {
                    self.show_help = true;
                }
            });
        });
        if self.ribbon_collapsed {
            return;
        }
        // --- band
        egui::Frame::none()
            .fill(BODY_BG)
            .inner_margin(egui::Margin {
                left: 8.0,
                right: 8.0,
                top: 5.0,
                bottom: 3.0,
            })
            .show(ui, |ui| {
                ui.set_min_width(ui.available_width());
                egui::ScrollArea::horizontal()
                    .id_salt("ribbon-scroll")
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        ui.horizontal_top(|ui| {
                            ui.spacing_mut().item_spacing.x = 2.0;
                            match self.ribbon_tab {
                                RibbonTab::Home => self.ribbon_home(ui, ctx),
                                RibbonTab::Measure => self.ribbon_measure(ui),
                                RibbonTab::View => self.ribbon_view(ui),
                            }
                        });
                    });
            });
    }

    pub(super) fn select_tab(&mut self, t: RibbonTab) {
        if t != RibbonTab::Measure && matches!(self.tool, Tool::Cup(_) | Tool::CupPair) {
            self.set_tool(Tool::Select);
        }
        if t != RibbonTab::Home {
            self.hip.review = false;
        }
        self.ribbon_tab = t;
    }
    fn file_menu(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        if ui.button(tr!("📄 파일 열기...    Ctrl+O", "Open files...    Ctrl+O")).clicked() {
            ui.close_menu();
            self.cmd_open_files(ctx);
        }
        if ui.button(tr!("📁 폴더 열기...", "Open folder...")).clicked() {
            ui.close_menu();
            self.cmd_open_folder(ctx);
        }
        if let Some(dir) = pacsplus_image_dir() {
            if ui.button(tr!("🏥 PACSPLUS 영상 폴더", "PACSPLUS folder")).clicked() {
                ui.close_menu();
                self.open_paths(vec![dir], ctx);
            }
        }
        ui.menu_button(tr!("🕘 최근 폴더", "Recent folders"), |ui| {
            if self.recent.is_empty() {
                ui.label(tr!("최근에 연 폴더가 없습니다", "No recent folders"));
            }
            let mut pick = None;
            for r in &self.recent {
                if ui.button(r).clicked() {
                    pick = Some(PathBuf::from(r));
                    ui.close_menu();
                }
            }
            if let Some(p) = pick {
                self.open_paths(vec![p], ctx);
            }
        });
        ui.separator();
        if ui
            .button(tr!("🖼 현재 화면을 그림(PNG)으로 저장...  Ctrl+S", "Save screen as PNG...  Ctrl+S"))
            .clicked()
        {
            ui.close_menu();
            self.cmd_export_view(ctx);
        }
        if ui
            .button(tr!("🏷 DICOM 태그를 글자 파일로 저장...", "Save DICOM tags as text..."))
            .clicked()
        {
            ui.close_menu();
            self.cmd_save_tags();
        }
        if ui.button(tr!("💾 문제 목록 보고서 저장...", "Save issues report...")).clicked() {
            ui.close_menu();
            self.save_report();
        }
        if ui
            .add_enabled(
                !self.hip.review
                    && self.hip.idle()
                    && self.lib.scanning == 0
                    && !self.lib.has_demo()
                    && self.views[self.active].current().is_some(),
                egui::Button::new(tr!("시리즈 측정·주석 HIP 저장…", "Save series annotations to HIP…")),
            )
            .on_hover_text(tr!(
                "원본 DICOM과 환자정보가 포함됩니다. 주석은 HIP에만 저장됩니다.",
                "Includes original DICOM and patient data. Only HIP saves annotations."
            ))
            .clicked()
        {
            ui.close_menu();
            self.hip.panel = true;
            self.nav.timeline = false;
            self.save_hip();
        }
        ui.separator();
        if ui.button(tr!("✖ 모두 닫기", "Close all")).clicked() {
            ui.close_menu();
            self.cmd_close_all();
        }
        if ui.button(tr!("끝내기", "Exit")).clicked() {
            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
        }
    }

    // --------------------------------------------------------------------------------------
    // 홈
    // --------------------------------------------------------------------------------------
    fn ribbon_home(&mut self, ui: &mut Ui, ctx: &egui::Context) {
        group(ui, "HIP", |ui| {
            if big_ex(
                ui,
                "HIP",
                tr!("HIP 파일 열기", "Open HIP"),
                self.hip.review,
                self.hip.idle(),
                tr!("여러 HIP 파일을 함께 엽니다.", "Open one or more HIP files"),
            )
            .clicked()
            {
                if let Some(paths) = rfd::FileDialog::new().add_filter("HIP", &["hip"]).pick_files() {
                    self.hip.open(paths);
                }
            }
            if big_ex(
                ui,
                "CSV",
                tr!("측정값 일괄 내보내기", "Export CSV"),
                false,
                !self.hip.files.is_empty() && self.hip.idle(),
                tr!(
                    "열린 HIP 파일을 Excel용 CSV로 저장합니다.",
                    "Export open HIP files to CSV for Excel"
                ),
            )
            .clicked()
            {
                self.hip.export();
            }
            if big_ex(
                ui,
                "XLSX",
                tr!("XLSX 일괄 내보내기", "Export XLSX"),
                false,
                !self.hip.files.is_empty() && self.hip.idle(),
                tr!(
                    "전체 HIP의 환자정보와 측정 사진을 엑셀에 저장합니다.",
                    "Export all patient data and measurement images to Excel."
                ),
            )
            .clicked()
            {
                self.hip.export_xlsx();
            }
            if big_ex(
                ui,
                "JPG",
                tr!("JPG 일괄 내보내기", "Export JPGs"),
                false,
                !self.hip.files.is_empty() && self.hip.idle(),
                tr!(
                    "열린 HIP 전체의 카드별 JPG와 CSV를 폴더에 저장합니다.",
                    "Export all card JPGs and matching CSV to a folder"
                ),
            )
            .clicked()
            {
                self.hip.export_jpg();
            }
            if !self.hip.files.is_empty()
                && big(
                    ui,
                    "▤",
                    &trf!("목록 {}", "List {}", self.hip.files.len()),
                    self.hip.review,
                    tr!("HIP 검토 화면 전환", "Toggle HIP review"),
                )
                .clicked()
            {
                self.hip.review = !self.hip.review;
            }
        });
        if self.hip.review {
            group(ui, tr!("검토", "Review"), |ui| {
                if big(
                    ui,
                    "←",
                    tr!("뷰어로 돌아가기", "Back to viewer"),
                    false,
                    tr!("HIP 파일 목록은 유지됩니다.", "Keep the HIP list open"),
                )
                .clicked()
                {
                    self.hip.review = false;
                }
            });
            return;
        }
        group(ui, tr!("열기", "Open"), |ui| {
            if big(
                ui,
                "📄",
                tr!("파일", "File"),
                false,
                tr!("DICOM 파일 열기 (Ctrl+O)", "Open DICOM files (Ctrl+O)"),
            )
            .clicked()
            {
                self.cmd_open_files(ctx);
            }
            if big(
                ui,
                "📁",
                tr!("폴더", "Folder"),
                false,
                tr!("폴더 안의 모든 DICOM (하위 폴더 포함)", "Open DICOM files including subfolders"),
            )
            .clicked()
            {
                self.cmd_open_folder(ctx);
            }
            if let Some(dir) = pacsplus_image_dir() {
                if big(
                    ui,
                    "🏥",
                    "PACSPLUS",
                    false,
                    &trf!("원본 프로그램이 받아 둔 영상 폴더:\n{}", "PACSPLUS folder {}", dir.display()),
                )
                .clicked()
                {
                    self.open_paths(vec![dir], ctx);
                }
            }
            column(ui, |ui| {
                let r = small(ui, "🕘", tr!("최근 폴더 ▾", "Recent ▾"), false, "");
                let mut pick = None;
                dropdown(ui, "recent", r, |ui| {
                    if self.recent.is_empty() {
                        ui.label(tr!("최근에 연 폴더가 없습니다", "No recent folders"));
                    }
                    for r in &self.recent {
                        if ui.button(r).clicked() {
                            pick = Some(PathBuf::from(r));
                        }
                    }
                });
                if let Some(p) = pick {
                    close_popup(ui);
                    self.open_paths(vec![p], ctx);
                }
                if small(
                    ui,
                    "🖼",
                    tr!("화면 저장", "Screenshot"),
                    false,
                    tr!("현재 창을 PNG로 저장 (Ctrl+S)", "Save window as PNG (Ctrl+S)"),
                )
                .clicked()
                {
                    self.cmd_export_view(ctx);
                }
                if small(ui, "✖", tr!("모두 닫기", "Close all"), false, "").clicked() {
                    self.cmd_close_all();
                }
            });
        });
        group(ui, tr!("목록", "List"), |ui| {
            let on = self.nav.timeline;
            if big_ex(
                ui,
                "📅",
                tr!("타임라인","Timeline"),
                on,
                !self.lib.patients.is_empty(),
                tr!("열린 모든 검사를 날짜순 타임라인으로 크게 봅니다.\n병원마다 다른 색 줄에, 같은 날짜는 같은 열에 놓입니다.\n검사나 시리즈 사진을 누르면 그 영상으로 돌아갑니다. (Ctrl+T, 닫기: Esc)","Browse studies by hospital and date (Ctrl+T, Esc to close)"),
            )
            .clicked()
            {
                self.nav_set_timeline(!on);
            }
        });
        group(ui, tr!("화면 배치", "Layout"), |ui| {
            for pair in [[("1×1", 1, 1), ("2×1", 2, 1)], [("1×2", 1, 2), ("2×2", 2, 2)]] {
                column(ui, |ui| {
                    for (l, r, c) in pair {
                        if small(
                            ui,
                            "",
                            l,
                            self.rows == r && self.cols == c,
                            &trf!("화면 {r} × {c}", "Grid {r} × {c}"),
                        )
                        .clicked()
                        {
                            self.set_layout(r, c);
                        }
                    }
                });
            }
        });
        group(ui, tr!("마우스 도구", "Mouse tools"), |ui| {
            for (t, icon, label, tip) in [
                (
                    Tool::WindowLevel,
                    "◐",
                    tr!("밝기/대비", "Window"),
                    tr!(
                        "끌어서 밝기/대비 조절 (W) · 오른쪽 버튼 끌기는 언제나 W/L",
                        "Drag for W/L (W). Right drag always adjusts W/L"
                    ),
                ),
                (
                    Tool::Pan,
                    "✋",
                    tr!("이동", "Pan"),
                    tr!(
                        "끌어서 영상 이동 (P) · 가운데 버튼은 언제나 이동",
                        "Drag to pan (P). Middle drag always pans"
                    ),
                ),
                (
                    Tool::Zoom,
                    "🔍",
                    tr!("확대", "Zoom"),
                    tr!(
                        "드래그 시작점을 중심으로 확대/축소 (Z) · Ctrl+휠은 커서 위치 중심",
                        "Drag to zoom at the starting point (Z). Ctrl+wheel zooms at cursor"
                    ),
                ),
                (
                    Tool::Scroll,
                    "↕",
                    tr!("넘기기", "Scroll"),
                    tr!("위아래로 끌어 영상 넘기기 · 휠", "Drag vertically or scroll"),
                ),
                (
                    Tool::Magnify,
                    "🔎",
                    tr!("돋보기", "Lens"),
                    tr!("누르고 있는 동안 크게 봅니다 (M)", "Hold to magnify (M)"),
                ),
                (
                    Tool::Select,
                    "↖",
                    tr!("선택", "Select"),
                    tr!(
                        "측정/주석을 골라 옮기고 Delete로 지웁니다 (S)",
                        "Select and move annotations, Delete to remove (S)"
                    ),
                ),
            ] {
                if big(ui, icon, label, self.tool == t, tip).clicked() {
                    self.set_tool(t);
                }
            }
        });
        let a = self.active;
        group(ui, tr!("영상", "Image"), |ui| {
            column(ui, |ui| {
                if small(ui, "◐", tr!("자동 W/L", "Auto W/L"), false, "A").clicked() {
                    self.cmd_auto_wl();
                }
                let r = small(ui, "▤", tr!("프리셋 ▾", "Presets ▾"), false, "");
                let mut choice: Option<Option<(f64, f64)>> = None;
                let img = self.current_image(a);
                dropdown(ui, "presets", r, |ui| {
                    if ui.button(tr!("파일에 저장된 값", "Stored window")).clicked() {
                        choice = Some(None);
                    }
                    if let Some(img) = &img {
                        for (c, w, e) in &img.window_explanations {
                            let label = if e.is_empty() {
                                trf!("파일: {w:.0} / {c:.0}", "File {w:.0} / {c:.0}")
                            } else {
                                trf!("파일 {e}: {w:.0} / {c:.0}", "File {e} {w:.0} / {c:.0}")
                            };
                            if ui.button(label).clicked() {
                                choice = Some(Some((*c, *w)));
                            }
                        }
                    }
                    for (i, (name, c, w)) in PRESETS.iter().enumerate() {
                        let name = if crate::english() {
                            name.split('(').nth(1).unwrap_or(name).trim_end_matches(')')
                        } else {
                            name
                        };
                        if ui.button(format!("{} {name}  ({w:.0} / {c:.0})", i + 1)).clicked() {
                            choice = Some(Some((*c, *w)));
                        }
                    }
                });
                if let Some(c) = choice {
                    self.views[a].wl = c;
                    close_popup(ui);
                }
                if small(
                    ui,
                    "◑",
                    tr!("반전", "Invert"),
                    self.views[a].invert,
                    tr!("흑백 반전 (I)", "Invert grayscale (I)"),
                )
                .clicked()
                {
                    self.views[a].invert = !self.views[a].invert;
                }
            });
            column(ui, |ui| {
                if small(ui, "↻", tr!("90° 회전", "Rotate 90°"), false, "").clicked() {
                    self.views[a].rotate = (self.views[a].rotate + 1) % 4;
                }
                if small(ui, "⇔", tr!("좌우 뒤집기", "Flip horizontal"), self.views[a].flip_h, "").clicked() {
                    self.views[a].flip_h = !self.views[a].flip_h;
                }
                if small(ui, "↕", tr!("상하 뒤집기", "Flip vertical"), self.views[a].flip_v, "").clicked() {
                    self.views[a].flip_v = !self.views[a].flip_v;
                }
            });
            column(ui, |ui| {
                if small(ui, "⛶", tr!("화면 맞춤", "Fit"), false, "F").clicked() {
                    self.cmd_fit();
                }
                if small(ui, "", tr!("1:1 실제 크기", "Actual size"), false, "").clicked() {
                    self.cmd_one_to_one(ctx);
                }
                if small(ui, "⟲", tr!("원래대로", "Reset"), false, "R").clicked() {
                    self.views[a].reset_view();
                }
            });
        });
        group(ui, tr!("재생", "Play"), |ui| {
            let playing = self.views[a].playing;
            if big(
                ui,
                if playing { "⏸" } else { "▶" },
                if playing { tr!("멈춤", "Pause") } else { tr!("재생", "Play") },
                playing,
                tr!("연속 재생 (Space)", "Cine (Space)"),
            )
            .clicked()
            {
                self.views[a].playing = !playing;
            }
            column(ui, |ui| {
                ui.add_space(18.0);
                ui.add(egui::DragValue::new(&mut self.cine_fps).range(1.0..=60.0).suffix(" fps").speed(0.2));
            });
        });
        group(ui, tr!("동기화", "Sync"), |ui| {
            column(ui, |ui| {
                ui.checkbox(&mut self.sync_scroll, tr!("위치", "Position")).on_hover_text(tr!(
                    "같은 방향(예: Axial끼리)의 다른 창을 같은 위치로 함께 넘깁니다",
                    "Sync position across panes in the same plane"
                ));
                ui.checkbox(&mut self.sync_wl, tr!("밝기/대비", "Window"));
                ui.checkbox(&mut self.sync_zoom, tr!("확대/이동", "Zoom/pan"));
            });
            column(ui, |ui| {
                ui.checkbox(&mut self.show_refs, tr!("참조선", "Reference lines"))
                    .on_hover_text(tr!(
                        "선택된 창의 현재 위치를 다른 방향 영상 위에 선으로 표시",
                        "Show current location on other planes"
                    ));
            });
        });
    }

    // --------------------------------------------------------------------------------------
    // 측정
    // --------------------------------------------------------------------------------------
    pub(super) fn cup_tools(&mut self, ui: &mut Ui) {
        ui.horizontal(|ui|{
            for kind in [Kind::Circle, Kind::Ellipse] {
                let on = self.tool == Tool::Cup(kind);
                let label = trf!("{} · {}점","{} · {} pts", kind.name(), kind.min());
                let tip = trf!("둘레를 따라 {}점 이상 클릭합니다. 잘못 찍은 점을 우클릭해 빼고 다시 찍으세요. Esc로 마칩니다. 다시 누르면 새로 그립니다.","Click at least {} rim points. Right-click a point to remove. Esc to finish. Press again to redraw.",
                    kind.min()
                );
                let r = big(ui, "", &label, on, &tip);
                let center = r.rect.center_top() + Vec2::new(0., 19.);
                let ry = if kind == Kind::Circle { 11. } else { 7. };
                let col = if kind == Kind::Circle {
                    Color32::from_rgb(63, 220, 255)
                } else {
                    Color32::from_rgb(255, 181, 55)
                };
                ui.painter().add(egui::Shape::closed_line(
                    (0..48)
                        .map(|i| {
                            let t = std::f32::consts::TAU * i as f32 / 48.;
                            center + Vec2::new((if kind == Kind::Circle { 11. } else { 15. }) * t.cos(), ry * t.sin())
                        })
                        .collect(),
                    Stroke::new(1.8_f32, col),
                ));
                if r.clicked() {
                    self.cup_start(Tool::Cup(kind));
                }
            }
            let r = big(
                ui,
                "",
                tr!("교점 지정","Set points"),
                self.tool == Tool::CupPair,
                tr!("원과 타원에서 교점 a, b를 차례로 클릭하세요. 라벨 보기로 교점 이름을 표시합니다.","Click intersections a and b. Enable Labels on the card to see node names."),
            );
            let o = r.rect.center_top() + Vec2::new(0., 19.);
            let col = Color32::from_rgb(106, 255, 150);
            let p = ui.painter();
            p.line_segment([o - Vec2::X * 14., o + Vec2::X * 14.], Stroke::new(1.7_f32, col));
            p.line_segment([o - Vec2::Y * 11., o + Vec2::Y * 11.], Stroke::new(1.7_f32, Color32::WHITE));
            for x in [-11., 11.] {
                p.circle_filled(o + Vec2::X * x, 3., col);
            }
            if r.clicked() {
                self.cup_start(Tool::CupPair);
            }
        });
    }
    fn ribbon_measure(&mut self, ui: &mut Ui) {
        group(ui, "Cup", |ui| {
            if big(
                ui,
                "◎",
                tr!("Cup 측정", "Cup"),
                self.hip.panel,
                tr!(
                    "오른쪽에서 Cup 측정을 추가하고 HIP 파일로 저장합니다.",
                    "Add Cup measurements and save the series to HIP"
                ),
            )
            .clicked()
            {
                self.toggle_cups();
            }
        });
        group(ui, tr!("측정", "Measure"), |ui| {
            for (t, icon, label) in [
                (AnnTool::Line, "📏", tr!("길이", "Length")),
                (AnnTool::Angle, "∠", tr!("각도", "Angle")),
                (AnnTool::Cobb, "", tr!("Cobb 각", "Cobb")),
                (AnnTool::Rect, "□", tr!("사각형", "Rectangle")),
                (AnnTool::Ellipse, "○", tr!("타원", "Ellipse")),
                (AnnTool::Freehand, "✏", tr!("자유 ROI", "Free ROI")),
            ] {
                let on = self.tool == Tool::Annot(t);
                let r = big(ui, icon, label, on, t.tip());
                if t == AnnTool::Cobb {
                    cobb_icon(ui, r.rect, on);
                }
                if r.clicked() {
                    self.set_tool(Tool::Annot(t));
                }
            }
            column(ui, |ui| {
                for (t, icon, label) in [
                    (AnnTool::Arrow, "↗", tr!("화살표", "Arrow")),
                    (AnnTool::Text, "T", tr!("글자", "Text")),
                    (AnnTool::Point, "•", tr!("점 값", "Point")),
                ] {
                    if small(ui, icon, label, self.tool == Tool::Annot(t), t.tip()).clicked() {
                        self.set_tool(Tool::Annot(t));
                    }
                }
            });
        });
        group(ui, tr!("편집", "Edit"), |ui| {
            if big(
                ui,
                "↖",
                tr!("선택", "Select"),
                self.tool == Tool::Select,
                tr!("측정/주석을 골라 옮깁니다 (S)", "Select and move (S)"),
            )
            .clicked()
            {
                self.set_tool(Tool::Select);
            }
            if big(
                ui,
                "✂",
                tr!("부분 지우기", "Erase"),
                self.tool == Tool::Erase,
                tr!("ROI 위를 문질러 일부만 지웁니다 (X)", "Brush to erase part of an ROI (X)"),
            )
            .clicked()
            {
                self.set_tool(Tool::Erase);
            }
            let r = big(
                ui,
                "🗑",
                tr!("지우기 ▾", "Delete ▾"),
                false,
                tr!("측정/주석 지우기", "Delete annotations"),
            );
            let mut act = 0;
            let has_sel = self.annots.has_selection();
            dropdown(ui, "delete", r, |ui| {
                if ui
                    .add_enabled(
                        has_sel,
                        egui::Button::new(tr!("선택 항목 지우기 (Delete)", "Delete selected (Delete)")),
                    )
                    .clicked()
                {
                    act = 1;
                }
                if ui.button(tr!("현재 영상 모두 지우기", "Clear image")).clicked() {
                    act = 2;
                }
                if ui.button(tr!("현재 시리즈 모두 지우기", "Clear series")).clicked() {
                    act = 3;
                }
                if ui.button(tr!("전체 지우기", "Clear all")).clicked() {
                    act = 4;
                }
            });
            match act {
                1 => self.cmd_delete_selected(),
                2 => self.cmd_delete_image(),
                3 => self.cmd_delete_series(),
                4 => self.cmd_delete_all(),
                _ => {}
            }
            if act != 0 {
                close_popup(ui);
            }
            column(ui, |ui| {
                if small(ui, "⟲", tr!("되돌리기", "Undo"), false, "Ctrl+Z").clicked() {
                    self.cmd_undo();
                }
                if small(
                    ui,
                    "⎘",
                    tr!("시리즈 전체에 복사", "Copy to series"),
                    false,
                    tr!("선택 항목을 시리즈의 모든 영상에 복사", "Copy selection to every image"),
                )
                .clicked()
                {
                    self.cmd_duplicate();
                }
                if self.tool == Tool::Erase {
                    ui.horizontal(|ui| {
                        ui.add(
                            egui::DragValue::new(&mut self.erase_mm)
                                .range(0.5..=30.0)
                                .speed(0.1)
                                .prefix(tr!("지우개 ", "Eraser "))
                                .suffix(" mm"),
                        );
                        ui.checkbox(&mut self.erase_selected_only, tr!("선택만", "Selected only"));
                    });
                }
            });
        });
        group(ui, tr!("단위", "Units"), |ui| {
            column(ui, |ui| {
                ui.radio_value(&mut self.annots.cm, false, "mm");
                ui.radio_value(&mut self.annots.cm, true, "cm");
            });
        });
    }

    // --------------------------------------------------------------------------------------
    fn ribbon_view(&mut self, ui: &mut Ui) {
        group(ui, tr!("영상 위 표시", "Overlays"), |ui| {
            column(ui, |ui| {
                ui.checkbox(&mut self.show_overlay, tr!("환자/영상 정보", "Patient / image"));
                ui.checkbox(&mut self.show_annots, tr!("측정/주석", "Annotations"));
            });
            column(ui, |ui| {
                ui.checkbox(&mut self.show_refs, tr!("참조선: 현재 위치", "Current position"));
                ui.checkbox(&mut self.show_ref_bounds, tr!("참조선: 처음/끝", "First / last"));
            });
        });
        group(ui, tr!("창", "Windows"), |ui| {
            if big(ui, "🏷", tr!("DICOM 태그", "DICOM tags"), self.show_tags, "").clicked() {
                self.show_tags = !self.show_tags;
            }
            let n_err = self.lib.problems.iter().filter(|p| p.kind == ProblemKind::Error).count();
            let label = if n_err > 0 {
                trf!("문제 {n_err}", "Issues {n_err}")
            } else {
                trf!("문제 ({})", "Issues ({})", self.lib.problems.len())
            };
            if big(
                ui,
                if n_err > 0 { "⚠" } else { "ⓘ" },
                &label,
                self.show_problems,
                tr!("읽지 못한 파일과 이유", "Files that could not be read"),
            )
            .clicked()
            {
                self.show_problems = !self.show_problems;
            }
        });
        group(ui, tr!("도움말", "Help"), |ui| {
            if big(
                ui,
                "⌨",
                tr!("단축키", "Shortcuts"),
                self.show_help,
                tr!("마우스·단축키 안내 (F1)", "Mouse and shortcuts (F1)"),
            )
            .clicked()
            {
                self.show_help = true;
            }
        });
    }
}

#[test]
fn only_viewer_tabs_are_restored() {
    assert_eq!(
        RibbonTab::ALL.map(RibbonTab::label),
        [tr!("홈", "Home"), tr!("측정", "Measure"), tr!("보기", "View")]
    );
    for tab in RibbonTab::ALL {
        assert_eq!(RibbonTab::from_u8(tab.to_u8()), tab);
    }
    assert_eq!(RibbonTab::from_u8(14), RibbonTab::Home);
}
