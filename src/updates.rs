//! Check the public Windows release without sending study or patient information.
use std::{
    path::PathBuf,
    process::Command,
    sync::mpsc,
    time::{Duration, Instant},
};
const API: &str = "https://api.github.com/repos/hospital-better/dicomcraft-ortho/releases/latest";
const BASE: &str = "https://github.com/hospital-better/dicomcraft-ortho/releases";
const FILE: &str = "DICOMcraft-Ortho-Setup.exe";
const MSI: &str = "DICOMcraft-Ortho.msi";

fn installer() -> &'static str {
    let msi_dir = std::env::var_os("LOCALAPPDATA").map(|p| PathBuf::from(p).join("DICOMcraft-Ortho-MSI"));
    if let (Ok(exe), Some(dir)) = (std::env::current_exe(), msi_dir) {
        if exe.parent() == Some(dir.as_path()) {
            return MSI;
        }
    }
    FILE
}

#[derive(Clone)]
struct Release {
    tag: String,
    url: String,
    digest: String,
    size: u64,
}

fn version(s: &str) -> Option<[u32; 3]> {
    let mut parts = s.strip_prefix('v').unwrap_or(s).split('.');
    let mut out = [0; 3];
    for n in &mut out {
        let p = parts.next()?;
        if !p.bytes().all(|b| b.is_ascii_digit()) {
            return None;
        }
        *n = p.parse().ok()?;
    }
    parts.next().is_none().then_some(out)
}

fn release(v: &serde_json::Value, installed: &str) -> Option<Release> {
    release_for(v, installed, installer())
}

fn release_for(v: &serde_json::Value, installed: &str, file: &str) -> Option<Release> {
    let tag = v["tag_name"].as_str()?;
    if v["draft"] != false || v["prerelease"] != false || version(tag)? <= version(installed)? {
        return None;
    }
    let url = format!("{BASE}/download/{tag}/{file}");
    let a = v["assets"].as_array()?.iter().find(|a| {
        a["name"] == file && a["browser_download_url"] == url && a["state"] == "uploaded"
    })?;
    let digest = a["digest"].as_str()?.strip_prefix("sha256:")?;
    let size = a["size"].as_u64()?;
    if digest.len() != 64
        || !digest.bytes().all(|b| b.is_ascii_hexdigit())
        || !(1..=150_000_000).contains(&size)
    {
        return None;
    }
    Some(Release {
        tag: tag.into(),
        url,
        digest: digest.into(),
        size,
    })
}

fn system(name: &str) -> Command {
    let mut cmd = Command::new(
        PathBuf::from(std::env::var_os("SystemRoot").unwrap_or_else(|| "C:\\Windows".into()))
            .join("System32")
            .join(name),
    );
    #[cfg(windows)]
    {
        use std::os::windows::process::CommandExt;
        cmd.creation_flags(0x08000000);
    }
    cmd
}
fn curl(url: &str, seconds: &str, limit: &str) -> Command {
    let mut cmd = system("curl.exe");
    cmd.args([
        "-q",
        "-fsSL",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--connect-timeout",
        "6",
        "--max-time",
        seconds,
        "--max-filesize",
        limit,
        "-A",
        "DICOMcraft-Ortho",
        url,
    ]);
    cmd
}
fn latest(installed: &str) -> Option<Release> {
    let out = curl(API, "12", "2000000").output().ok()?;
    if !out.status.success() {
        return None;
    }
    release(&serde_json::from_slice(&out.stdout).ok()?, installed)
}

struct Download {
    folder: tempfile::TempDir,
}
impl Download {
    fn path(&self) -> PathBuf {
        self.folder.path().join(installer())
    }
    fn launch(&self) -> bool {
        let mut cmd = if installer() == MSI {
            let mut msiexec = system("msiexec.exe");
            msiexec.arg("/i").arg(self.path());
            msiexec
        } else {
            Command::new(self.path())
        };
        cmd.spawn().is_ok()
    }

    fn valid(&self, r: &Release) -> bool {
        if self.path().metadata().map(|m| m.len()).ok() != Some(r.size) {
            return false;
        }
        let Ok(out) = system("certutil.exe")
            .arg("-hashfile")
            .arg(self.path())
            .arg("SHA256")
            .output()
        else {
            return false;
        };
        out.status.success()
            && String::from_utf8_lossy(&out.stdout)
                .lines()
                .any(|s| s.trim().replace(' ', "").eq_ignore_ascii_case(&r.digest))
    }
    fn fetch(r: &Release) -> Option<Self> {
        let d = Download {
            folder: tempfile::Builder::new()
                .prefix("DICOMcraft-update-")
                .tempdir()
                .ok()?,
        };
        let ok = curl(&r.url, "120", "150000000")
            .arg("-o")
            .arg(d.path())
            .status()
            .ok()?;
        if !ok.success() || !d.valid(r) {
            return None;
        }
        #[cfg(windows)]
        {
            let mut zone = d.path().into_os_string();
            zone.push(":Zone.Identifier");
            std::fs::write(zone, b"[ZoneTransfer]\r\nZoneId=3\r\n").ok()?;
        }
        Some(d)
    }
}

enum Event {
    Checked(Option<Release>),
    Downloaded(Option<Download>),
}
#[derive(Default)]
pub struct Updates {
    next: Option<Instant>,
    pending: Option<mpsc::Receiver<Event>>,
    offer: Option<Release>,
    deferred: String,
    download: Option<Download>,
    failed: bool,
}
impl Updates {
    fn start(&mut self, ctx: &egui::Context, work: impl FnOnce() -> Event + Send + 'static) {
        let ctx = ctx.clone();
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        std::thread::spawn(move || {
            let _ = tx.send(work());
            ctx.request_repaint();
        });
    }
    pub fn show(&mut self, ctx: &egui::Context, busy: bool) {
        if !cfg!(windows) {
            return;
        }
        if let Some(rx) = &self.pending {
            match rx.try_recv() {
                Ok(Event::Checked(r)) => {
                    self.offer = r.filter(|r| r.tag != self.deferred);
                    self.pending = None;
                }
                Ok(Event::Downloaded(d)) => {
                    self.failed = d.is_none();
                    self.download = d;
                    self.pending = None;
                }
                Err(mpsc::TryRecvError::Disconnected) => {
                    self.pending = None;
                    self.failed = true;
                }
                _ => {}
            }
        }
        if self.offer.is_none() && self.pending.is_none() {
            let now = Instant::now();
            if self.next.is_none_or(|t| t <= now) {
                self.next = Some(now + Duration::from_secs(6 * 3600));
                self.start(ctx, || Event::Checked(latest(env!("CARGO_PKG_VERSION"))));
            }
            if let Some(next) = self.next {
                ctx.request_repaint_after(next.saturating_duration_since(now));
            }
        }
        let Some(r) = self.offer.clone() else { return };
        egui::Window::new(tr!("DICOMcraft 업데이트","DICOMcraft update"))
        .anchor(egui::Align2::CENTER_CENTER,egui::Vec2::ZERO).resizable(false).collapsible(false).default_width(385.).show(ctx,|ui|{
            ui.heading(format!("DICOMcraft Ortho   {} → {}",env!("CARGO_PKG_VERSION"),r.tag));
            ui.label(tr!("새 버전으로 자동 업데이트하시겠습니까?","Update to the new version?"));
            ui.hyperlink_to(tr!("GitHub 변경 사항","Release notes"),format!("{BASE}/tag/{}",r.tag));
            ui.separator();
            ui.label(tr!("설치 전 HIP에 작업을 저장하세요. 설치 시 Windows에서 게시자를 확인하세요. 무설치 버전은 아래 링크에서 별도로 받으세요.","Save work to HIP before installing. Check the publisher in Windows. Portable users can download the standalone app below."));
            ui.hyperlink_to(tr!("무설치 실행 파일","Portable download"),format!("{BASE}/download/{}/DICOMcraft-Ortho.exe",r.tag));
            if self.failed {ui.colored_label(egui::Color32::GOLD,tr!("다운로드, 검증 또는 실행에 실패했습니다.","Download, verification or launch failed."));}
            if self.pending.is_some(){ui.spinner();ui.label(tr!("다운로드 및 SHA-256 검증 중","Downloading and checking SHA-256"));return}
            if busy {ui.label(tr!("HIP 작업이 끝나면 설치할 수 있습니다.","Wait for HIP operations to finish."));}
            ui.horizontal(|ui|{
                if let Some(d)=&self.download {
                    if ui.add_enabled(!busy,egui::Button::new(tr!("저장 완료 · 앱 종료 후 설치","Work saved · Close and install"))).clicked(){
                        if d.valid(&r) && d.launch(){
                            self.offer=None;
                            ctx.send_viewport_cmd(egui::ViewportCommand::Close);
                        }else{self.download=None;self.failed=true;}
                    }
                } else if ui.button(tr!("예 · 다운로드","Yes · Download")).clicked(){
                    self.failed=false;
                    let request=r.clone();
                    self.start(ctx,move||Event::Downloaded(Download::fetch(&request)));
                }
                if ui.button(tr!("나중에","Later")).clicked(){
                    self.deferred=r.tag.clone(); self.offer=None; self.download=None; self.failed=false;
                }
            });
        });
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn check_release_policy() {
        let mut v = serde_json::json!({"tag_name":"v1.10.0","draft":false,"prerelease":false,"assets":[{"name":FILE,"state":"uploaded","size":42,"browser_download_url":format!("{BASE}/download/v1.10.0/{FILE}"),"digest":format!("sha256:{}","a".repeat(64))}]});
        assert!(release(&v, "1.9.9").is_some());
        assert!(release(&v, "1.10.0").is_none());
        assert!(release(&v, "1.11.0").is_none());
        assert!(version("v1.2.3-beta").is_none());
        let mut msi = v.clone();
        msi["assets"][0]["name"] = MSI.into();
        msi["assets"][0]["browser_download_url"] = format!("{BASE}/download/v1.10.0/{MSI}").into();
        assert!(release_for(&msi, "1.9.9", MSI).is_some());
        assert!(release_for(&v, "1.9.9", MSI).is_none());
        v["prerelease"] = true.into();
        assert!(release(&v, "1.9.9").is_none());
        v["prerelease"] = false.into();
        v["assets"][0]["browser_download_url"] = "https://example.org/x.exe".into();
        assert!(release(&v, "1.9.9").is_none());
    }
    #[test]
    #[ignore = "Windows integration test with the live GitHub release, never installs"]
    fn verify_live_release() {
        let mut r = latest("0.0.0").unwrap();
        let d = Download::fetch(&r).unwrap();
        r.digest = "0".repeat(64);
        assert!(!d.valid(&r));
    }
}
