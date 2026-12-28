//! The panel's window, the icon in the notification area, shortcuts, links and messages.

use super::app::*;
use super::audio::WM_AUDIO;
use super::bt::WM_BUDS;
use super::gfx::*;
use super::{check, icons, menus, net, updater, view};
use amplura::settings::*;
use amplura::update::{ReleaseInfo, RELEASES_PAGE_URL};
use std::cell::RefCell;
use std::ffi::c_void;
use std::path::PathBuf;
use std::sync::mpsc;
use windows::core::*;
use windows::Win32::Foundation::*;
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::Graphics::Gdi::*;
use windows::Win32::System::DataExchange::COPYDATASTRUCT;
use windows::Win32::System::LibraryLoader::*;
use windows::Win32::System::Registry::*;
use windows::Win32::UI::Controls::Dialogs::*;
use windows::Win32::UI::HiDpi::*;
use windows::Win32::UI::Input::KeyboardAndMouse::*;
use windows::Win32::UI::Input::*;
use windows::Win32::UI::Shell::*;
use windows::Win32::UI::WindowsAndMessaging::*;

const WM_TRAY: u32 = 0x8000 + 3;
const WM_NEWS: u32 = 0x8000 + 4;
pub const CLASS: PCWSTR = w!("AmpluraPanel");
const TICK: usize = 1;
const METERS: usize = 2;
const HUD: usize = 3;
/// Tries again to show the icon.
const ICON: usize = 77;
const SYNC: usize = 4;
const UPDATE_TIMER: usize = 5;
const TELEMETRY_TIMER: usize = 6;
const DAY_MS: u32 = 86_400_000;

/// Answers of threads.
pub enum News {
    Index(Vec<(String, String, String)>),
    Profile(Who, Option<HeadphoneProfile>),
    Check(String),
    UpdateCheck(std::result::Result<Option<ReleaseInfo>, String>),
    UpdateDownloaded(ReleaseInfo, std::result::Result<(PathBuf, PathBuf, String), String>),
}

/// What has to wait until the state is let go of, as Windows calls back in meanwhile.
enum Then {
    Menu(Menu, POINT),
    Close,
    Drag,
    File(Who),
    InstallUpdate(PathBuf, PathBuf, String),
    Quit,
}

struct Ui {
    app: App,
    gfx: Gfx,
    window: HWND,
    surface: Option<Surface>,
    hud: HWND,
    hud_surface: Option<Surface>,
    theme: Theme,
    glass: bool,
    dpi: f32,
    hits: Vec<Hit>,
    mouse: (f32, f32),
    drag: Option<Hit>,
    focus: Option<usize>,
    scroll: f32,
    content: f32,
    height: f32,
    size: (i32, i32),
    /// Where it was dragged to.
    moved: Option<(i32, i32)>,
    visible: bool,
    closed_at: u64,
    icon: HICON,
    icon_look: Option<(bool, Option<u8>, bool)>,
    keys: Vec<String>,
    news: mpsc::Receiver<News>,
    tell: mpsc::Sender<News>,
    then: Vec<Then>,
    /// A menu or a dialog is open, so losing the focus doesn't close the panel.
    modal: bool,
    hovering: bool,
    /// How long the mouse has been still, in twentieths of a second.
    still: u32,
    restarted: u32,
    /// What the icon says, once Windows took it.
    icon_tip: Option<String>,
    /// It didn't yet; a timer tries again.
    icon_waits: bool,
}

thread_local!(static UI: RefCell<Option<Ui>> = const { RefCell::new(None) });

/// Works on the state, then does what had to wait. None while something else is working on it.
fn with<T>(f: impl FnOnce(&mut Ui) -> T) -> Option<T> {
    let (out, then) = UI.with(|u| {
        let mut u = u.try_borrow_mut().ok()?;
        let u = u.as_mut()?;
        let out = f(u);
        Some((out, std::mem::take(&mut u.then)))
    })?;
    then.into_iter().for_each(after);
    Some(out)
}

// MARK: Registry

fn reg(path: PCWSTR, name: PCWSTR) -> Option<u32> {
    let (mut v, mut n) = (0u32, 4u32);
    unsafe { RegGetValueW(HKEY_CURRENT_USER, path, name, RRF_RT_REG_DWORD, None, Some(&mut v as *mut u32 as *mut c_void), Some(&mut n)).is_ok().then_some(v) }
}
fn reg_text(path: &str, name: PCWSTR) -> Option<String> {
    let mut b = [0u16; 1024];
    let mut n = 2048u32;
    let ok = unsafe { RegGetValueW(HKEY_CURRENT_USER, &HSTRING::from(path), name, RRF_RT_REG_SZ, None, Some(b.as_mut_ptr() as *mut c_void), Some(&mut n)).is_ok() };
    ok.then(|| String::from_utf16_lossy(&b[..(n as usize / 2).saturating_sub(1)]))
}
fn set_reg_text(path: &str, name: PCWSTR, v: &str) {
    let v: Vec<u16> = v.encode_utf16().chain([0]).collect();
    unsafe { RegSetKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(path), name, REG_SZ.0, Some(v.as_ptr() as *const c_void), v.len() as u32 * 2).ok().ok() };
}
const RUN: &str = "Software\\Microsoft\\Windows\\CurrentVersion\\Run";

fn exe() -> String {
    std::env::current_exe().map(|p| p.to_string_lossy().into_owned()).unwrap_or_default()
}
pub fn starts_up() -> bool {
    reg_text(RUN, w!("Amplura")).is_some_and(|v| v.contains(&exe()))
}
/// So that `amplura://` links open this app.
fn register_links() {
    let command = format!("\"{}\" \"%1\"", exe());
    if reg_text("Software\\Classes\\amplura\\shell\\open\\command", PCWSTR::null()).as_ref() != Some(&command) {
        set_reg_text("Software\\Classes\\amplura", PCWSTR::null(), "URL:Amplura");
        set_reg_text("Software\\Classes\\amplura", w!("URL Protocol"), "");
        set_reg_text("Software\\Classes\\amplura\\shell\\open\\command", PCWSTR::null(), &command);
    }
}

fn look() -> (Theme, bool) {
    let personal = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize");
    let dark = reg(personal, w!("AppsUseLightTheme")).unwrap_or(1) == 0 || std::env::var_os("AMPLURA_DARK").is_some();
    let glass = reg(personal, w!("EnableTransparency")).unwrap_or(0) == 1;
    // Windows writes it as ABGR.
    let accent = reg(w!("Software\\Microsoft\\Windows\\DWM"), w!("AccentColor")).map_or(0x0A7CFF, |c| (c & 0xFF) << 16 | c & 0xFF00 | (c >> 16) & 0xFF);
    (Theme::new(dark, accent, false), glass)
}
/// The taskbar has its own light or dark.
fn dark_taskbar() -> bool {
    reg(w!("Software\\Microsoft\\Windows\\CurrentVersion\\Themes\\Personalize"), w!("SystemUsesLightTheme")).unwrap_or(0) == 0
}

pub fn keys_text(s: &Shortcut) -> String {
    let mut t = String::new();
    for (bit, n) in [(8, "Win+"), (2, "Ctrl+"), (1, "Alt+"), (4, "Shift+")] {
        if s.mods & bit != 0 {
            t += n;
        }
    }
    let mut b = [0u16; 40];
    let extended = matches!(s.key, 0x21..=0x28 | 0x2D | 0x2E);
    let n = unsafe { GetKeyNameTextW(((MapVirtualKeyW(s.key, MAPVK_VK_TO_VSC) << 16) | if extended { 1 << 24 } else { 0 }) as i32, &mut b) };
    if n > 0 { t + &String::from_utf16_lossy(&b[..n as usize]) } else { format!("{t}{:02X}", s.key) }
}

// MARK: The panel

impl Ui {
    fn px(&self, v: f32) -> i32 {
        (v * self.dpi / 96.0).round() as i32
    }
    fn draw(&self) {
        if self.visible {
            unsafe { _ = InvalidateRect(Some(self.window), None, false) };
        }
    }

    fn open(&mut self) {
        if self.visible {
            return unsafe { _ = SetForegroundWindow(self.window) };
        }
        self.app.sync();
        if self.app.demo {
            self.moved = Some((20, 20));
        } else {
            self.app.buds.scan();
            self.moved = None;
        }
        (self.scroll, self.focus, self.visible) = (0.0, None, true);
        self.mouse = (-1.0, -1.0);
        self.dress();
        self.place();
        unsafe {
            _ = ShowWindow(self.window, SW_SHOW);
            _ = SetForegroundWindow(self.window);
            SetTimer(Some(self.window), METERS, 50, None);
        }
        self.draw();
    }

    /// Away to the icon by the clock, and back from there as it was.
    fn minimize(&mut self) {
        let was = (self.app.page.clone(), self.app.pinned);
        self.close();
        (self.app.page, self.app.pinned) = was;
        if !self.app.settings.told {
            self.app.settings.told = true;
            self.app.touch();
            self.app.balloon = Some(("Amplura is still running".into(), "Click its icon by the clock to get the panel back. It may be behind the ^ arrow. Opening Amplura again works too.".into()));
        }
        self.done();
    }

    fn close(&mut self) {
        if !self.visible {
            return;
        }
        unsafe {
            KillTimer(Some(self.window), METERS).ok();
            _ = ShowWindow(self.window, SW_HIDE);
        }
        (self.visible, self.closed_at, self.drag) = (false, now(), None);
        (self.app.page, self.app.typing, self.app.pinned) = (Page::Main, None, false);
        self.app.act(Act::ShowBands(None));
        if self.app.learning.take().is_some() {
            self.app.shortcuts_changed = true;
        }
        // Gives the graphics memory back, and what was only needed to draw.
        self.surface = None;
        self.hits = vec![];
        self.app.profiles = vec![];
    }

    /// The window's colours, corners and the blur behind it.
    fn dress(&mut self) {
        let (theme, glass) = look();
        let set = |w: HWND, what: i32, v: i32| unsafe { DwmSetWindowAttribute(w, DWMWINDOWATTRIBUTE(what), &v as *const i32 as *const c_void, 4).is_ok() };
        for w in [self.window, self.hud] {
            set(w, 20, theme.dark as i32);
            set(w, 33, 2); // round corners
        }
        // Only Windows 11 since 22H2 has it; the rest gets a plain background.
        // Dark is black, with nothing shining through.
        self.glass = glass && !theme.dark && set(self.window, 38, 3);
        if !self.glass {
            set(self.window, 38, 1);
        }
        let m = if self.glass { -1 } else { 0 };
        let margins = windows::Win32::UI::Controls::MARGINS { cxLeftWidth: m, cxRightWidth: m, cyTopHeight: m, cyBottomHeight: m };
        unsafe { DwmExtendFrameIntoClientArea(self.window, &margins).ok() };
        self.theme = theme;
        if self.glass {
            self.theme.back.a = 0.8;
        }
    }

    /// Next to the icon, inside the screen.
    fn place(&mut self) {
        unsafe {
            let id = NOTIFYICONIDENTIFIER { cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32, hWnd: self.window, uID: 1, ..Default::default() };
            let tray = Shell_NotifyIconGetRect(&id).ok();
            let mut m = MONITORINFO { cbSize: size_of::<MONITORINFO>() as u32, ..Default::default() };
            let at = match (self.moved, tray) {
                (Some(p), _) => POINT { x: p.0, y: p.1 },
                (_, Some(r)) => POINT { x: (r.left + r.right) / 2, y: (r.top + r.bottom) / 2 },
                _ => POINT { x: GetSystemMetrics(SM_CXSCREEN) - 1, y: GetSystemMetrics(SM_CYSCREEN) - 1 },
            };
            let monitor = MonitorFromPoint(at, MONITOR_DEFAULTTONEAREST);
            _ = GetMonitorInfoW(monitor, &mut m);
            let (mut dx, mut dy) = (96, 96);
            GetDpiForMonitor(monitor, MDT_EFFECTIVE_DPI, &mut dx, &mut dy).ok();
            self.dpi = dx as f32;
            let (a, gap) = (m.rcWork, self.px(10.0));
            let w = self.px(view::width(&self.app));
            self.height = self.content.min((a.bottom - a.top - 2 * gap) as f32 * 96.0 / self.dpi);
            let h = self.px(self.height);
            let (x, y) = match self.moved {
                Some(p) => p,
                None => (at.x - w / 2, if at.y > (a.top + a.bottom) / 2 { a.bottom - gap - h } else { a.top + gap }),
            };
            let x = x.clamp(a.left + gap, (a.right - gap - w).max(a.left + gap));
            let y = y.clamp(a.top + gap, (a.bottom - gap - h).max(a.top + gap));
            SetWindowPos(self.window, Some(HWND_TOPMOST), x, y, w, h, SWP_NOACTIVATE | SWP_NOCOPYBITS).ok();
            if self.size != (w, h) {
                self.size = (w, h);
                if let Some(s) = &self.surface {
                    s.resize((w as u32, h as u32), self.dpi);
                }
            }
        }
        self.scroll = self.scroll.clamp(0.0, (self.content - self.height).max(0.0));
    }

    fn paint(&mut self) {
        for _ in 0..3 {
            if self.surface.is_none() {
                self.surface = Surface::new(&self.gfx, self.window, (self.size.0 as u32, self.size.1 as u32), self.dpi).ok();
            }
            let Some(s) = &mut self.surface else { return };
            s.begin(self.theme.back);
            let mut p = Painter { g: &self.gfx, s, t: &self.theme, hits: std::mem::take(&mut self.hits), mouse: self.mouse, focus: self.focus, scroll: 0.0 };
            p.hits.clear();
            p.shift(self.scroll);
            let tall = view::draw(&mut p, &self.app);
            if self.still >= 12 && self.drag.is_none() {
                p.tip(self.size.0 as f32 * 96.0 / self.dpi, self.scroll + self.height);
            }
            p.shift(0.0);
            self.hits = p.hits;
            if !self.glass {
                let (w, h) = (self.size.0 as f32 * 96.0 / self.dpi, self.height);
                let p = Painter { g: &self.gfx, s: self.surface.as_mut().unwrap(), t: &self.theme, hits: vec![], mouse: (0.0, 0.0), focus: None, scroll: 0.0 };
                p.outline(rect(0.0, 0.0, w, h), 7.0, self.theme.line, 1.0);
            }
            if !self.surface.as_ref().unwrap().end() {
                self.surface = None;
                continue;
            }
            let wide = self.px(view::width(&self.app));
            if (tall - self.content).abs() < 0.5 && wide == self.size.0 {
                return;
            }
            self.content = tall;
            self.place();
        }
    }

    fn hit_at(&self, p: (f32, f32)) -> Option<usize> {
        let p = (p.0, p.1 + self.scroll);
        self.hits.iter().rposition(|h| h.area.has(p))
    }

    fn slide_to(&mut self, h: &Hit, p: (f32, f32)) {
        let v = if h.track.w > 0.0 { (p.0 - h.track.x) / h.track.w } else { 1.0 - (p.1 + self.scroll - h.track.y) / h.track.h.max(1.0) };
        if let Some(s) = &h.slide {
            self.app.slide(s, v.clamp(0.0, 1.0));
        }
        self.done();
    }

    fn act(&mut self, act: Act, at: Option<Rect>) {
        match act {
            Act::Menu(m) => {
                let r = at.unwrap_or_default();
                let mut p = POINT { x: self.px(r.x), y: self.px(r.y + r.h - self.scroll) + 4 };
                unsafe { _ = ClientToScreen(self.window, &mut p) };
                self.then.push(Then::Menu(m, p));
            }
            Act::Quit => self.then.push(Then::Quit),
            Act::Minimize => return self.minimize(),
            Act::ProfileFile(w) => self.then.push(Then::File(w)),
            Act::Startup => {
                if starts_up() {
                    unsafe { RegDeleteKeyValueW(HKEY_CURRENT_USER, &HSTRING::from(RUN), w!("Amplura")).ok().ok() };
                } else {
                    set_reg_text(RUN, w!("Amplura"), &format!("\"{}\" --startup", exe()));
                }
            }
            Act::Open("check") => {
                self.app.say("Checking\u{2026}");
                let (tell, target, spare) = (self.tell.clone(), self.app.target(), self.app.spare.clone());
                std::thread::spawn(move || {
                    tell.send(News::Check(check::run(spare.as_deref()).1)).ok();
                    target.post(WM_NEWS, 0, 0);
                });
            }
            Act::Open("releases") => {
                let url = HSTRING::from(RELEASES_PAGE_URL);
                unsafe { ShellExecuteW(None, w!("open"), &url, None, None, SW_SHOWNORMAL) };
            }
            Act::Open(what) => {
                let what = if what == "folder" { HSTRING::from(folder().as_os_str()) } else { HSTRING::from(what) };
                unsafe { ShellExecuteW(None, w!("open"), &what, None, None, SW_SHOWNORMAL) };
            }
            Act::CheckUpdate => self.start_update_check(true),
            Act::DownloadUpdate => {
                if let updater::UpdateState::Available(info) = self.app.update_state.clone() {
                    self.start_update_download(info);
                }
            }
            Act::InstallUpdate => {
                if let updater::UpdateState::Ready { exe_path, helper_path, sha256, .. } = self.app.update_state.clone() {
                    self.then.push(Then::InstallUpdate(exe_path, helper_path, sha256));
                }
            }
            Act::SkipUpdate => {
                if let updater::UpdateState::Available(info) = &self.app.update_state {
                    self.app.settings.skipped_version = Some(info.tag.clone());
                    self.app.update_state = updater::UpdateState::UpToDate;
                    self.app.touch();
                    self.app.say("Skipped this version");
                }
            }
            Act::ToggleTelemetry => {
                self.app.settings.telemetry = !self.app.settings.telemetry;
                if self.app.settings.telemetry {
                    if self.app.settings.install_id.is_none() {
                        self.app.settings.install_id = Some(updater::generate_install_id());
                    }
                    unsafe { SetTimer(Some(self.window), TELEMETRY_TIMER, 5_000, None) };
                } else {
                    // Wipe the anonymous ID immediately when telemetry is turned off.
                    self.app.settings.install_id = None;
                    unsafe { KillTimer(Some(self.window), TELEMETRY_TIMER).ok() };
                }
                self.app.touch();
            }
            Act::Profile(w, i) => {
                let Some((name, _, path)) = self.app.profiles.get(i).cloned() else { return };
                let (tell, target) = (self.tell.clone(), self.app.target());
                std::thread::spawn(move || {
                    let file = path.rsplit('/').next().unwrap_or(&path);
                    let text = net::get(&format!("/jaakkopasanen/AutoEq/master/results/{path}/{file}%20ParametricEQ.txt"));
                    tell.send(News::Profile(w, text.and_then(|t| HeadphoneProfile::parse(&name, &t)))).ok();
                    target.post(WM_NEWS, 0, 0);
                });
            }
            act => {
                let page = matches!(act, Act::Page(_) | Act::Big);
                if let Act::Page(Page::Headphones(_)) = &act {
                    self.load_index();
                }
                let headphones = matches!(act, Act::Page(Page::Headphones(_)));
                self.app.act(act);
                if headphones {
                    self.app.typing = Some((Field::Search, String::new()));
                }
                if page {
                    (self.scroll, self.focus) = (0.0, None);
                    if self.app.page != Page::Main {
                        self.open();
                    }
                }
            }
        }
        self.done();
    }

    fn load_index(&mut self) {
        if !self.app.profiles.is_empty() || self.app.finding {
            return;
        }
        self.app.finding = true;
        let (tell, target) = (self.tell.clone(), self.app.target());
        std::thread::spawn(move || {
            let text = net::get("/jaakkopasanen/AutoEq/master/results/INDEX.md").unwrap_or_default();
            tell.send(News::Index(parse_autoeq_index(&text))).ok();
            target.post(WM_NEWS, 0, 0);
        });
    }

    fn start_update_check(&mut self, manual: bool) {
        if self.app.demo || matches!(self.app.update_state, updater::UpdateState::Checking | updater::UpdateState::Downloading(_)) {
            return;
        }
        if manual {
            self.app.settings.skipped_version = None;
            self.app.touch();
        }
        self.app.update_state = updater::UpdateState::Checking;
        let (tell, target) = (self.tell.clone(), self.app.target());
        std::thread::spawn(move || {
            tell.send(News::UpdateCheck(updater::check_latest())).ok();
            target.post(WM_NEWS, 0, 0);
        });
    }

    fn start_update_download(&mut self, info: ReleaseInfo) {
        self.app.update_state = updater::UpdateState::Downloading(info.clone());
        let (tell, target) = (self.tell.clone(), self.app.target());
        std::thread::spawn(move || {
            let res = updater::download_and_verify(&info);
            tell.send(News::UpdateDownloaded(info, res)).ok();
            target.post(WM_NEWS, 0, 0);
        });
    }

    fn send_telemetry_if_opted_in(&self) {
        if self.app.demo || !self.app.settings.telemetry {
            return;
        }
        let Some(id) = self.app.settings.install_id.clone() else { return };
        let build = build_number();
        std::thread::spawn(move || {
            let _ = updater::send_telemetry(&id, build);
        });
    }

    fn read_news(&mut self) {
        while let Ok(n) = self.news.try_recv() {
            match n {
                News::Index(l) => (self.app.profiles, self.app.finding) = (l, false),
                News::Profile(_, None) => self.app.say("That correction couldn\u{2019}t be loaded"),
                News::Profile(w, p) => {
                    self.app.edit(&w, |s| s.headphones = p);
                    self.app.act(Act::Page(Page::Main));
                    self.app.open = Some(w);
                }
                News::Check(t) => self.app.say(t),
                News::UpdateCheck(Ok(None)) => self.app.update_state = updater::UpdateState::UpToDate,
                News::UpdateCheck(Ok(Some(info))) => {
                    if self.app.settings.skipped_version.as_deref() == Some(info.tag.as_str()) {
                        self.app.update_state = updater::UpdateState::UpToDate;
                    } else if self.app.settings.update_auto_download {
                        self.start_update_download(info);
                    } else {
                        if self.app.settings.messages {
                            self.app.balloon = Some((
                                format!("Amplura {} available", info.tag),
                                "Open Settings \u{203A} Advanced to review, download and install it.".into(),
                            ));
                        }
                        self.app.update_state = updater::UpdateState::Available(info);
                    }
                }
                News::UpdateCheck(Err(e)) => self.app.update_state = updater::UpdateState::Error(e),
                News::UpdateDownloaded(info, Ok((exe_path, helper_path, sha256))) => {
                    if self.app.settings.messages {
                        self.app.balloon = Some((
                            format!("Amplura {} ready to install", info.tag),
                            "Verified with SHA-256. Open Settings \u{203A} Advanced and click Install & Restart.".into(),
                        ));
                    }
                    self.app.update_state = updater::UpdateState::Ready { info, exe_path, helper_path, sha256 };
                }
                News::UpdateDownloaded(_, Err(e)) => {
                    self.app.say("Update download failed");
                    self.app.update_state = updater::UpdateState::Error(e);
                }
            }
        }
        self.done();
    }

    /// After anything happened: messages, the icon, shortcuts, the next tick, and drawing.
    fn done(&mut self) {
        if let Some(m) = self.app.message.take() {
            if self.app.settings.messages {
                self.show_hud(&m);
            }
        }
        if let Some((title, text)) = self.app.balloon.take() {
            self.notify(&title, &text);
        }
        if std::mem::take(&mut self.app.shortcuts_changed) {
            self.register_keys();
        }
        self.show_icon(false);
        unsafe {
            match self.app.wait() {
                Some(ms) => _ = SetTimer(Some(self.window), TICK, ms as u32, None),
                None => _ = KillTimer(Some(self.window), TICK),
            }
        }
        self.draw();
    }

    // MARK: Keys

    fn register_keys(&mut self) {
        unsafe {
            for i in 0..self.keys.len() {
                UnregisterHotKey(Some(self.window), i as i32 + 1).ok();
            }
            self.keys.clear();
            self.app.taken.clear();
            // While new keys are pressed, the old ones shouldn't do anything.
            if self.app.learning.is_some() || self.app.demo {
                return;
            }
            for (id, s) in &self.app.settings.shortcuts {
                self.keys.push(id.clone());
                if RegisterHotKey(Some(self.window), self.keys.len() as i32, HOT_KEY_MODIFIERS(s.mods) | MOD_NOREPEAT, s.key).is_err() {
                    self.app.taken.push(id.clone());
                }
            }
        }
    }

    fn key(&mut self, key: VIRTUAL_KEY) -> bool {
        let down = |k: VIRTUAL_KEY| unsafe { GetKeyState(k.0 as i32) < 0 };
        if let Some(id) = self.app.learning.clone() {
            if [VK_SHIFT, VK_CONTROL, VK_MENU, VK_LWIN, VK_RWIN].contains(&key) {
                return true;
            }
            let mods = down(VK_MENU) as u32 | (down(VK_CONTROL) as u32) << 1 | (down(VK_SHIFT) as u32) << 2 | ((down(VK_LWIN) || down(VK_RWIN)) as u32) << 3;
            if mods == 0 && key == VK_BACK {
                self.app.settings.shortcuts.remove(&id);
            } else if key != VK_ESCAPE {
                // A letter alone would be gone from every other app.
                if mods & !4 == 0 && !(VK_F1.0..=VK_F24.0).contains(&key.0) {
                    self.app.say("Add Ctrl, Alt or Win");
                    self.done();
                    return true;
                }
                let new = Shortcut { mods, key: key.0 as u32 };
                if let Some((other, _)) = self.app.settings.shortcuts.iter().find(|(i, s)| **s == new && **i != id) {
                    let what = App::SHORTCUTS.iter().find(|s| s.0 == other).map_or(other.trim_start_matches("config:"), |s| s.1).to_string();
                    self.app.say(format!("Already used for \u{201C}{what}\u{201D}"));
                    self.done();
                    return true;
                }
                self.app.settings.shortcuts.insert(id, new);
            }
            self.app.learning = None;
            self.app.shortcuts_changed = true;
            self.app.touch();
            self.done();
            return true;
        }
        if self.app.typing.is_some() && [VK_LEFT, VK_RIGHT, VK_SPACE].contains(&key) {
            return false;
        }
        let n = self.hits.len();
        match key {
            VK_ESCAPE => {
                if self.app.typing.as_ref().is_some_and(|t| t.0 != Field::Search) {
                    self.app.typing = None;
                } else if self.app.page != Page::Main {
                    self.act(Act::Page(Page::Main), None);
                } else {
                    self.then.push(Then::Close);
                }
            }
            VK_TAB if n > 0 => {
                let i = match (self.focus, down(VK_SHIFT)) {
                    (None, false) => 0,
                    (None, true) => n - 1,
                    (Some(i), false) => (i + 1) % n,
                    (Some(i), true) => (i + n - 1) % n,
                };
                self.focus = Some(i);
                if let Some(h) = self.hits.get(i) {
                    let (top, bottom) = (h.area.y - 20.0, h.area.y + h.area.h + 20.0);
                    self.scroll = self.scroll.min(top).max(bottom - self.height).clamp(0.0, (self.content - self.height).max(0.0));
                }
            }
            VK_RETURN if self.app.typing.is_some() => self.act(Act::Typed, None),
            VK_RETURN | VK_SPACE => {
                if let Some((a, r)) = self.focus.and_then(|i| self.hits.get(i)).and_then(|h| Some((h.act.clone()?, h.area))) {
                    self.act(a, Some(r));
                }
            }
            VK_LEFT | VK_DOWN | VK_RIGHT | VK_UP => {
                let Some(h) = self.focus.and_then(|i| self.hits.get(i)).cloned() else { return false };
                let Some(s) = &h.slide else { return false };
                let step = if key == VK_LEFT || key == VK_DOWN { -0.05 } else { 0.05 };
                self.app.slide(s, (h.value + step).clamp(0.0, 1.0));
                self.done();
            }
            _ => return false,
        }
        self.draw();
        true
    }

    fn char(&mut self, c: u32) {
        let Some((_, t)) = &mut self.app.typing else { return };
        match c {
            8 => drop(t.pop()),
            22 => t.extend(clipboard().chars().filter(|c| !c.is_control()).take(60)),
            _ => {
                if let Some(c) = char::from_u32(c).filter(|c| !c.is_control() && t.chars().count() < 60) {
                    t.push(c);
                }
            }
        }
        self.scroll = self.scroll.min((self.content - self.height).max(0.0));
        self.draw();
    }

    // MARK: The icon

    fn tray(&self, f: impl FnOnce(&mut NOTIFYICONDATAW), what: NOTIFY_ICON_MESSAGE) -> bool {
        let mut n = NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: self.window, uID: 1, ..Default::default() };
        f(&mut n);
        unsafe { Shell_NotifyIconW(what, &n).as_bool() }
    }

    fn show_icon(&mut self, new: bool) {
        let battery = self.app.buds.state().and_then(|s| s.lowest());
        let look = (dark_taskbar(), battery, self.app.volume().1);
        let mut tip = self.app.playing_on().map_or("No output".into(), |o| format!("{}  {:.0}%", self.app.title(&o), self.app.volume().0 * 100.0));
        if let (Some(b), Some(p)) = (battery, &self.app.buds.current) {
            tip += &format!("\n{}: {b}% battery", p.name);
        }
        // Every call waits for the taskbar, so only when there's something to say.
        if !new && (self.icon_waits || self.icon_look == Some(look) && self.icon_tip.as_ref() == Some(&tip)) {
            return;
        }
        if self.icon_look != Some(look) || new {
            let size = unsafe { GetSystemMetricsForDpi(SM_CXSMICON, GetDpiForWindow(self.window).max(96)) };
            let Some(icon) = icons::tray(size, look.0, look.1, look.2) else { return };
            let old = std::mem::replace(&mut self.icon, icon);
            unsafe { DestroyIcon(old).ok() };
            self.icon_look = Some(look);
        }
        let fill = |n: &mut NOTIFYICONDATAW| {
            n.uFlags = NIF_ICON | NIF_MESSAGE | NIF_TIP | NIF_SHOWTIP;
            n.uCallbackMessage = WM_TRAY;
            n.hIcon = self.icon;
            copy(&tip, &mut n.szTip);
        };
        // Windows turns icons away while the taskbar is busy, such as right after signing in, and sometimes
        // says so about one that it did add.
        let mut there = !new && self.tray(fill, NIM_MODIFY);
        if !there {
            there = self.tray(fill, NIM_ADD) || self.tray(fill, NIM_MODIFY);
            self.tray(|n| n.Anonymous.uVersion = NOTIFYICON_VERSION_4, NIM_SETVERSION);
        }
        self.icon_waits = !there;
        self.icon_tip = there.then_some(tip);
        unsafe {
            if there {
                KillTimer(Some(self.window), ICON).ok();
            } else {
                SetTimer(Some(self.window), ICON, 2000, None);
            }
        }
    }

    fn notify(&self, title: &str, text: &str) {
        self.tray(
            |n| {
                n.uFlags = NIF_INFO;
                n.dwInfoFlags = NIIF_USER | NIIF_LARGE_ICON;
                copy(title, &mut n.szInfoTitle);
                copy(text, &mut n.szInfo);
            },
            NIM_MODIFY,
        );
    }

    fn icon_rect(&self) -> Option<RECT> {
        let id = NOTIFYICONIDENTIFIER { cbSize: size_of::<NOTIFYICONIDENTIFIER>() as u32, hWnd: self.window, uID: 1, ..Default::default() };
        unsafe { Shell_NotifyIconGetRect(&id).ok() }
    }

    /// Hears the wheel only while the mouse is over the icon, so nothing runs the rest of the time.
    fn hear_wheel(&mut self, on: bool) {
        if self.hovering == on {
            return;
        }
        self.hovering = on;
        let d = RAWINPUTDEVICE {
            usUsagePage: 1,
            usUsage: 2,
            dwFlags: if on { RIDEV_INPUTSINK } else { RIDEV_REMOVE },
            hwndTarget: if on { self.window } else { HWND::default() },
        };
        unsafe { RegisterRawInputDevices(&[d], size_of::<RAWINPUTDEVICE>() as u32).ok() };
    }

    fn raw_input(&mut self, l: LPARAM) {
        let mut p = POINT::default();
        unsafe { GetCursorPos(&mut p).ok() };
        let over = self.icon_rect().is_some_and(|r| p.x >= r.left && p.x < r.right && p.y >= r.top && p.y < r.bottom);
        if !over {
            return self.hear_wheel(false);
        }
        let mut data = RAWINPUT::default();
        let mut n = size_of::<RAWINPUT>() as u32;
        let got = unsafe { GetRawInputData(HRAWINPUT(l.0 as *mut c_void), RID_INPUT, Some(&mut data as *mut _ as *mut c_void), &mut n, size_of::<RAWINPUTHEADER>() as u32) };
        if got == u32::MAX || data.header.dwType != RIM_TYPEMOUSE.0 {
            return;
        }
        let m = unsafe { data.data.mouse.Anonymous.Anonymous };
        if m.usButtonFlags as u32 & RI_MOUSE_WHEEL != 0 {
            let v = (self.app.volume().0 + m.usButtonData as i16 as f32 / 120.0 * 0.02).clamp(0.0, 1.0);
            self.app.set_volume(v);
            self.app.say(format!("{:.0}%", v * 100.0));
            self.done();
        }
    }

    // MARK: Messages

    fn show_hud(&mut self, text: &str) {
        unsafe {
            let dpi = GetDpiForSystem() as f32;
            let k = dpi / 96.0;
            let w = self.gfx.width(text, Font::Head).min(500.0) + 48.0;
            let size = ((w * k) as i32, (42.0 * k) as i32);
            let mut a = RECT::default();
            SystemParametersInfoW(SPI_GETWORKAREA, 0, Some(&mut a as *mut _ as *mut c_void), SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0)).ok();
            let (x, y) = ((a.left + a.right - size.0) / 2, a.bottom - size.1 - (60.0 * k) as i32);
            SetWindowPos(self.hud, Some(HWND_TOPMOST), x, y, size.0, size.1, SWP_NOACTIVATE | SWP_SHOWWINDOW).ok();
            let Ok(mut s) = Surface::new(&self.gfx, self.hud, (size.0 as u32, size.1 as u32), dpi) else { return };
            s.begin(Theme::new(self.theme.dark, 0, false).back);
            let p = Painter { g: &self.gfx, s: &mut s, t: &self.theme, hits: vec![], mouse: (-1.0, -1.0), focus: None, scroll: 0.0 };
            p.outline(rect(0.0, 0.0, w, 42.0), 7.0, self.theme.line, 1.0);
            p.text(text, rect(20.0, 0.0, w - 40.0, 42.0), Font::Head, self.theme.text, Align::Mid);
            s.end();
            self.hud_surface = Some(s);
            SetTimer(Some(self.window), HUD, 1500, None);
        }
    }
}

fn copy<const N: usize>(s: &str, to: &mut [u16; N]) {
    let v: Vec<u16> = s.encode_utf16().take(N - 1).collect();
    to[..v.len()].copy_from_slice(&v);
}

fn clipboard() -> String {
    use windows::Win32::System::{DataExchange::*, Memory::*};
    unsafe {
        if OpenClipboard(None).is_err() {
            return String::new();
        }
        let text = GetClipboardData(13).ok().map(|h| {
            let g = HGLOBAL(h.0);
            let p = PCWSTR(GlobalLock(g) as *const u16);
            let s = if p.is_null() { String::new() } else { p.to_string().unwrap_or_default() };
            GlobalUnlock(g).ok();
            s
        });
        CloseClipboard().ok();
        text.unwrap_or_default()
    }
}

// MARK: What waits for the state

fn after(t: Then) {
    match t {
        Then::Menu(m, at) => {
            let Some((window, list)) = with(|u| {
                u.modal = true;
                (u.window, menus::items(&u.app, &m))
            }) else { return };
            let act = pick(window, list, at);
            with(|u| {
                u.modal = false;
                if let Some(a) = act {
                    u.act(a, None);
                }
                // Something else was clicked to end the menu.
                if u.visible && !u.app.pinned && unsafe { GetForegroundWindow() } != u.window {
                    u.close();
                }
            });
        }
        Then::Close => drop(with(|u| u.close())),
        Then::Drag => {
            let Some(w) = with(|u| u.window) else { return };
            unsafe {
                ReleaseCapture().ok();
                SendMessageW(w, WM_NCLBUTTONDOWN, Some(WPARAM(HTCAPTION as usize)), Some(LPARAM(0)));
                let mut r = RECT::default();
                GetWindowRect(w, &mut r).ok();
                with(|u| u.moved = Some((r.left, r.top)));
            }
        }
        Then::File(who) => {
            let Some(w) = with(|u| {
                u.modal = true;
                u.window
            }) else { return };
            let mut file = [0u16; 1024];
            let mut o = OPENFILENAMEW {
                lStructSize: size_of::<OPENFILENAMEW>() as u32,
                hwndOwner: w,
                lpstrFilter: w!("Parametric equalizer (*.txt)\0*.txt\0\0"),
                lpstrFile: PWSTR(file.as_mut_ptr()),
                nMaxFile: 1024,
                Flags: OFN_FILEMUSTEXIST | OFN_HIDEREADONLY | OFN_NOCHANGEDIR,
                ..Default::default()
            };
            let ok = unsafe { GetOpenFileNameW(&mut o).as_bool() };
            with(|u| {
                u.modal = false;
                if ok {
                    let n = file.iter().position(|c| *c == 0).unwrap_or(0);
                    let path = std::path::PathBuf::from(String::from_utf16_lossy(&file[..n]));
                    let name = path.file_stem().map(|s| s.to_string_lossy().replace(" ParametricEQ", "")).unwrap_or_default();
                    // These files are a few hundred bytes; anything huge isn't one.
                    let small = std::fs::metadata(&path).is_ok_and(|m| m.len() < 100_000);
                    let p = small.then(|| std::fs::read(&path).ok()).flatten().and_then(|b| HeadphoneProfile::parse(&name, &String::from_utf8_lossy(&b)));
                    if p.is_none() {
                        u.app.say("There\u{2019}s no parametric equalizer in that file");
                    } else {
                        u.tell.send(News::Profile(who, p)).ok();
                    }
                    u.read_news();
                }
            });
        }
        Then::InstallUpdate(staged_exe, helper_exe, sha256) => {
            let Some(w) = with(|u| u.window) else { return };
            let Ok(target_exe) = std::env::current_exe() else { return };
            // Verify the staged binary before tearing down audio routing or the tray icon.
            let precheck = std::fs::read(&staged_exe)
                .map_err(|e| format!("Couldn\u{2019}t read staged update: {e}"))
                .and_then(|b| {
                    if amplura::update::verify_sha256(&b, &sha256) {
                        Ok(())
                    } else {
                        Err("Staged update failed SHA-256 verification".into())
                    }
                });
            if let Err(e) = precheck {
                with(|u| {
                    u.app.update_state = updater::UpdateState::Error(e);
                    u.done();
                });
                return;
            }
            // Safely release any audio routing before handing off to the helper exe.
            with(|u| {
                u.app.finish(false);
                u.tray(|_| {}, NIM_DELETE);
            });
            match updater::spawn_helper(&target_exe, &staged_exe, &helper_exe, &sha256) {
                Ok(()) => unsafe { DestroyWindow(w).ok(); },
                Err(e) => {
                    with(|u| {
                        u.app.update_state = updater::UpdateState::Error(e);
                        u.show_icon(true);
                        u.done();
                    });
                }
            }
        }
        Then::Quit => {
            let Some((w, left)) = with(|u| {
                u.modal = true;
                (u.window, u.app.left_behind())
            }) else { return };
            let mut clear = false;
            if !left.is_empty() {
                let text = format!(
                    "Windows still sends {} to the spare output, as Amplura did for their effects, and can only change that for all apps at once while they aren\u{2019}t running.\n\nReset the output of every app? If not, they may be silent until you open Amplura again.",
                    left.join(", ")
                );
                let r = unsafe { MessageBoxW(Some(w), &HSTRING::from(text), w!("Quit Amplura"), MB_YESNOCANCEL | MB_ICONQUESTION) };
                if r == IDCANCEL {
                    with(|u| u.modal = false);
                    return;
                }
                clear = r == IDYES;
            }
            with(|u| {
                u.app.finish(clear);
                u.tray(|_| {}, NIM_DELETE);
            });
            unsafe { DestroyWindow(w).ok() };
        }
    }
}

fn pick(window: HWND, list: Vec<menus::Item>, at: POINT) -> Option<Act> {
    unsafe fn build(list: Vec<menus::Item>, acts: &mut Vec<Act>) -> Option<HMENU> {
        let m = CreatePopupMenu().ok()?;
        for i in list {
            // Windows underlines the letter after an &.
            let title = HSTRING::from(i.title.replace('&', "&&"));
            if !i.sub.is_empty() {
                let s = build(i.sub, acts)?;
                AppendMenuW(m, MF_POPUP, s.0 as usize, &title).ok()?;
            } else if let Some(a) = i.act {
                acts.push(a);
                AppendMenuW(m, if i.on { MF_CHECKED } else { MF_STRING }, acts.len(), &title).ok()?;
            } else if i.title.is_empty() {
                AppendMenuW(m, MF_SEPARATOR, 0, None).ok()?;
            } else {
                AppendMenuW(m, MF_GRAYED, 0, &title).ok()?;
            }
        }
        Some(m)
    }
    unsafe {
        let mut acts = vec![];
        let m = build(list, &mut acts)?;
        _ = SetForegroundWindow(window); // or the menu wouldn't go away when something else is clicked
        let id = TrackPopupMenu(m, TPM_RETURNCMD | TPM_RIGHTBUTTON, at.x, at.y, None, window, None).0;
        DestroyMenu(m).ok();
        (id > 0).then(|| acts.swap_remove(id as usize - 1))
    }
}

/// Dark menus where apps are dark. By number, as Windows has no name for it.
fn dark_menus() {
    unsafe {
        let Ok(l) = LoadLibraryExW(w!("uxtheme.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32) else { return };
        // Only from Windows 10 1903 on does this number mean this.
        if build_number() >= 18362 {
            if let Some(f) = GetProcAddress(l, PCSTR(135 as *const u8)) {
                let f: unsafe extern "system" fn(i32) -> i32 = std::mem::transmute(f);
                f(1);
            }
        }
    }
}
pub fn build_number() -> u32 {
    let mut b = [0u16; 16];
    let mut n = 32u32;
    unsafe {
        RegGetValueW(HKEY_LOCAL_MACHINE, w!("SOFTWARE\\Microsoft\\Windows NT\\CurrentVersion"), w!("CurrentBuildNumber"), RRF_RT_REG_SZ, None, Some(b.as_mut_ptr() as *mut c_void), Some(&mut n)).ok().ok()
    };
    String::from_utf16_lossy(&b).trim_matches('\0').parse().unwrap_or(0)
}

fn handle(u: &mut Ui, m: u32, w: WPARAM, l: LPARAM) -> Option<LRESULT> {
    let point = || (((l.0 & 0xFFFF) as i16) as f32 * 96.0 / u.dpi, ((l.0 >> 16 & 0xFFFF) as i16) as f32 * 96.0 / u.dpi);
    let zero = Some(LRESULT(0));
    match m {
        WM_PAINT => {
            let mut p = PAINTSTRUCT::default();
            unsafe { BeginPaint(u.window, &mut p) };
            if u.visible {
                u.paint();
            }
            unsafe { _ = EndPaint(u.window, &p) };
        }
        WM_ERASEBKGND => return Some(LRESULT(1)),
        WM_MOUSEMOVE => {
            let p = point();
            if u.mouse.0 < 0.0 {
                let mut t = TRACKMOUSEEVENT { cbSize: size_of::<TRACKMOUSEEVENT>() as u32, dwFlags: TME_LEAVE, hwndTrack: u.window, dwHoverTime: 0 };
                unsafe { TrackMouseEvent(&mut t).ok() };
            }
            let before = u.hit_at(u.mouse);
            u.mouse = p;
            if std::mem::take(&mut u.still) >= 12 {
                u.draw();
            }
            if let Some(h) = u.drag.clone() {
                u.slide_to(&h, p);
            } else if before != u.hit_at(p) {
                u.draw();
            }
        }
        windows::Win32::UI::Controls::WM_MOUSELEAVE => {
            u.mouse = (-1.0, -1.0);
            u.draw();
        }
        WM_LBUTTONDOWN | WM_LBUTTONDBLCLK => {
            let p = point();
            u.focus = None;
            match u.hit_at(p).map(|i| u.hits[i].clone()) {
                Some(Hit { double: Some(act), .. }) if m == WM_LBUTTONDBLCLK => u.act(act, None),
                Some(h) if h.slide.is_some() => {
                    unsafe { SetCapture(u.window) };
                    // On the knob itself it doesn't jump, so a click alone changes nothing.
                    let knob = if h.track.w > 0.0 { (p.0 - h.track.x - h.track.w * h.value).abs() < 9.0 } else { (p.1 + u.scroll - h.track.y - h.track.h * (1.0 - h.value)).abs() < 6.0 };
                    if !knob {
                        u.slide_to(&h, p);
                    }
                    u.drag = Some(h);
                }
                Some(h) => {
                    if let Some(a) = h.act {
                        u.act(a, Some(h.area));
                    }
                }
                None if p.1 < 56.0 => u.then.push(Then::Drag),
                None => {}
            }
        }
        WM_LBUTTONUP => {
            if u.drag.take().is_some() {
                unsafe { ReleaseCapture().ok() };
            }
        }
        WM_CAPTURECHANGED => u.drag = None,
        WM_MOUSEWHEEL => {
            let d = (w.0 >> 16) as i16 as f32 / 120.0;
            if u.content > u.height + 1.0 {
                u.scroll = (u.scroll - d * 60.0).clamp(0.0, u.content - u.height);
                u.draw();
            } else if let Some(h) = u.hit_at(u.mouse).map(|i| u.hits[i].clone()) {
                if let Some(s) = &h.slide {
                    u.app.slide(s, (h.value + d * 0.02).clamp(0.0, 1.0));
                    u.done();
                }
            }
        }
        WM_KEYDOWN | WM_SYSKEYDOWN => {
            if !u.key(VIRTUAL_KEY(w.0 as u16)) {
                return None;
            }
        }
        WM_CHAR => u.char(w.0 as u32),
        WM_GETDLGCODE => return Some(LRESULT(DLGC_WANTALLKEYS as isize)),
        WM_ACTIVATE => {
            if w.0 & 0xFFFF == WA_INACTIVE as usize && u.app.learning.take().is_some() {
                u.app.shortcuts_changed = true;
                u.done();
            }
            if w.0 & 0xFFFF == WA_INACTIVE as usize && u.visible && !u.modal && !u.app.pinned && !u.app.demo {
                u.close();
            }
        }
        WM_TIMER => match w.0 {
            TICK => {
                if u.app.tick() {
                    u.draw();
                }
                u.done();
            }
            METERS => {
                u.still += 1;
                if u.app.meters() || u.still == 12 {
                    u.draw();
                }
            }
            SYNC => {
                unsafe { KillTimer(Some(u.window), SYNC).ok() };
                u.app.sync();
                u.done();
            }
            ICON => u.show_icon(true),
            UPDATE_TIMER => {
                unsafe { SetTimer(Some(u.window), UPDATE_TIMER, DAY_MS, None) };
                if u.app.settings.update_check {
                    u.start_update_check(false);
                }
            }
            TELEMETRY_TIMER => {
                unsafe { SetTimer(Some(u.window), TELEMETRY_TIMER, DAY_MS, None) };
                u.send_telemetry_if_opted_in();
            }
            HUD => {
                unsafe {
                    KillTimer(Some(u.window), HUD).ok();
                    _ = ShowWindow(u.hud, SW_HIDE);
                }
                u.hud_surface = None;
            }
            _ => {}
        },
        WM_AUDIO => {
            // They come in dozens; one look at the end is enough.
            unsafe { SetTimer(Some(u.window), SYNC, 60, None) };
            if w.0 == 1 {
                u.app.buds.scan();
            }
        }
        WM_BUDS => {
            u.app.on_buds();
            u.done();
        }
        WM_NEWS => u.read_news(),
        WM_HOTKEY => {
            let Some(id) = u.keys.get((w.0 as usize).wrapping_sub(1)).cloned() else { return zero };
            if id == "panel" {
                if u.visible { u.close() } else { u.open() }
            } else {
                let mut pid = 0;
                unsafe { GetWindowThreadProcessId(GetForegroundWindow(), Some(&mut pid)) };
                u.app.shortcut(&id, Some(pid));
            }
            u.done();
        }
        WM_TRAY => match l.0 as u32 & 0xFFFF {
            // Selected with the mouse, or the keyboard
            0x400 | 0x401 => {
                if u.visible {
                    u.close();
                } else if now() > u.closed_at + 250 {
                    u.open(); // or else this click is what just closed it
                }
            }
            WM_CONTEXTMENU => {
                let at = POINT { x: (w.0 & 0xFFFF) as i16 as i32, y: (w.0 >> 16 & 0xFFFF) as i16 as i32 };
                u.then.push(Then::Menu(Menu::Tray, at));
            }
            WM_MBUTTONUP => u.act(Act::MuteOutput, None),
            WM_MOUSEMOVE if u.app.settings.scroll => u.hear_wheel(true),
            _ => {}
        },
        WM_INPUT => {
            u.raw_input(l);
            return None; // Windows cleans up after it
        }
        WM_COPYDATA => {
            let d = unsafe { &*(l.0 as *const COPYDATASTRUCT) };
            if d.dwData == 1 && d.cbData < 4096 && !d.lpData.is_null() {
                let b = unsafe { std::slice::from_raw_parts(d.lpData as *const u8, d.cbData as usize) };
                follow(u, &String::from_utf8_lossy(b));
            }
            return Some(LRESULT(1));
        }
        WM_SETTINGCHANGE | WM_THEMECHANGED => {
            u.dress();
            u.show_icon(false);
            u.draw();
        }
        WM_DPICHANGED | WM_DISPLAYCHANGE => {
            if u.visible {
                u.moved = None;
                u.place();
                u.draw();
            }
        }
        // Awake again: Bluetooth links didn't survive, and outputs may have changed.
        WM_POWERBROADCAST if w.0 as u32 == PBT_APMRESUMEAUTOMATIC => {
            u.app.buds.reconnect(now());
            u.app.buds.scan();
            u.app.sync();
            u.done();
        }
        WM_ENDSESSION if w.0 != 0 => u.app.finish(false),
        m if m == u.restarted => u.show_icon(true), // Explorer came back without any icons
        _ => return None,
    }
    zero
}

fn follow(u: &mut Ui, text: &str) {
    match parse_link(text) {
        Some(l) => {
            if u.app.link(l) {
                u.open();
            }
        }
        None if text.is_empty() => u.open(),
        None => u.app.say("Amplura doesn\u{2019}t know that link"),
    }
    u.done();
}

extern "system" fn proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    match m {
        WM_DESTROY => {
            unsafe { PostQuitMessage(0) };
            return LRESULT(0);
        }
        // Even while a menu is open.
        WM_AUDIO | WM_BUDS | WM_NEWS | WM_TIMER | WM_PAINT => {
            if with(|u| handle(u, m, w, l)).is_none() && m != WM_TIMER && m != WM_PAINT {
                unsafe { PostMessageW(Some(h), m, w, l).ok() };
            }
            return LRESULT(0);
        }
        _ => {}
    }
    with(|u| if h == u.window { handle(u, m, w, l) } else { None }).flatten().unwrap_or_else(|| unsafe { DefWindowProcW(h, m, w, l) })
}

/// Hands a link to the Amplura that's already running.
pub fn tell_other(text: &str) -> bool {
    unsafe {
        let Ok(w) = FindWindowW(CLASS, None) else { return false };
        let mut pid = 0;
        GetWindowThreadProcessId(w, Some(&mut pid));
        AllowSetForegroundWindow(pid).ok();
        let d = COPYDATASTRUCT { dwData: 1, cbData: text.len() as u32, lpData: text.as_ptr() as *mut c_void };
        SendMessageW(w, WM_COPYDATA, None, Some(LPARAM(&d as *const _ as isize)));
        true
    }
}

/// Ends an Amplura that runs from another file, such as the version before this one, the way Windows
/// does when the user signs out: it saves everything and gives apps their outputs back.
pub fn replace_other() -> bool {
    use windows::Win32::System::Threading::*;
    unsafe {
        let Ok(w) = FindWindowW(CLASS, None) else { return false };
        let mut pid = 0;
        GetWindowThreadProcessId(w, Some(&mut pid));
        let theirs = super::audio::process_path(pid);
        if theirs.is_empty() || theirs.eq_ignore_ascii_case(&exe()) {
            return false;
        }
        let Ok(h) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else { return false };
        let send = |m, a| SendMessageTimeoutW(w, m, WPARAM(a), LPARAM(0), SMTO_NORMAL, 6000, None);
        send(WM_ENDSESSION, 1);
        let n = NOTIFYICONDATAW { cbSize: size_of::<NOTIFYICONDATAW>() as u32, hWnd: w, uID: 1, ..Default::default() };
        _ = Shell_NotifyIconW(NIM_DELETE, &n);
        send(WM_CLOSE, 0);
        let gone = WaitForSingleObject(h, 6000) == WAIT_OBJECT_0;
        CloseHandle(h).ok();
        if gone && reg_text(RUN, w!("Amplura")).is_some() {
            set_reg_text(RUN, w!("Amplura"), &format!("\"{}\" --startup", exe()));
        }
        gone
    }
}

pub fn run(link: Option<String>, demo: bool, page: Option<&str>, replaced: bool) -> Result<()> {
    unsafe {
        dark_menus();
        let me = GetModuleHandleW(None)?;
        let arrow = LoadCursorW(None, IDC_ARROW)?;
        let icon = LoadIconW(Some(me.into()), PCWSTR(1 as *const u16)).unwrap_or_default();
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(proc), hInstance: me.into(), hCursor: arrow, hIcon: icon, lpszClassName: CLASS, style: CS_DBLCLKS, ..Default::default() });
        RegisterClassW(&WNDCLASSW { lpfnWndProc: Some(hud_proc), hInstance: me.into(), hCursor: arrow, lpszClassName: w!("AmpluraMessage"), ..Default::default() });
        let window = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST, CLASS, w!("Amplura"), WS_POPUP, 0, 0, 100, 100, None, None, Some(me.into()), None)?;
        let hud = CreateWindowExW(WS_EX_TOOLWINDOW | WS_EX_TOPMOST | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT, w!("AmpluraMessage"), w!("Amplura message"), WS_POPUP, 0, 0, 10, 10, None, None, Some(me.into()), None)?;
        let first = !demo && !folder().join("settings.json").exists();
        let app = App::new(super::audio::Target(window.0 as isize), demo);
        let (tell, news) = mpsc::channel();
        let mut ui = Ui {
            app, gfx: Gfx::new()?, window, surface: None, hud, hud_surface: None, theme: look().0, glass: false, dpi: 96.0, hits: vec![], mouse: (-1.0, -1.0), drag: None,
            focus: None, scroll: 0.0, content: 600.0, height: 600.0, size: (0, 0), moved: None, visible: false, closed_at: 0, icon: HICON::default(), icon_look: None, keys: vec![],
            news, tell, then: vec![], modal: false, hovering: false, still: 0, restarted: RegisterWindowMessageW(w!("TaskbarCreated")), icon_tip: None, icon_waits: false,
        };
        ui.dress();
        ui.show_icon(true);
        if let Some(l) = &link {
            follow(&mut ui, l);
        }
        if !demo {
            register_links();
            if ui.app.settings.update_check {
                SetTimer(Some(ui.window), UPDATE_TIMER, 15_000, None);
            }
            if ui.app.settings.telemetry {
                if ui.app.settings.install_id.is_none() {
                    ui.app.settings.install_id = Some(updater::generate_install_id());
                    ui.app.touch();
                }
                SetTimer(Some(ui.window), TELEMETRY_TIMER, 30_000, None);
            }
        }
        match page {
            Some("small") => ui.app.settings.big = false,
            Some("effects") => ui.app.open = Some(Who::App("spotify".into())),
            Some("bands") => {
                ui.app.open = Some(Who::App("spotify".into()));
                ui.app.bands = Some(Who::App("spotify".into()));
                ui.app.bands_buds = true;
            }
            Some(p) => {
                let tabs = [("general", Tab::General), ("outputs", Tab::Outputs), ("configs", Tab::Configs), ("shortcuts", Tab::Shortcuts), ("earbuds", Tab::Earbuds), ("advanced", Tab::Advanced)];
                if let Some(t) = tabs.iter().find(|t| t.0 == p) {
                    ui.app.page = Page::Settings(t.1);
                }
            }
            None => {}
        }
        if replaced {
            ui.app.message = Some(format!("Amplura {} is running now", env!("CARGO_PKG_VERSION")));
            ui.open();
        }
        if first || demo {
            ui.app.settings.big = page != Some("small");
            ui.app.touch();
            ui.open();
        }
        ui.done();
        UI.with(|u| *u.borrow_mut() = Some(ui));
        let mut m = MSG::default();
        while GetMessageW(&mut m, None, 0, 0).as_bool() {
            _ = TranslateMessage(&m);
            DispatchMessageW(&m);
        }
        UI.with(|u| drop(u.borrow_mut().take()));
    }
    Ok(())
}

extern "system" fn hud_proc(h: HWND, m: u32, w: WPARAM, l: LPARAM) -> LRESULT {
    unsafe {
        if m == WM_PAINT {
            _ = ValidateRect(Some(h), None); // it's drawn once, when it's shown
            return LRESULT(0);
        }
        DefWindowProcW(h, m, w, l)
    }
}
