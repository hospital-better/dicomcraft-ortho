#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

// Copyright © 2026 Seon-Jin Yoon. Source available under the terms in LICENSE. See LICENSE for the analysis notice.
static ENGLISH: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
fn english() -> bool {
    ENGLISH.load(std::sync::atomic::Ordering::Relaxed)
}
macro_rules! tr {
    ($ko:literal,$en:literal) => {
        if crate::english() {
            $en
        } else {
            $ko
        }
    };
}
macro_rules! trf {($ko:literal,$en:literal $(,$arg:expr)* $(,)?)=>{if crate::english(){format!($en $(,$arg)*)}else{format!($ko $(,$arg)*)}}}
fn development_credits() -> &'static str {
    tr!(
        "DICOMcraft Ortho는 널리 알려진 오픈소스 기법을 바탕으로 부민병원 원재연 과장님의 측정 방식에 맞춰 만든 프로그램입니다.\n\n코드 작성 도구 · AI\nAI 실행 · 윤선진 (Seon-Jin Yoon)",
        "DICOMcraft Ortho adapts established open-source techniques to the measurement workflow of Dr. 원재연 at Bumin Hospital.\n\nCode written using AI\nAI tools operated by Seon-Jin Yoon (윤선진)"
    )
}

mod annot;
mod app;
mod cup;
mod cup_overlay;
mod dicom_load;
mod jpeg12;
mod drives;
mod ecg;
mod hip;
mod hip_zip;
mod library;
mod phantom;
mod quant;
mod render;
mod roi_file;
mod single;
mod xlsx;
mod updates;

use std::path::PathBuf;

fn crash_log_path() -> PathBuf {
    let base = std::env::var_os("LOCALAPPDATA")
        .map(PathBuf::from)
        .unwrap_or_else(std::env::temp_dir);
    base.join("DicomOS").join("error-log.txt")
}

fn main() {
    // Record unexpected errors to a log instead of losing them.
    std::panic::set_hook(Box::new(|info| {
        let path = crash_log_path();
        if let Some(dir) = path.parent() {
            let _ = std::fs::create_dir_all(dir);
        }
        let msg = format!("{:?} {}\n", std::time::SystemTime::now(), info);
        use std::io::Write;
        if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(&path) {
            let _ = f.write_all(msg.as_bytes());
        }
        eprintln!("{msg}");
    }));

    let args: Vec<String> = std::env::args().skip(1).collect();
    let mut screenshot: Option<PathBuf> = None;
    let mut open: Vec<PathBuf> = Vec::new();
    let mut layout = (1usize, 1usize);
    let mut active = 0usize;
    let mut pick: Vec<String> = Vec::new();
    let mut start_tab: Option<u8> = None;
    let mut new_window = false;
    let mut focus: Option<PathBuf> = None;
    let mut i = 0;
    while i < args.len() {
        match args[i].as_str() {
            "--layout" => {
                // e.g. --layout 2x2 : start with the screen split into panes
                if let Some((r, c)) = args.get(i + 1).and_then(|v| v.split_once(['x', 'X'])) {
                    layout = (r.parse().unwrap_or(1usize).clamp(1, 2), c.parse().unwrap_or(1usize).clamp(1, 2));
                }
                i += 1;
            }
            "--pick" => {
                // put the series whose description contains this text into the next pane
                if let Some(t) = args.get(i + 1) {
                    pick.push(t.clone());
                }
                i += 1;
            }
            "--tab" => {
                start_tab = args
                    .get(i + 1)
                    .and_then(|t| ["home", "measure", "view", "cup"].iter().position(|x| x == t))
                    .map(|i| i as u8);
                i += 1;
            }
            "--english" => ENGLISH.store(true, std::sync::atomic::Ordering::Relaxed),
            "--new-window" => new_window = true,
            "--folder-of" => {
                // Explorer "open with" on one file: read every DICOM file in its folder too
                if let Some(f) = args.get(i + 1).map(PathBuf::from) {
                    if f.is_file() && focus.is_none() {
                        focus = Some(f.clone());
                    }
                    open.extend(single::folder_of(&f));
                }
                i += 1;
            }
            "--active" => {
                active = args.get(i + 1).and_then(|v| v.parse().ok()).unwrap_or(0usize).min(3);
                i += 1;
            }
            "--screenshot" => {
                screenshot = args.get(i + 1).map(PathBuf::from);
                i += 1;
            }
            "--scan" => {
                let root = args.get(i + 1).map(PathBuf::from).unwrap_or_else(|| PathBuf::from("."));
                let report = library::scan_report(&root);
                println!("{report}");
                return;
            }
            other => open.push(PathBuf::from(other)),
        }
        i += 1;
    }

    // Explorer starts one copy per selected item: send the paths to the window already open
    let testing = screenshot.is_some() || !pick.is_empty();
    let req = single::Request { paths: open, focus };
    let inbox = if testing {
        None
    } else {
        match single::start(&req, !new_window) {
            single::Start::Forwarded => return,
            single::Start::Window(inbox) => inbox,
        }
    };
    let single::Request { paths: open, focus } = req;

    let mut viewport = egui::ViewportBuilder::default()
        .with_title(format!("DICOMcraft Ortho {} · Freeware", env!("CARGO_PKG_VERSION")))
        .with_inner_size([1360.0, 860.0])
        .with_min_inner_size([800.0, 520.0]);
    if let Ok(img) = image::load_from_memory(include_bytes!("../installer/app.png")) {
        let rgba = img.to_rgba8();
        let (w, h) = rgba.dimensions();
        viewport = viewport.with_icon(egui::IconData {
            rgba: rgba.into_raw(),
            width: w,
            height: h,
        });
    }
    if screenshot.is_some() {
        viewport = viewport.with_active(false);
        #[cfg(windows)]
        {
            viewport = viewport.with_window_level(egui::WindowLevel::AlwaysOnBottom);
        }
    }
    // screenshot checks: the mouse of whoever is at the computer must not act on the hidden
    // window, and its panel sizes and other window state must not overwrite the real settings
    let persistence_path = screenshot.as_ref().map(|_| std::env::temp_dir().join("dicom-os-checks"));
    if screenshot.is_some() {
        viewport = viewport.with_mouse_passthrough(true);
    }
    let options = eframe::NativeOptions {
        viewport,
        persistence_path,
        persist_window: screenshot.is_none(),
        ..Default::default()
    };
    let result = eframe::run_native(
        "DICOM OS 정형외과 뷰어", // Legacy eframe storage ID, independent of the visible title.
        options,
        Box::new(move |cc| {
            let mut app = app::ViewerApp::new(cc, open, screenshot, layout, active);
            app.pick = pick;
            app.start_tab = start_tab;
            app.focus_file = focus;
            if let Some(ib) = inbox {
                ib.attach(&cc.egui_ctx);
                app.inbox = Some(ib);
            }
            Ok(Box::new(app))
        }),
    );
    if let Err(e) = result {
        eprintln!("창을 열 수 없습니다: {e}");
    }
}
