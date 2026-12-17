//! Native Win32 UI (no framework): one window with:
//!   * game path row + Browse / Auto-detect / Open folder
//!   * three mod cards (checkbox + status)
//!   * zoom slider (1.0x .. 2.5x) + auto-apply toggle
//!   * Apply / Revert / Refresh buttons + status line + log box

use poe_mod_manager::game::{self, GameVersion, Settings};
use poe_mod_manager::ops::{self, ModState, Status};
use poe_mod_manager::{patches, performance};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::Arc;

use windows_sys::Win32::Foundation::{HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows_sys::Win32::Graphics::Gdi::*;
use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
use windows_sys::Win32::System::SystemServices::SS_LEFT;
use windows_sys::Win32::UI::Controls::*;
use windows_sys::Win32::UI::HiDpi::*;
use windows_sys::Win32::UI::Input::KeyboardAndMouse::EnableWindow;
use windows_sys::Win32::UI::Shell::ShellExecuteW;
use windows_sys::Win32::UI::WindowsAndMessaging::*;

const TBM_GETPOS: u32 = 1024; // WM_USER + 0

// control ids
const ID_GAME_PATH_EDIT: usize = 101;
const ID_BROWSE: usize = 102;
const ID_AUTODETECT: usize = 103;
const ID_OPEN_GAME_FOLDER: usize = 104;
const ID_POE1: usize = 105;
const ID_POE2: usize = 106;
const ID_ZOOM_SLIDER: usize = 111;
const ID_ZOOM_VALUE: usize = 112;
const ID_MOD_BASE: usize = 200;
const ID_STATUS_BASE: usize = 300;
const ID_DESC_BASE: usize = 400;
const ID_AUTO_APPLY: usize = 500;
const ID_APPLY: usize = 501;
const ID_REVERT: usize = 502;
const ID_REFRESH: usize = 503;
const ID_STATUS_LINE: usize = 504;
const ID_LOG: usize = 505;
const ID_PERF_PREVIEW: usize = 506;
const ID_PERF_APPLY: usize = 507;
const ID_PERF_RESTORE: usize = 508;
const ID_PERF_LABEL: usize = 509;
const ID_TITLE: usize = 510;
const ID_SUBTITLE: usize = 511;
const ID_GAME_LABEL: usize = 512;
const ID_GROUP_MODS: usize = 600;
const ID_GROUP_OPTS: usize = 601;
const ID_ZOOM_LABEL: usize = 113;

const WM_APP_TICK: u32 = WM_APP + 3;
const TIMER_MONITOR: usize = 1;

const COL_BG: u32 = 0x00F5F5F5;
const COL_CARD: u32 = 0x00FFFFFF;
const COL_TEXT: u32 = 0x001F1F1F;
const COL_SUBTLE: u32 = 0x00686868;
const COL_GREEN: u32 = 0x002E7D32;
const COL_RED: u32 = 0x00C62828;
const COL_AMBER: u32 = 0x00B26A00;

fn wide(s: &str) -> Vec<u16> {
    s.encode_utf16().chain(Some(0)).collect()
}

fn mods() -> [(&'static str, &'static str); 3] {
    [
        (patches::ID_FORCEZOOM, "Force camera zoom"),
        (patches::ID_MONSTERHP, "Always show enemy HP bars"),
        (patches::ID_MINIMAP, "Reveal minimap"),
    ]
}

pub struct App {
    hwnd: HWND,
    ctrl: HashMap<usize, HWND>,
    settings: Settings,
    status: Option<Status>,
    game_dir: Option<PathBuf>,
    busy: Arc<AtomicBool>,
    tx: Sender<String>,
    rx: Receiver<String>,
    last_auto_key: String,
    last_idx_mtime: Option<std::time::SystemTime>,
    last_full_check: u64,
    font: HFONT,
    font_bold: HFONT,
    font_small: HFONT,
    font_title: HFONT,
    bg_brush: HBRUSH,
    card_brush: HBRUSH,
    dpi: u32,
}

impl App {
    fn px(&self, v: f64) -> i32 {
        (v * self.dpi as f64 / 96.0).round() as i32
    }
    fn h(&self, id: usize) -> HWND {
        self.ctrl.get(&id).copied().unwrap_or(std::ptr::null_mut())
    }
    fn set_text(&self, id: usize, s: &str) {
        let h = self.h(id);
        if !h.is_null() {
            let w = wide(s);
            unsafe { SetWindowTextW(h, w.as_ptr()) };
        }
    }
    fn get_text(&self, id: usize) -> String {
        let h = self.h(id);
        if h.is_null() {
            return String::new();
        }
        unsafe {
            let n = GetWindowTextLengthW(h);
            if n <= 0 {
                return String::new();
            }
            let mut buf = vec![0u16; n as usize + 1];
            let got = GetWindowTextW(h, buf.as_mut_ptr(), buf.len() as i32);
            String::from_utf16_lossy(&buf[..got.max(0) as usize])
        }
    }
    fn is_checked(&self, id: usize) -> bool {
        let h = self.h(id);
        if h.is_null() {
            return false;
        }
        unsafe { SendMessageW(h, BM_GETCHECK, 0, 0) == BST_CHECKED as isize }
    }
    fn set_checked(&self, id: usize, v: bool) {
        let h = self.h(id);
        if !h.is_null() {
            unsafe {
                SendMessageW(
                    h,
                    BM_SETCHECK,
                    if v { BST_CHECKED as WPARAM } else { BST_UNCHECKED as WPARAM },
                    0,
                );
            }
        }
    }
    fn zoom_value(&self) -> f32 {
        let h = self.h(ID_ZOOM_SLIDER);
        if h.is_null() {
            return self.settings.active.zoom;
        }
        let pos = unsafe { SendMessageW(h, TBM_GETPOS, 0, 0) } as i32;
        (pos as f32) / 100.0
    }
    fn set_zoom_slider(&self, z: f32) {
        let h = self.h(ID_ZOOM_SLIDER);
        if !h.is_null() {
            unsafe { SendMessageW(h, TBM_SETPOS, 1, (z * 100.0).round() as isize) };
        }
    }
    fn log(&self, msg: &str) {
        let h = self.h(ID_LOG);
        if h.is_null() {
            return;
        }
        unsafe {
            let len = GetWindowTextLengthW(h);
            let w = wide(&format!("{msg}\r\n"));
            SendMessageW(h, EM_SETSEL, len as WPARAM, len as isize);
            SendMessageW(h, EM_REPLACESEL, 0, w.as_ptr() as LPARAM);
            SendMessageW(h, EM_SCROLLCARET, 0, 0);
        }
    }
    fn set_status_line(&self, msg: &str) {
        self.set_text(ID_STATUS_LINE, msg);
    }

    fn refresh_status(&mut self, show_errors: bool) {
        let Some(game_dir) = self.game_dir.clone() else {
            self.status = None;
            for i in 0..3 {
                self.set_text(ID_STATUS_BASE + i, "");
            }
            self.set_status_line("No game folder selected. Use Browse to select your install.");
            return;
        };
        match ops::inspect(&game_dir) {
            Ok(st) => {
                self.status = Some(st.clone());
                self.update_mod_rows(&st);
                let running = if st.game_running {
                    "  Â·  game is running â€” close it before applying"
                } else {
                    ""
                };
                self.set_status_line(&format!("{} ({}) {running}", st.version.display_name(), idx_summary(&st)));
                if st.version == self.settings.selected_game()
                    && ops::auto_should_apply(&self.settings, &st, &ops::State::load(&game_dir))
                {
                    let key = format!(
                        "{:?}|{:?}|{:?}|{:?}",
                        st.forcezoom, st.monsterhp, st.minimapreveal, st.index_mtime
                    );
                    if key != self.last_auto_key && !self.busy.load(Ordering::SeqCst) {
                        self.last_auto_key = key;
                        self.log("Game files changed â€” auto-applying mods...");
                        self.do_apply(true);
                    }
                }
            }
            Err(e) => {
                self.status = None;
                if show_errors {
                    self.set_status_line(&format!("Error reading game: {e}"));
                }
            }
        }
    }

    fn update_mod_rows(&self, st: &Status) {
        for (i, (id, _)) in mods().iter().enumerate() {
            let (txt, _color) = match st.state_of(id) {
                ModState::Applied => ("â— Applied".to_string(), COL_GREEN),
                ModState::NotApplied => ("â—‹ Not applied".to_string(), COL_RED),
                ModState::Unsupported(s) => (format!("! {s}"), COL_AMBER),
            };
            self.set_text(ID_STATUS_BASE + i, &txt);
        }
        let z = st.current_zoom.unwrap_or(self.zoom_value());
        self.set_text(ID_ZOOM_VALUE, &format!("{z:.2}x"));
    }

    fn sync_settings_from_ui(&mut self) {
        self.settings.active.zoom = self.zoom_value();
        self.settings.active.auto_apply = self.is_checked(ID_AUTO_APPLY);
        let mut wanted = Vec::new();
        for (i, (id, _)) in mods().iter().enumerate() {
            if self.is_checked(ID_MOD_BASE + i) {
                wanted.push(id.to_string());
            }
        }
        self.settings.active.wanted = wanted;
        if let Some(d) = &self.game_dir {
            self.settings.active.game_dir = Some(d.clone());
        }
        self.settings.save();
    }

    fn load_ui_from_settings(&self) {
        for (i, (id, _)) in mods().iter().enumerate() {
            let on = self.settings.active.wanted.iter().any(|w| w == id);
            self.set_checked(ID_MOD_BASE + i, on);
        }
        self.set_checked(ID_AUTO_APPLY, self.settings.active.auto_apply);
        self.set_zoom_slider(self.settings.active.zoom);
        self.set_text(ID_ZOOM_VALUE, &format!("{:.2}x", self.settings.active.zoom));
        self.set_text(ID_GAME_PATH_EDIT, &self.game_dir.as_ref().map_or(String::new(), |dir| dir.display().to_string()));
        self.set_text(ID_GAME_LABEL, &format!("{} folder", self.settings.selected_game().display_name()));
        self.set_text(ID_APPLY, &format!("Apply to {}", self.settings.selected_game().display_name()));
    }

    fn set_busy(&self, busy: bool) {
        for id in [
            ID_APPLY, ID_REVERT, ID_REFRESH, ID_BROWSE, ID_AUTODETECT,
            ID_PERF_PREVIEW, ID_PERF_APPLY, ID_PERF_RESTORE, ID_POE1, ID_POE2, ID_GAME_PATH_EDIT,
        ] {
            let h = self.h(id);
            if !h.is_null() {
                unsafe { EnableWindow(h, if busy { 0 } else { 1 }) };
            }
        }
    }

    fn do_apply(&mut self, replay: bool) {
        let Some(game_dir) = self.game_dir.clone() else {
            self.log("No game folder selected.");
            return;
        };
        if self.busy.swap(true, Ordering::SeqCst) {
            return;
        }
        self.sync_settings_from_ui();
        let wanted = self.settings.active.wanted.clone();
        let zoom = self.settings.active.zoom;
        let tx = self.tx.clone();
        let busy = self.busy.clone();
        let hwnd_raw = self.hwnd as isize;
        self.set_busy(true);
        self.set_status_line("Applying...");
        std::thread::spawn(move || {
            let tx2 = tx.clone();
            let progress = move |msg: &str, frac: f32| {
                let _ = tx2.send(format!("__PROGRESS__{frac:.3}|{msg}"));
            };
            let result = if replay {
                ops::reapply(&game_dir, &progress).map(|(summary, _)| summary)
            } else {
                ops::apply(&game_dir, &wanted, zoom, &progress)
            };
            match result {
                Ok(sum) => {
                    for d in &sum.detail {
                        let _ = tx.send(format!("  {d}"));
                    }
                    for u in &sum.unchanged_mods {
                        let _ = tx.send(format!("  already applied: {u}"));
                    }
                    for f in &sum.failed_mods {
                        let _ = tx.send(format!("  FAILED: {f}"));
                    }
                    let _ = tx.send(format!(
                        "__DONE__Applied â€” {} file(s) changed",
                        sum.changed_files
                    ));
                }
                Err(e) => {
                    let _ = tx.send(format!("__DONE__Error: {e:#}"));
                }
            }
            busy.store(false, Ordering::SeqCst);
            unsafe {
                PostMessageW(hwnd_raw as HWND, WM_APP_TICK, 0, 0);
            }
        });
    }

    fn do_revert(&mut self) {
        let Some(game_dir) = self.game_dir.clone() else {
            return;
        };
        if self.busy.swap(true, Ordering::SeqCst) {
            return;
        }
        let tx = self.tx.clone();
        let busy = self.busy.clone();
        let hwnd_raw = self.hwnd as isize;
        self.set_busy(true);
        self.set_status_line("Reverting...");
        std::thread::spawn(move || {
            match ops::revert(&game_dir) {
                Ok(n) => {
                    let _ = tx.send(format!("__DONE__Reverted â€” {n} file(s) restored"));
                }
                Err(e) => {
                    let _ = tx.send(format!("__DONE__Error: {e:#}"));
                }
            }
            busy.store(false, Ordering::SeqCst);
            unsafe {
                PostMessageW(hwnd_raw as HWND, WM_APP_TICK, 0, 0);
            }
        });
    }

    fn do_performance(&mut self, action: performance::Action) {
        let Some(dir) = self.game_dir.clone() else {
            self.log("Select a game folder first.");
            return;
        };
        if self.busy.swap(true, Ordering::SeqCst) {
            return;
        }
        self.set_busy(true);
        let tx = self.tx.clone();
        let busy = self.busy.clone();
        let hwnd_raw = self.hwnd as isize;
        std::thread::spawn(move || {
            let result = performance::config_path_for_install(&dir)
                .and_then(|path| performance::run(&path, action));
            match result {
                Ok(mut lines) => {
                    let summary = lines.pop().unwrap_or_default();
                    for line in lines {
                        let _ = tx.send(line);
                    }
                    let _ = tx.send(format!("__DONE__{summary}"));
                }
                Err(e) => {
                    let _ = tx.send(format!("__DONE__Error: {e:#}"));
                }
            }
            busy.store(false, Ordering::SeqCst);
            unsafe {
                PostMessageW(hwnd_raw as HWND, WM_APP_TICK, 0, 0);
            }
        });
    }

    fn do_browse(&mut self) {
        use windows_sys::Win32::UI::Shell::{SHBrowseForFolderW, SHGetPathFromIDListW, BROWSEINFOW};
        unsafe {
            let title = wide("Select a Path of Exile or Path of Exile 2 install");
            let mut bi: BROWSEINFOW = std::mem::zeroed();
            bi.hwndOwner = self.hwnd;
            bi.lpszTitle = title.as_ptr();
            bi.ulFlags = 0x0041; // BIF_RETURNONLYFSDIRS | BIF_NEWDIALOGSTYLE
            let pidl = SHBrowseForFolderW(&bi);
            if pidl.is_null() {
                return;
            }
            let mut buf = [0u16; 32768];
            let ok = SHGetPathFromIDListW(pidl, buf.as_mut_ptr());
            windows_sys::Win32::System::Com::CoTaskMemFree(pidl as *const _);
            if ok == 0 {
                return;
            }
            let len = buf.iter().position(|&c| c == 0).unwrap_or(0);
            let path = PathBuf::from(String::from_utf16_lossy(&buf[..len]));
            self.set_game_folder(path);
        }
    }

    fn select_game(&mut self, version: GameVersion) {
        if self.busy.load(Ordering::SeqCst) || self.settings.selected_game() == version {
            return;
        }
        self.sync_settings_from_ui();
        self.game_dir = self.settings.discover_install(version);
        self.settings.select_game(version);
        self.last_auto_key.clear();
        self.set_text(ID_LOG, "");
        self.load_ui_from_settings();
        self.settings.save();
        self.refresh_status(true);
    }

    fn set_game_folder(&mut self, path: PathBuf) {
        if self.busy.load(Ordering::SeqCst) || self.game_dir.as_ref() == Some(&path) {
            return;
        }
        match game::validate_game_dir(&path).and_then(|()| ops::version_for_install(&path)) {
            Ok(version) if version == self.settings.selected_game() => {
                self.game_dir = Some(path.clone());
                self.set_text(ID_GAME_PATH_EDIT, &path.display().to_string());
                self.last_auto_key.clear();
                self.sync_settings_from_ui();
                self.refresh_status(true);
            }
            Ok(version) => {
                self.load_ui_from_settings();
                self.set_status_line(&format!("Switch to {} to select this folder.", version.display_name()));
            }
            Err(error) => {
                self.load_ui_from_settings();
                self.set_status_line(&format!("{error:#}"));
            }
        }
    }

    fn do_autodetect(&mut self) {
        match game::auto_detect_for(self.settings.selected_game()) {
            Some(path) => self.set_game_folder(path),
            None => self.set_status_line("Use Browse to select the install for this game."),
        }
    }

    fn tick(&mut self) {
        // Lightweight monitor: a game update replaces _.index.bin (and usually
        // its mtime jumps by more than our own writes); when it changes on
        // disk, re-inspect so auto-apply can kick in without user action.
        let idx_sig = self
            .game_dir
            .as_ref()
            .and_then(|d| {
                std::fs::metadata(poe_mod_manager::index::index_path(&game::bundles_dir(d)))
                    .ok()
                    .and_then(|m| m.modified().ok())
            });
        let now = std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .map(|d| d.as_secs())
            .unwrap_or(0);
        if idx_sig != self.last_idx_mtime && !self.busy.load(Ordering::SeqCst) {
            self.last_idx_mtime = idx_sig;
            if self.status.is_some() {
                self.refresh_status(false);
            }
        }
        // periodic slow re-check (also picks up the game closing / opening)
        if now.saturating_sub(self.last_full_check) >= 10 && !self.busy.load(Ordering::SeqCst) {
            self.last_full_check = now;
            if self.status.is_some() {
                self.refresh_status(false);
            }
        }
        while let Ok(msg) = self.rx.try_recv() {
            if let Some(rest) = msg.strip_prefix("__DONE__") {
                self.set_busy(false);
                self.set_status_line(rest);
                self.log(rest);
                self.refresh_status(false);
            } else if let Some(rest) = msg.strip_prefix("__PROGRESS__") {
                if let Some((_frac, text)) = rest.split_once('|') {
                    self.set_status_line(text);
                }
            } else {
                self.log(&msg);
            }
        }
    }
}

fn idx_summary(st: &Status) -> String {
    let mut parts = Vec::new();
    for (id, name) in mods() {
        let s = match st.state_of(id) {
            ModState::Applied => "applied",
            ModState::NotApplied => "off",
            ModState::Unsupported(_) => "n/a",
        };
        parts.push(format!("{name}: {s}"));
    }
    parts.join("  Â·  ")
}

// ---------------------------------------------------------------------------
// window procedure
// ---------------------------------------------------------------------------

unsafe extern "system" fn wnd_proc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    let ptr = GetWindowLongPtrW(hwnd, GWLP_USERDATA) as *mut App;
    if msg == WM_NCCREATE {
        let cs = &*(lparam as *const CREATESTRUCTW);
        SetWindowLongPtrW(hwnd, GWLP_USERDATA, cs.lpCreateParams as isize);
        return DefWindowProcW(hwnd, msg, wparam, lparam);
    }
    let app: Option<&mut App> = if ptr.is_null() { None } else { Some(&mut *ptr) };

    match msg {
        WM_ERASEBKGND => {
            if let Some(app) = app {
                let hdc = wparam as HDC;
                let mut rc: RECT = std::mem::zeroed();
                GetClientRect(hwnd, &mut rc);
                FillRect(hdc, &rc, app.bg_brush);
                return 1;
            }
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        WM_CTLCOLORSTATIC | WM_CTLCOLORBTN => {
            if let Some(app) = app {
                let hdc = wparam as HDC;
                SetBkMode(hdc, TRANSPARENT as i32);
                let ctrl_id = GetDlgCtrlID(lparam as HWND) as usize;
                if (ID_STATUS_BASE..ID_STATUS_BASE + 8).contains(&ctrl_id) {
                    let i = ctrl_id - ID_STATUS_BASE;
                    let color = match app.status.as_ref().map(|s| s.state_of(mods()[i].0)) {
                        Some(ModState::Applied) => COL_GREEN,
                        Some(ModState::NotApplied) => COL_RED,
                        Some(ModState::Unsupported(_)) => COL_AMBER,
                        None => COL_SUBTLE,
                    };
                    SetTextColor(hdc, color);
                } else if (ID_DESC_BASE..ID_DESC_BASE + 8).contains(&ctrl_id) {
                    SetTextColor(hdc, COL_SUBTLE);
                } else if ctrl_id == ID_SUBTITLE || ctrl_id == ID_GAME_LABEL || ctrl_id == ID_ZOOM_LABEL {
                    SetTextColor(hdc, COL_SUBTLE);
                } else {
                    SetTextColor(hdc, COL_TEXT);
                }
                if ctrl_id == ID_LOG {
                    SetBkColor(hdc, COL_CARD);
                    return app.card_brush as LRESULT;
                }
                return app.bg_brush as LRESULT;
            }
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        WM_CTLCOLOREDIT => {
            if let Some(app) = app {
                let hdc = wparam as HDC;
                let ctrl_id = GetDlgCtrlID(lparam as HWND) as usize;
                SetBkColor(hdc, COL_CARD);
                SetTextColor(hdc, COL_TEXT);
                let _ = ctrl_id;
                return app.card_brush as LRESULT;
            }
            return DefWindowProcW(hwnd, msg, wparam, lparam);
        }
        WM_COMMAND => {
            if let Some(app) = app {
                let id = (wparam & 0xFFFF) as usize;
                let code = ((wparam >> 16) & 0xFFFF) as u32;
                match id {
                    ID_BROWSE => app.do_browse(),
                    ID_AUTODETECT => app.do_autodetect(),
                    ID_APPLY => app.do_apply(false),
                    ID_POE1 => app.select_game(GameVersion::Poe1),
                    ID_POE2 => app.select_game(GameVersion::Poe2),
                    ID_REVERT => app.do_revert(),
                    ID_REFRESH => app.refresh_status(true),
                    ID_PERF_PREVIEW => app.do_performance(performance::Action::Preview),
                    ID_PERF_APPLY => app.do_performance(performance::Action::Apply),
                    ID_PERF_RESTORE => app.do_performance(performance::Action::Restore),
                    ID_OPEN_GAME_FOLDER => {
                        if let Some(d) = &app.game_dir {
                            let verb = wide("open");
                            let path = wide(&d.display().to_string());
                            ShellExecuteW(
                                hwnd,
                                verb.as_ptr(),
                                path.as_ptr(),
                                std::ptr::null(),
                                std::ptr::null(),
                                1,
                            );
                        }
                    }
                    ID_GAME_PATH_EDIT if code == EN_KILLFOCUS => {
                        let p = PathBuf::from(app.get_text(ID_GAME_PATH_EDIT));
                        app.set_game_folder(p);
                    }
                    ID_MOD_BASE..=ID_AUTO_APPLY if id >= ID_MOD_BASE && id <= ID_MOD_BASE + 8 || id == ID_AUTO_APPLY => {
                        app.sync_settings_from_ui();
                    }
                    _ => {}
                }
            }
            return 0;
        }
        WM_HSCROLL => {
            if let Some(app) = app {
                let z = app.zoom_value();
                app.set_text(ID_ZOOM_VALUE, &format!("{z:.2}x"));
            }
            return 0;
        }
        WM_TIMER if wparam == TIMER_MONITOR => {
            if let Some(app) = app {
                app.tick();
            }
            return 0;
        }
        WM_APP_TICK => {
            if let Some(app) = app {
                app.set_busy(false);
                app.tick();
            }
            return 0;
        }
        WM_SIZE => {
            if let Some(app) = app {
                layout(app);
            }
            return 0;
        }
        WM_GETMINMAXINFO => {
            if let Some(app) = app {
                let mmi = lparam as *mut MINMAXINFO;
                if !mmi.is_null() {
                    (*mmi).ptMinTrackSize.x = app.px(700.0);
                    (*mmi).ptMinTrackSize.y = app.px(640.0);
                }
            }
            return 0;
        }
        WM_DESTROY => {
            PostQuitMessage(0);
            return 0;
        }
        _ => {}
    }
    DefWindowProcW(hwnd, msg, wparam, lparam)
}

fn layout(app: &mut App) {
    unsafe {
        let mut rc: RECT = std::mem::zeroed();
        GetClientRect(app.hwnd, &mut rc);
        let cw = rc.right - rc.left;
        let ch = rc.bottom - rc.top;
        let m = app.px(24.0);

        let mut y = app.px(14.0);
        let place = |id: usize, x: i32, y: i32, w: i32, h: i32| {
            let hnd = app.h(id);
            if !hnd.is_null() {
                MoveWindow(hnd, x, y, w, h, 1);
            }
        };

        // title
        place(ID_TITLE, m, y, cw - 2 * m, app.px(30.0));
        y += app.px(32.0);
        place(ID_SUBTITLE, m, y, cw - 2 * m, app.px(18.0));
        y += app.px(30.0);

        place(ID_POE1, m, y, app.px(116.0), app.px(28.0));
        place(ID_POE2, m + app.px(124.0), y, app.px(116.0), app.px(28.0));
        y += app.px(38.0);

        // game path row
        place(ID_GAME_LABEL, m, y, app.px(300.0), app.px(16.0));
        y += app.px(20.0);
        let bw1 = app.px(92.0);
        let bw2 = app.px(104.0);
        let bw3 = app.px(100.0);
        let gap = app.px(8.0);
        let edit_w = (cw - 2 * m - bw1 - bw2 - bw3 - 3 * gap).max(app.px(160.0));
        place(ID_GAME_PATH_EDIT, m, y, edit_w, app.px(28.0));
        let mut bx = m + edit_w + gap;
        place(ID_BROWSE, bx, y, bw1, app.px(28.0));
        bx += bw1 + gap;
        place(ID_AUTODETECT, bx, y, bw2, app.px(28.0));
        bx += bw2 + gap;
        place(ID_OPEN_GAME_FOLDER, bx, y, bw3, app.px(28.0));
        y += app.px(38.0);

        // mods group
        let group_w = cw - 2 * m;
        let mods_h = app.px(176.0);
        place(ID_GROUP_MODS, m, y, group_w, mods_h);
        for i in 0..3 {
            let ry = y + app.px(26.0) + i as i32 * app.px(48.0);
            place(ID_MOD_BASE + i, m + app.px(16.0), ry, app.px(360.0), app.px(22.0));
            place(
                ID_STATUS_BASE + i,
                m + group_w - app.px(210.0),
                ry,
                app.px(196.0),
                app.px(20.0),
            );
            place(
                ID_DESC_BASE + i,
                m + app.px(36.0),
                ry + app.px(22.0),
                group_w - app.px(60.0),
                app.px(18.0),
            );
        }
        y += mods_h + app.px(12.0);

        // options group: zoom slider + auto-apply
        let opts_h = app.px(96.0);
        place(ID_GROUP_OPTS, m, y, group_w, opts_h);
        let zy = y + app.px(26.0);
        place(ID_ZOOM_LABEL, m + app.px(16.0), zy, app.px(120.0), app.px(18.0));
        let slider_x = m + app.px(140.0);
        let slider_w = (group_w - app.px(140.0) - app.px(90.0)).max(app.px(160.0));
        place(ID_ZOOM_SLIDER, slider_x, zy - app.px(4.0), slider_w, app.px(30.0));
        place(
            ID_ZOOM_VALUE,
            m + group_w - app.px(78.0),
            zy,
            app.px(64.0),
            app.px(20.0),
        );
        place(
            ID_AUTO_APPLY,
            m + app.px(16.0),
            y + app.px(58.0),
            group_w - app.px(32.0),
            app.px(22.0),
        );
        y += opts_h + app.px(14.0);

        // action bar
        let bh = app.px(34.0);
        place(ID_APPLY, m, y, app.px(162.0), bh);
        place(ID_REVERT, m + app.px(172.0), y, app.px(130.0), bh);
        place(ID_REFRESH, m + app.px(312.0), y, app.px(90.0), bh);
        let st_x = m + app.px(414.0);
        place(
            ID_STATUS_LINE,
            st_x,
            y + app.px(8.0),
            (cw - m - st_x).max(app.px(120.0)),
            app.px(20.0),
        );
        y += bh + app.px(10.0);

        place(ID_PERF_PREVIEW, m, y, app.px(154.0), bh);
        place(ID_PERF_APPLY, m + app.px(162.0), y, app.px(104.0), bh);
        place(ID_PERF_RESTORE, m + app.px(274.0), y, app.px(112.0), bh);
        y += bh + app.px(4.0);
        place(ID_PERF_LABEL, m, y, cw - 2 * m, app.px(20.0));
        y += app.px(28.0);

        // log
        let log_h = (ch - y - app.px(14.0)).max(app.px(80.0));
        place(ID_LOG, m, y, cw - 2 * m, log_h);
    }
}

fn create_controls(app: &mut App) {
    unsafe {
        let hinst = GetModuleHandleW(std::ptr::null());
        let mk = |app: &mut App,
                  class: &str,
                  text: &str,
                  style: u32,
                  ex: u32,
                  id: usize,
                  font: HFONT|
         -> HWND {
            let cls = wide(class);
            let txt = wide(text);
            let h = CreateWindowExW(
                ex,
                cls.as_ptr(),
                txt.as_ptr(),
                WS_CHILD | WS_VISIBLE | style,
                0,
                0,
                10,
                10,
                app.hwnd,
                id as HMENU,
                hinst,
                std::ptr::null(),
            );
            SendMessageW(h, WM_SETFONT, font as WPARAM, 1);
            app.ctrl.insert(id, h);
            h
        };

        mk(app, "STATIC", "Path of Exile Mod Manager", SS_LEFT, 0, ID_TITLE, app.font_title);
        mk(
            app,
            "STATIC",
            "Camera zoom, enemy health bars and minimap reveal for Path of Exile and Path of Exile 2.",
            SS_LEFT,
            0,
            ID_SUBTITLE,
            app.font_small,
        );
        mk(app, "STATIC", "Game folder", SS_LEFT, 0, ID_GAME_LABEL, app.font_small);
        mk(app, "BUTTON", "Path of Exile", WS_TABSTOP | BS_PUSHBUTTON as u32, 0, ID_POE1, app.font);
        mk(app, "BUTTON", "Path of Exile 2", WS_TABSTOP | BS_PUSHBUTTON as u32, 0, ID_POE2, app.font);
        mk(
            app,
            "EDIT",
            "",
            WS_TABSTOP | ES_AUTOHSCROLL as u32,
            WS_EX_CLIENTEDGE,
            ID_GAME_PATH_EDIT,
            app.font,
        );
        mk(app, "BUTTON", "Browseâ€¦", WS_TABSTOP | BS_PUSHBUTTON as u32, 0, ID_BROWSE, app.font);
        mk(app, "BUTTON", "Auto-detect", WS_TABSTOP | BS_PUSHBUTTON as u32, 0, ID_AUTODETECT, app.font);
        mk(app, "BUTTON", "Open folder", WS_TABSTOP | BS_PUSHBUTTON as u32, 0, ID_OPEN_GAME_FOLDER, app.font);

        mk(app, "BUTTON", "Mods", BS_GROUPBOX as u32, 0, ID_GROUP_MODS, app.font);
        for (i, (_id, name)) in mods().iter().enumerate() {
            mk(
                app,
                "BUTTON",
                name,
                WS_TABSTOP | BS_AUTOCHECKBOX as u32,
                0,
                ID_MOD_BASE + i,
                app.font,
            );
            mk(app, "STATIC", "â€¦", SS_LEFT, 0, ID_STATUS_BASE + i, app.font);
            mk(
                app,
                "STATIC",
                patches::description(_id),
                SS_LEFT,
                0,
                ID_DESC_BASE + i,
                app.font_small,
            );
        }

        mk(app, "BUTTON", "Options", BS_GROUPBOX as u32, 0, ID_GROUP_OPTS, app.font);
        mk(app, "STATIC", "Camera zoom", SS_LEFT, 0, ID_ZOOM_LABEL, app.font);
        let slider = mk(
            app,
            "msctls_trackbar32",
            "",
            WS_TABSTOP | TBS_HORZ | TBS_AUTOTICKS,
            0,
            ID_ZOOM_SLIDER,
            app.font,
        );
        SendMessageW(slider, TBM_SETRANGE, 1, (100 | (250 << 16)) as LPARAM);
        SendMessageW(slider, TBM_SETTICFREQ, 15, 0);
        SendMessageW(slider, TBM_SETPAGESIZE, 0, 15);
        SendMessageW(slider, TBM_SETPOS, 1, 190);
        mk(app, "STATIC", "1.90x", SS_LEFT, 0, ID_ZOOM_VALUE, app.font_bold);
        mk(
            app,
            "BUTTON",
            "Re-apply automatically after the game updates",
            WS_TABSTOP | BS_AUTOCHECKBOX as u32,
            0,
            ID_AUTO_APPLY,
            app.font,
        );

        mk(app, "BUTTON", "Apply mods", WS_TABSTOP | BS_DEFPUSHBUTTON as u32, 0, ID_APPLY, app.font_bold);
        mk(app, "BUTTON", "Revert my edits", WS_TABSTOP | BS_PUSHBUTTON as u32, 0, ID_REVERT, app.font);
        mk(app, "BUTTON", "Refresh", WS_TABSTOP | BS_PUSHBUTTON as u32, 0, ID_REFRESH, app.font);
        mk(app, "STATIC", "", SS_LEFT, 0, ID_STATUS_LINE, app.font_small);
        mk(app, "BUTTON", "Preview Max Performance", WS_TABSTOP | BS_PUSHBUTTON as u32, 0, ID_PERF_PREVIEW, app.font);
        mk(app, "BUTTON", "Apply preset", WS_TABSTOP | BS_PUSHBUTTON as u32, 0, ID_PERF_APPLY, app.font);
        mk(app, "BUTTON", "Restore settings", WS_TABSTOP | BS_PUSHBUTTON as u32, 0, ID_PERF_RESTORE, app.font);
        mk(app, "STATIC", "Max Performance lowers graphics quality and mutes game audio. Loot filter volume is preserved.", SS_LEFT, 0, ID_PERF_LABEL, app.font_small);

        let log = mk(
            app,
            "EDIT",
            "",
            WS_TABSTOP | WS_VSCROLL | ES_MULTILINE as u32 | ES_READONLY as u32 | ES_AUTOVSCROLL as u32,
            WS_EX_CLIENTEDGE,
            ID_LOG,
            app.font_small,
        );
        SendMessageW(log, EM_SETLIMITTEXT, 100_000, 0);
    }
}

// ---------------------------------------------------------------------------
// entry point
// ---------------------------------------------------------------------------

pub fn run() -> i32 {
    unsafe {
        SetProcessDpiAwarenessContext(DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2);
        let icc = INITCOMMONCONTROLSEX {
            dwSize: std::mem::size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_BAR_CLASSES | ICC_STANDARD_CLASSES,
        };
        InitCommonControlsEx(&icc);

        let hinst = GetModuleHandleW(std::ptr::null());
        let class_name = wide("Poe2ModManagerWnd");

        let dpi = GetDpiForSystem();
        let font = make_font(dpi as i32, 9.0, false);
        let font_bold = make_font(dpi as i32, 9.0, true);
        let font_small = make_font(dpi as i32, 8.0, false);
        let font_title = make_font(dpi as i32, 15.0, true);

        let mut settings = Settings::load();
        let game_dir = settings.discover_install(settings.selected_game());

        let bg_brush = CreateSolidBrush(COL_BG);
        let card_brush = CreateSolidBrush(COL_CARD);

        let (tx, rx) = mpsc::channel::<String>();
        let app = Box::new(App {
            hwnd: std::ptr::null_mut(),
            ctrl: HashMap::new(),
            settings,
            status: None,
            game_dir,
            busy: Arc::new(AtomicBool::new(false)),
            tx,
            rx,
            last_auto_key: String::new(),
            last_idx_mtime: None,
            last_full_check: 0,
            font,
            font_bold,
            font_small,
            font_title,
            bg_brush,
            card_brush,
            dpi: dpi as u32,
        });
        let app_ptr = Box::into_raw(app);

        let wc = WNDCLASSEXW {
            cbSize: std::mem::size_of::<WNDCLASSEXW>() as u32,
            style: CS_HREDRAW | CS_VREDRAW,
            lpfnWndProc: Some(wnd_proc),
            cbClsExtra: 0,
            cbWndExtra: 0,
            hInstance: hinst,
            hIcon: LoadIconW(hinst, IDI_APPLICATION),
            hCursor: LoadCursorW(std::ptr::null_mut(), IDC_ARROW),
            hbrBackground: bg_brush,
            lpszMenuName: std::ptr::null(),
            lpszClassName: class_name.as_ptr(),
            hIconSm: LoadIconW(hinst, IDI_APPLICATION),
        };
        RegisterClassExW(&wc);

        let title = wide("Path of Exile Mod Manager");
        let scale = dpi as f64 / 96.0;
        let (w, h) = ((780.0 * scale) as i32, (760.0 * scale) as i32);
        let sw = GetSystemMetrics(SM_CXSCREEN);
        let sh = GetSystemMetrics(SM_CYSCREEN);
        let hwnd = CreateWindowExW(
            0,
            class_name.as_ptr(),
            title.as_ptr(),
            WS_OVERLAPPEDWINDOW | WS_CLIPCHILDREN,
            (sw - w) / 2,
            (sh - h) / 2,
            w,
            h,
            std::ptr::null_mut(),
            std::ptr::null_mut(),
            hinst,
            app_ptr as *const _,
        );
        if hwnd.is_null() {
            return 1;
        }
        (*app_ptr).hwnd = hwnd;
        create_controls(&mut *app_ptr);
        (*app_ptr).load_ui_from_settings();
        layout(&mut *app_ptr);
        (*app_ptr).refresh_status(true);
        SetTimer(hwnd, TIMER_MONITOR, 2000, None);
        ShowWindow(hwnd, SW_SHOW);
        UpdateWindow(hwnd);

        let mut msg: MSG = std::mem::zeroed();
        while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {
            TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
        0
    }
}

unsafe fn make_font(dpi: i32, pt: f64, bold: bool) -> HFONT {
    let height = -((dpi as f64) * pt / 72.0).round() as i32;
    let mut lf: LOGFONTW = std::mem::zeroed();
    lf.lfHeight = height;
    lf.lfWeight = if bold { FW_SEMIBOLD as i32 } else { FW_NORMAL as i32 };
    lf.lfCharSet = DEFAULT_CHARSET;
    let face: Vec<u16> = "Segoe UI".encode_utf16().chain(Some(0)).collect();
    for (i, c) in face.iter().enumerate() {
        if i < lf.lfFaceName.len() {
            lf.lfFaceName[i] = *c;
        }
    }
    CreateFontIndirectW(&lf)
}

