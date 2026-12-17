//! Path of Exile Mod Manager - GPUI front-end, black dark theme.
//!
//! Engine: `poe_mod_manager` library (same crate as the CLI/Win32 binary).
//! `--cli ...` is handled by the shared command line in the library.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use gpui::{
    App, Bounds, Context, PathPromptOptions, SharedString, Window, WindowBounds, WindowOptions,
    div, prelude::*, px, rgb, size,
};
use gpui_platform::application;
use poe_mod_manager::game::{self, GameVersion, Settings};
use poe_mod_manager::ops::{self, ModState, Status};
use poe_mod_manager::{patches, performance, updates};
use std::collections::HashMap;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver, Sender};
use std::time::Duration;

// ---- theme (black) ----
const BG: u32 = 0x0a0a0b;
const PANEL: u32 = 0x141416;
const PANEL_2: u32 = 0x1c1c20;
const BORDER: u32 = 0x27272c;
const TEXT: u32 = 0xf2f2f3;
const MUTED: u32 = 0x8b8b93;
const ACCENT: u32 = 0x4f8cff;
const GREEN: u32 = 0x43d17a;
const RED: u32 = 0xff5d5d;
const AMBER: u32 = 0xf0b429;

const MODS: [&str; 3] = [
    patches::ID_FORCEZOOM,
    patches::ID_MONSTERHP,
    patches::ID_MINIMAP,
];
const GAMES: [GameVersion; 2] = [GameVersion::Poe1, GameVersion::Poe2];

enum WorkMsg {
    Line(String),
    Done(String),
    Update(anyhow::Result<Option<updates::StagedUpdate>>),
}

enum AppUpdate {
    Idle,
    Checking,
    Current,
    Ready(updates::StagedUpdate),
    Failed(String),
}

struct AppState {
    settings: Settings,
    status: Option<Status>,
    status_line: String,
    logs: HashMap<GameVersion, Vec<SharedString>>,
    busy: bool,
    packaged_app: bool,
    app_update: AppUpdate,
    last_auto_keys: HashMap<PathBuf, String>,
    tx: Sender<WorkMsg>,
    rx: Receiver<WorkMsg>,
}

impl AppState {
    fn new() -> Self {
        let mut settings = Settings::load();
        for version in GAMES {
            settings.discover_install(version);
        }
        let (tx, rx) = mpsc::channel();
        Self {
            settings,
            status: None,
            status_line: String::new(),
            logs: HashMap::new(),
            busy: false,
            packaged_app: updates::is_packaged_app(),
            app_update: AppUpdate::Idle,
            last_auto_keys: HashMap::new(),
            tx,
            rx,
        }
    }

    fn push_log(&mut self, msg: impl Into<String>) {
        let s: String = msg.into();
        let log = self.logs.entry(self.settings.selected_game()).or_default();
        log.push(SharedString::from(s));
        if log.len() > 500 {
            log.drain(0..100);
        }
    }

    fn refresh(&mut self) {
        let Some(dir) = self.settings.active.game_dir.clone() else {
            self.status = None;
            self.status_line = "No game folder selected. Use Browse to select your install.".into();
            return;
        };
        match ops::inspect(&dir) {
            Ok(st) if st.version == self.settings.selected_game() => {
                let running = st.game_running;
                self.status_line = format!(
                    "{} | {}",
                    st.version.display_name(),
                    if running {
                        "game is running"
                    } else {
                        "game is closed"
                    }
                );
                if self.settings.active.auto_apply && !running && !self.busy {
                    let state = ops::State::load(&dir);
                    let key = format!(
                        "{:?}|{:?}|{:?}|{:?}",
                        st.forcezoom, st.monsterhp, st.minimapreveal, st.index_mtime
                    );
                    if ops::auto_should_apply(&self.settings, &st, &state)
                        && self.last_auto_keys.get(&dir) != Some(&key)
                    {
                        self.last_auto_keys.insert(dir, key);
                        self.push_log(format!(
                            "Game files changed - re-applying {} mod(s) at zoom {}x...",
                            state.applied_mods.len(),
                            state.zoom
                        ));
                        self.status = Some(st);
                        self.spawn_reapply();
                        return;
                    }
                }
                self.status = Some(st);
            }
            Ok(st) => {
                self.status = None;
                self.status_line = format!(
                    "This folder contains {}. Choose a folder for {}.",
                    st.version.display_name(),
                    self.settings.selected_game().display_name()
                );
            }
            Err(e) => {
                self.status = None;
                self.status_line = format!("Error reading game: {e}");
            }
        }
    }

    fn select_game(&mut self, version: GameVersion) {
        if !self.busy && version != self.settings.selected_game() {
            self.settings.select_game(version);
            self.settings.save();
            self.refresh();
        }
    }

    fn operation_target(&mut self) -> Option<PathBuf> {
        if self.busy {
            return None;
        }
        if self.status.is_none() {
            self.push_log("Select a valid game folder first.");
            return None;
        }
        self.settings.active.game_dir.clone()
    }

    /// Drain worker messages. Called from the UI loop.
    fn poll_work(&mut self) {
        while let Ok(msg) = self.rx.try_recv() {
            match msg {
                WorkMsg::Line(l) => self.push_log(l),
                WorkMsg::Done(l) => {
                    self.push_log(l);
                    self.busy = false;
                }
                WorkMsg::Update(result) => {
                    self.app_update = match result {
                        Ok(Some(update)) => AppUpdate::Ready(update),
                        Ok(None) => AppUpdate::Current,
                        Err(error) => AppUpdate::Failed(format!("{error:#}")),
                    };
                }
            }
        }
    }

    fn check_for_update(&mut self) {
        if matches!(self.app_update, AppUpdate::Checking | AppUpdate::Ready(_)) {
            return;
        }
        self.app_update = AppUpdate::Checking;
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let _ = tx.send(WorkMsg::Update(updates::prepare()));
        });
    }

    fn install_update(&mut self, restart: bool) -> bool {
        if self.busy || !matches!(self.app_update, AppUpdate::Ready(_)) {
            return false;
        }
        let AppUpdate::Ready(update) = std::mem::replace(&mut self.app_update, AppUpdate::Idle)
        else {
            return false;
        };
        match update.launch(restart) {
            Ok(()) => true,
            Err(error) => {
                self.app_update = AppUpdate::Failed(format!("{error:#}"));
                false
            }
        }
    }

    fn can_close(&mut self) -> bool {
        self.poll_work();
        if self.busy {
            self.push_log("Wait for the current game operation to finish before closing.");
            return false;
        }
        if self.settings.auto_update_app && matches!(self.app_update, AppUpdate::Ready(_)) {
            return self.install_update(false);
        }
        true
    }

    fn spawn_apply(&mut self) {
        let Some(dir) = self.operation_target() else {
            return;
        };
        self.settings.save();
        self.busy = true;
        self.last_auto_keys.remove(&dir);
        let wanted = self.settings.active.wanted.clone();
        let zoom = self.settings.active.zoom;
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let t2 = tx.clone();
            let progress = move |m: &str, _: f32| {
                let _ = t2.send(WorkMsg::Line(m.to_string()));
            };
            match ops::apply(&dir, &wanted, zoom, &progress) {
                Ok(sum) => {
                    for d in &sum.detail {
                        let _ = tx.send(WorkMsg::Line(d.clone()));
                    }
                    for u in &sum.unchanged_mods {
                        let _ = tx.send(WorkMsg::Line(format!("already applied: {u}")));
                    }
                    for f in &sum.failed_mods {
                        let _ = tx.send(WorkMsg::Line(format!("FAILED: {f}")));
                    }
                    let _ = tx.send(WorkMsg::Done(format!(
                        "Applied - {} file(s) changed",
                        sum.changed_files
                    )));
                }
                Err(e) => {
                    let _ = tx.send(WorkMsg::Done(format!("Error: {e:#}")));
                }
            }
        });
    }

    /// Replays the full recorded profile (mods + zoom) regardless of the
    /// checkboxes / zoom slider. This is what runs after a game patch.
    fn spawn_reapply(&mut self) {
        let Some(dir) = self.operation_target() else {
            return;
        };
        self.busy = true;
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let t2 = tx.clone();
            let progress = move |m: &str, _: f32| {
                let _ = t2.send(WorkMsg::Line(m.to_string()));
            };
            match ops::reapply(&dir, &progress) {
                Ok((sum, profile)) => {
                    let _ = tx.send(WorkMsg::Line(format!(
                        "Re-applying {} mod(s) at zoom {}x (from {})",
                        profile.mods.len(),
                        profile.zoom,
                        profile.source
                    )));
                    for d in &sum.detail {
                        let _ = tx.send(WorkMsg::Line(d.clone()));
                    }
                    for u in &sum.unchanged_mods {
                        let _ = tx.send(WorkMsg::Line(format!("already applied: {u}")));
                    }
                    for f in &sum.failed_mods {
                        let _ = tx.send(WorkMsg::Line(format!("FAILED: {f}")));
                    }
                    let _ = tx.send(WorkMsg::Done(format!(
                        "Re-apply done - {} file(s) changed",
                        sum.changed_files
                    )));
                }
                Err(e) => {
                    let _ = tx.send(WorkMsg::Done(format!("Error: {e:#}")));
                }
            }
        });
    }

    fn spawn_revert(&mut self) {
        let Some(dir) = self.operation_target() else {
            return;
        };
        self.busy = true;
        self.last_auto_keys.remove(&dir);
        let tx = self.tx.clone();
        std::thread::spawn(move || match ops::revert(&dir) {
            Ok(n) => {
                let _ = tx.send(WorkMsg::Done(format!("Reverted - {n} file(s) restored")));
            }
            Err(e) => {
                let _ = tx.send(WorkMsg::Done(format!("Error: {e:#}")));
            }
        });
    }

    fn spawn_performance(&mut self, action: performance::Action) {
        let Some(dir) = self.operation_target() else {
            return;
        };
        self.busy = true;
        let tx = self.tx.clone();
        std::thread::spawn(move || {
            let result = performance::config_path_for_install(&dir)
                .and_then(|path| performance::run(&path, action));
            match result {
                Ok(mut lines) => {
                    let summary = lines.pop().unwrap_or_default();
                    for line in lines {
                        let _ = tx.send(WorkMsg::Line(line));
                    }
                    let _ = tx.send(WorkMsg::Done(summary));
                }
                Err(e) => {
                    let _ = tx.send(WorkMsg::Done(format!("Error: {e:#}")));
                }
            }
        });
    }

    fn do_autodetect(&mut self) {
        if self.busy {
            return;
        }
        let version = self.settings.selected_game();
        if let Some(path) = game::auto_detect_for(version) {
            self.set_game_folder(path);
        } else {
            self.push_log(format!(
                "Could not find {}. Use Browse to pick its folder.",
                version.display_name()
            ));
        }
    }

    fn set_game_folder(&mut self, path: PathBuf) {
        let version = self.settings.selected_game();
        match game::validate_game_dir(&path).and_then(|()| ops::version_for_install(&path)) {
            Ok(found) if found == version => {
                self.push_log(format!("Game folder: {}", path.display()));
                self.settings.active.game_dir = Some(path);
                self.settings.save();
                self.refresh();
            }
            Ok(found) => self.push_log(format!(
                "This folder contains {}. Switch to that game to add it.",
                found.display_name()
            )),
            Err(error) => self.push_log(format!("{error:#}")),
        }
    }

    fn do_browse(&mut self, cx: &mut Context<Self>) {
        if self.busy {
            return;
        }
        let version = self.settings.selected_game();
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let picked = rx.await;
            let _ = this.update(cx, |this: &mut AppState, cx| {
                if this.busy || this.settings.selected_game() != version {
                    return;
                }
                match picked {
                    Ok(Ok(Some(paths))) => {
                        if let Some(p) = paths.into_iter().next() {
                            this.set_game_folder(p);
                        }
                    }
                    Ok(Err(e)) => this.push_log(format!("Folder picker error: {e}")),
                    _ => {}
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn toggle_wanted(&mut self, id: &str) {
        if let Some(pos) = self.settings.active.wanted.iter().position(|w| w == id) {
            self.settings.active.wanted.remove(pos);
        } else {
            self.settings.active.wanted.push(id.to_string());
        }
        self.settings.save();
    }

    fn is_wanted(&self, id: &str) -> bool {
        self.settings.active.wanted.iter().any(|w| w == id)
    }
}

impl Render for AppState {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let status_line = self.status_line.clone();
        let game_dir = self
            .settings
            .active
            .game_dir
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "not set".into());
        let zoom = self.settings.active.zoom;
        let auto_apply = self.settings.active.auto_apply;
        let busy = self.busy;
        let selected = self.settings.selected_game();
        let can_apply = self
            .status
            .as_ref()
            .is_some_and(|status| !status.game_running)
            && !busy;

        let header = div()
            .flex()
            .flex_col()
            .gap_1()
            .child(
                div()
                    .text_2xl()
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(rgb(TEXT))
                    .child("Path of Exile Mod Manager"),
            )
            .child(
                div()
                    .text_sm()
                    .text_color(rgb(MUTED))
                    .child("Camera zoom, enemy health bars and full minimap for Path of Exile and Path of Exile 2."),
            );

        let app_updates = {
            let mut row = div().flex().flex_wrap().items_center().gap_2().child(
                div()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(format!("App v{}", updates::VERSION)),
            );
            if self.packaged_app {
                let auto_updates = self.settings.auto_update_app;
                let check = button("Check for updates", "check-app-update", cx, |this, _| {
                    this.check_for_update()
                });
                row = row.child(button(
                    if auto_updates {
                        "Auto-update on"
                    } else {
                        "Auto-update off"
                    },
                    "toggle-app-update",
                    cx,
                    |this, _| {
                        this.settings.auto_update_app = !this.settings.auto_update_app;
                        this.settings.save();
                        if this.settings.auto_update_app {
                            this.check_for_update();
                        }
                    },
                ));
                row = match &self.app_update {
                    AppUpdate::Idle => row.child(check),
                    AppUpdate::Checking => row.child("Checking for and downloading updates…"),
                    AppUpdate::Current => row.child(check).child("You’re up to date"),
                    AppUpdate::Ready(update) => row
                        .when(!busy, |row| {
                            row.child(button(
                                "Restart to update",
                                "restart-app-update",
                                cx,
                                |this, cx| {
                                    if this.install_update(true) {
                                        cx.quit();
                                    }
                                },
                            ))
                        })
                        .child(if busy {
                            format!(
                                "{} is ready. Wait for the current game operation.",
                                update.tag
                            )
                        } else if auto_updates {
                            format!("{} installs when you close the app", update.tag)
                        } else {
                            format!("{} is ready", update.tag)
                        }),
                    AppUpdate::Failed(error) => {
                        row.child(check).child(format!("Update failed: {error}"))
                    }
                };
            }
            row.child(button("Releases", "app-releases", cx, |_, cx| {
                cx.open_url(updates::RELEASES_URL);
            }))
            .text_xs()
        };

        let games = div()
            .flex()
            .gap_2()
            .children(GAMES.into_iter().map(|version| {
                let current = selected == version;
                let installed = self
                    .settings
                    .profile(version)
                    .is_some_and(|profile| profile.game_dir.is_some());
                div()
                    .id(version.slug())
                    .flex()
                    .flex_col()
                    .gap_1()
                    .px_3()
                    .py_2()
                    .rounded_md()
                    .border_1()
                    .border_color(rgb(if current { ACCENT } else { BORDER }))
                    .bg(rgb(if current { PANEL_2 } else { PANEL }))
                    .text_sm()
                    .when(!busy, |tab| tab.cursor_pointer())
                    .child(version.display_name())
                    .child(div().text_xs().text_color(rgb(MUTED)).child(if installed {
                        "Install selected"
                    } else {
                        "No install selected"
                    }))
                    .on_click(cx.listener(
                        move |this: &mut AppState, _: &gpui::ClickEvent, _, cx| {
                            this.select_game(version);
                            cx.notify();
                        },
                    ))
            }));

        // game folder row
        let game_row = div()
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .child(
                div()
                    .flex_1()
                    .px_3()
                    .py_2()
                    .bg(rgb(PANEL_2))
                    .border_1()
                    .border_color(rgb(BORDER))
                    .rounded_md()
                    .text_color(rgb(TEXT))
                    .text_sm()
                    .child(game_dir),
            )
            .child(button("Browse...", "browse", cx, |this, cx| {
                this.do_browse(cx)
            }))
            .child(button("Find game", "autodetect", cx, |this, _cx| {
                this.do_autodetect()
            }));

        // mods
        let mut mods_col = div().flex().flex_col().gap_2();
        for id in MODS {
            let st = self.status.as_ref().map(|s| s.state_of(id).clone());
            let (label, color): (String, u32) = match st {
                Some(ModState::Applied) => ("Applied".into(), GREEN),
                Some(ModState::NotApplied) => ("Not applied".into(), RED),
                Some(ModState::Unsupported(ref m)) => (format!("Unavailable: {m}"), AMBER),
                None => ("-".into(), MUTED),
            };
            let checked = self.is_wanted(id);
            let name = patches::display_name(id);
            let desc = patches::description(id);
            mods_col = mods_col.child(
                div()
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_3()
                    .p_3()
                    .bg(rgb(PANEL))
                    .border_1()
                    .border_color(rgb(BORDER))
                    .rounded_md()
                    .child(
                        div()
                            .id(SharedString::from(format!("mod-{id}")))
                            .size(px(18.))
                            .rounded_sm()
                            .border_1()
                            .border_color(rgb(if checked { ACCENT } else { BORDER }))
                            .bg(rgb(if checked { ACCENT } else { PANEL_2 }))
                            .flex()
                            .items_center()
                            .justify_center()
                            .cursor_pointer()
                            .text_color(rgb(0xffffff))
                            .child(if checked { "✓" } else { "" })
                            .on_click(cx.listener({
                                let id = id.to_string();
                                move |this: &mut AppState, _: &gpui::ClickEvent, _w, cx| {
                                    this.toggle_wanted(&id);
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .flex_1()
                            .gap_0p5()
                            .child(
                                div()
                                    .text_color(rgb(TEXT))
                                    .text_sm()
                                    .font_weight(gpui::FontWeight::SEMIBOLD)
                                    .child(name),
                            )
                            .child(div().text_color(rgb(MUTED)).text_xs().child(desc)),
                    )
                    .child(div().text_sm().text_color(rgb(color)).child(label)),
            );
        }

        // options: zoom + auto-apply
        let zoom_row = div()
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .child(div().text_sm().text_color(rgb(TEXT)).child("Camera zoom"))
            .child(round_button("−", "zoom-down", cx, {
                move |this: &mut AppState, cx: &mut Context<AppState>| {
                    this.settings.active.zoom = (this.settings.active.zoom - 0.05).max(1.0);
                    this.settings.save();
                    cx.notify();
                }
            }))
            .child(
                div()
                    .w(px(72.))
                    .text_center()
                    .text_lg()
                    .font_weight(gpui::FontWeight::BOLD)
                    .text_color(rgb(ACCENT))
                    .child(format!("{zoom:.2}x")),
            )
            .child(round_button("+", "zoom-up", cx, {
                move |this: &mut AppState, cx: &mut Context<AppState>| {
                    this.settings.active.zoom = (this.settings.active.zoom + 0.05).min(2.5);
                    this.settings.save();
                    cx.notify();
                }
            }))
            .child(div().flex_1())
            .child(
                div()
                    .id("auto-apply")
                    .flex()
                    .flex_row()
                    .items_center()
                    .gap_2()
                    .cursor_pointer()
                    .child(
                        div()
                            .size(px(18.))
                            .rounded_sm()
                            .border_1()
                            .border_color(rgb(if auto_apply { ACCENT } else { BORDER }))
                            .bg(rgb(if auto_apply { ACCENT } else { PANEL_2 }))
                            .flex()
                            .items_center()
                            .justify_center()
                            .text_color(rgb(0xffffff))
                            .text_xs()
                            .child(if auto_apply { "✓" } else { "" }),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(TEXT))
                            .child("After a game patch, re-apply everything automatically"),
                    )
                    .on_click(
                        cx.listener(|this: &mut AppState, _: &gpui::ClickEvent, _w, cx| {
                            this.settings.active.auto_apply = !this.settings.active.auto_apply;
                            this.settings.save();
                            cx.notify();
                        }),
                    ),
            );

        // action buttons
        let actions = div()
            .flex()
            .flex_row()
            .gap_2()
            .child(
                div()
                    .id("btn-apply")
                    .px_4()
                    .py_2()
                    .rounded_md()
                    .bg(rgb(if can_apply { ACCENT } else { PANEL_2 }))
                    .text_color(rgb(if can_apply { 0xffffff } else { MUTED }))
                    .text_sm()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .cursor_pointer()
                    .child(format!("Apply to {}", selected.display_name()))
                    .on_click(
                        cx.listener(|this: &mut AppState, _: &gpui::ClickEvent, _w, cx| {
                            this.spawn_apply();
                            cx.notify();
                        }),
                    ),
            )
            .child(
                div()
                    .id("btn-reapply")
                    .px_4()
                    .py_2()
                    .rounded_md()
                    .bg(rgb(PANEL_2))
                    .border_1()
                    .border_color(rgb(ACCENT))
                    .text_color(rgb(TEXT))
                    .text_sm()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .cursor_pointer()
                    .child("Re-apply all")
                    .on_click(
                        cx.listener(|this: &mut AppState, _: &gpui::ClickEvent, _w, cx| {
                            this.spawn_reapply();
                            cx.notify();
                        }),
                    ),
            )
            .child(
                div()
                    .id("btn-revert")
                    .px_4()
                    .py_2()
                    .rounded_md()
                    .bg(rgb(PANEL_2))
                    .border_1()
                    .border_color(rgb(BORDER))
                    .text_color(rgb(TEXT))
                    .text_sm()
                    .cursor_pointer()
                    .child("Revert my edits")
                    .on_click(
                        cx.listener(|this: &mut AppState, _: &gpui::ClickEvent, _w, cx| {
                            this.spawn_revert();
                            cx.notify();
                        }),
                    ),
            )
            .child(
                div()
                    .id("btn-refresh")
                    .px_4()
                    .py_2()
                    .rounded_md()
                    .bg(rgb(PANEL_2))
                    .border_1()
                    .border_color(rgb(BORDER))
                    .text_color(rgb(TEXT))
                    .text_sm()
                    .cursor_pointer()
                    .child("Refresh")
                    .on_click(
                        cx.listener(|this: &mut AppState, _: &gpui::ClickEvent, _w, cx| {
                            this.refresh();
                            cx.notify();
                        }),
                    ),
            );

        let performance_row = div()
            .flex()
            .flex_wrap()
            .items_center()
            .gap_2()
            .child(div().text_sm().child("Max Performance"))
            .child(button("Preview", "perf-preview", cx, |this, _| {
                this.spawn_performance(performance::Action::Preview)
            }))
            .child(button("Apply preset", "perf-apply", cx, |this, _| {
                this.spawn_performance(performance::Action::Apply)
            }))
            .child(button("Restore settings", "perf-restore", cx, |this, _| {
                this.spawn_performance(performance::Action::Restore)
            }))
            .child(div().text_xs().text_color(rgb(MUTED)).child(
                "Lowers graphics quality and mutes game audio. Keeps your loot filter volume.",
            ));

        // log
        let log_lines = self
            .logs
            .get(&selected)
            .map_or(&[][..], Vec::as_slice)
            .iter()
            .rev()
            .take(60)
            .rev()
            .map(|l| div().text_xs().text_color(rgb(MUTED)).child(l.clone()))
            .collect::<Vec<_>>();
        let log_panel = div()
            .id("log-scroll")
            .flex()
            .flex_col()
            .gap_0p5()
            .p_3()
            .flex_1()
            .min_h(px(120.))
            .overflow_scroll()
            .bg(rgb(PANEL))
            .border_1()
            .border_color(rgb(BORDER))
            .rounded_md()
            .children(log_lines);

        div()
            .id("main-scroll")
            .size_full()
            .overflow_y_scroll()
            .flex()
            .flex_col()
            .gap_3()
            .p_5()
            .bg(rgb(BG))
            .text_color(rgb(TEXT))
            .child(header)
            .child(app_updates)
            .child(games)
            .child(game_row)
            .child(mods_col)
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap_2()
                    .p_3()
                    .bg(rgb(PANEL))
                    .border_1()
                    .border_color(rgb(BORDER))
                    .rounded_md()
                    .child(zoom_row),
            )
            .child(actions)
            .child(performance_row)
            .child(div().text_xs().text_color(rgb(MUTED)).child(status_line))
            .child(log_panel)
    }
}

fn button(
    label: &'static str,
    id: &'static str,
    cx: &Context<AppState>,
    f: impl Fn(&mut AppState, &mut Context<AppState>) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .px_3()
        .py_2()
        .rounded_md()
        .bg(rgb(PANEL_2))
        .border_1()
        .border_color(rgb(BORDER))
        .text_color(rgb(TEXT))
        .text_sm()
        .cursor_pointer()
        .child(label)
        .on_click(cx.listener(move |this, _: &gpui::ClickEvent, _w, cx| {
            f(this, cx);
            cx.notify();
        }))
}

fn round_button(
    label: &'static str,
    id: &'static str,
    cx: &Context<AppState>,
    f: impl Fn(&mut AppState, &mut Context<AppState>) + 'static,
) -> impl IntoElement {
    div()
        .id(id)
        .size(px(28.))
        .rounded_md()
        .bg(rgb(PANEL_2))
        .border_1()
        .border_color(rgb(BORDER))
        .text_color(rgb(TEXT))
        .flex()
        .items_center()
        .justify_center()
        .cursor_pointer()
        .child(label)
        .on_click(cx.listener(move |this, _: &gpui::ClickEvent, _w, cx| {
            f(this, cx);
            cx.notify();
        }))
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    if updates::handle_startup(&args) {
        return;
    }
    if poe_mod_manager::cli::wants_cli(&args) {
        #[cfg(windows)]
        poe_mod_manager::cli::attach_parent_console();
        std::process::exit(poe_mod_manager::cli::run(&args));
    }

    application().run(|cx: &mut App| {
        let bounds = Bounds::centered(None, size(px(940.), px(880.)), cx);
        cx.on_window_closed(|cx, _| {
            if cx.windows().is_empty() {
                cx.quit();
            }
        })
        .detach();

        cx.open_window(
            WindowOptions {
                window_bounds: Some(WindowBounds::Windowed(bounds)),
                titlebar: Some(gpui::TitlebarOptions {
                    title: Some("Path of Exile Mod Manager".into()),
                    ..Default::default()
                }),
                ..Default::default()
            },
            |window, cx| {
                let state = AppState::new();
                let state = cx.new(|cx| {
                    let mut s = state;
                    s.refresh();
                    if s.settings.auto_update_app && s.packaged_app {
                        s.check_for_update();
                    }
                    // poll worker messages every 200 ms, re-inspect the game every 2 s
                    cx.spawn(async move |this, cx| {
                        let mut n = 0u32;
                        loop {
                            cx.background_executor()
                                .timer(Duration::from_millis(200))
                                .await;
                            n += 1;
                            let _ = this.update(cx, |this: &mut AppState, cx| {
                                let was_busy = this.busy;
                                this.poll_work();
                                if n % 10 == 0 || (was_busy && !this.busy) {
                                    this.refresh();
                                }
                                cx.notify();
                            });
                        }
                    })
                    .detach();
                    s
                });
                let weak = state.downgrade();
                window.on_window_should_close(cx, move |_, cx| {
                    weak.update(cx, |state, cx| {
                        let close = state.can_close();
                        if !close {
                            cx.notify();
                        }
                        close
                    })
                    .unwrap_or(true)
                });
                state
            },
        )
        .detach();
        cx.activate(true);
    });
}
