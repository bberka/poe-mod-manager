//! Path of Exile Mod Manager - GPUI front-end, black dark theme.
//!
//! Engine: `poe2_mod_manager` library (same crate as the CLI/Win32 binary).
//! `--cli ...` is handled by the shared command line in the library.

#![cfg_attr(not(debug_assertions), windows_subsystem = "windows")]

use gpui::{
    App, Bounds, Context, PathPromptOptions, SharedString, Window, WindowBounds, WindowOptions,
    div, prelude::*, px, rgb, size,
};
use gpui_platform::application;
use poe2_mod_manager::game::{self, Settings};
use poe2_mod_manager::ops::{self, ModState, Status};
use poe2_mod_manager::patches;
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

enum WorkMsg {
    Line(String),
    Done(String),
}

struct AppState {
    settings: Settings,
    game_dir: Option<PathBuf>,
    status: Option<Status>,
    status_line: String,
    log: Vec<SharedString>,
    busy: bool,
    last_auto_key: String,
    tx: Sender<WorkMsg>,
    rx: Receiver<WorkMsg>,
}

impl AppState {
    fn new() -> Self {
        let settings = Settings::load();
        let game_dir = game::find_game_dir();
        let (tx, rx) = mpsc::channel();
        Self {
            settings,
            game_dir,
            status: None,
            status_line: String::new(),
            log: Vec::new(),
            busy: false,
            last_auto_key: String::new(),
            tx,
            rx,
        }
    }

    fn push_log(&mut self, msg: impl Into<String>) {
        let s: String = msg.into();
        self.log.push(SharedString::from(s));
        if self.log.len() > 500 {
            self.log.drain(0..100);
        }
    }

    fn refresh(&mut self) {
        let Some(dir) = self.game_dir.clone() else {
            self.status = None;
            self.status_line = "No game folder selected. Use Browse to select your install.".into();
            return;
        };
        match ops::inspect(&dir) {
            Ok(st) => {
                let running = st.game_running;
                self.status_line = format!(
                    "{} | {} | {}",
                    st.version.display_name(),
                    dir.display(),
                    if running { "game is running" } else { "game is closed" }
                );
                if self.settings.auto_apply && !running && !self.busy {
                    let key = format!(
                        "{:?}|{:?}|{:?}|{:?}",
                        st.forcezoom, st.monsterhp, st.minimapreveal, st.index_mtime
                    );
                    // What the tool last applied (not the current UI state).
                    let profile = ops::replay_profile(&dir);
                    let needs = profile
                        .mods
                        .iter()
                        .any(|id| !matches!(st.state_of(id), ModState::Applied));
                    if needs && key != self.last_auto_key {
                        self.last_auto_key = key;
                        self.push_log(format!(
                            "Game files changed - re-applying {} mod(s) at zoom {}x...",
                            profile.mods.len(),
                            profile.zoom
                        ));
                        self.spawn_reapply();
                        return;
                    }
                }
                self.status = Some(st);
            }
            Err(e) => {
                self.status = None;
                self.status_line = format!("Error reading game: {e}");
            }
        }
    }

    fn sync_settings(&mut self) {
        if let Some(d) = &self.game_dir {
            self.settings.game_dir = Some(d.display().to_string());
        }
        self.settings.save();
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
            }
        }
    }

    fn spawn_apply(&mut self) {
        if self.busy {
            return;
        }
        let Some(dir) = self.game_dir.clone() else {
            self.push_log("No game folder selected.");
            return;
        };
        self.sync_settings();
        self.busy = true;
        self.last_auto_key.clear();
        let wanted = self.settings.wanted.clone();
        let zoom = self.settings.zoom;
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
        if self.busy {
            return;
        }
        let Some(dir) = self.game_dir.clone() else {
            self.push_log("No game folder selected.");
            return;
        };
        self.busy = true;
        self.last_auto_key.clear();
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
        if self.busy {
            return;
        }
        let Some(dir) = self.game_dir.clone() else {
            return;
        };
        self.busy = true;
        self.last_auto_key.clear();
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

    fn do_autodetect(&mut self) {
        match game::auto_detect() {
            Some(p) => {
                self.push_log(format!("Found game at {}", p.display()));
                self.game_dir = Some(p);
                self.sync_settings();
                self.refresh();
            }
            None => {
                self.status_line =
                    "Could not find Path of Exile. Use Browse to pick the game folder.".into()
            }
        }
    }

    fn do_browse(&mut self, cx: &mut Context<Self>) {
        let rx = cx.prompt_for_paths(PathPromptOptions {
            files: false,
            directories: true,
            multiple: false,
            prompt: None,
        });
        cx.spawn(async move |this, cx| {
            let picked = rx.await;
            let _ = this.update(cx, |this: &mut AppState, cx| {
                match picked {
                    Ok(Ok(Some(paths))) => {
                        if let Some(p) = paths.into_iter().next() {
                            match game::validate_game_dir(&p) {
                                Ok(()) => {
                                    this.game_dir = Some(p.clone());
                                    this.push_log(format!("Game folder: {}", p.display()));
                                    this.sync_settings();
                                    this.refresh();
                                }
                                Err(e) => this.push_log(format!("{e}")),
                            }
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
        if let Some(pos) = self.settings.wanted.iter().position(|w| w == id) {
            self.settings.wanted.remove(pos);
        } else {
            self.settings.wanted.push(id.to_string());
        }
        self.sync_settings();
    }

    fn is_wanted(&self, id: &str) -> bool {
        self.settings.wanted.iter().any(|w| w == id)
    }
}

impl Render for AppState {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let status_line = self.status_line.clone();
        let game_dir = self
            .game_dir
            .as_ref()
            .map(|p| p.display().to_string())
            .unwrap_or_else(|| "not set".into());
        let zoom = self.settings.zoom;
        let auto_apply = self.settings.auto_apply;
        let busy = self.busy;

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
                            .child(if checked { "âœ“" } else { "" })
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
                            .child(
                                div()
                                    .text_color(rgb(MUTED))
                                    .text_xs()
                                    .child(desc),
                            ),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(color))
                            .child(label),
                    ),
            );
        }

        // options: zoom + auto-apply
        let zoom_row = div()
            .flex()
            .flex_row()
            .items_center()
            .gap_2()
            .child(div().text_sm().text_color(rgb(TEXT)).child("Camera zoom"))
            .child(round_button("âˆ’", "zoom-down", cx, {
                move |this: &mut AppState, cx: &mut Context<AppState>| {
                    this.settings.zoom = (this.settings.zoom - 0.05).max(1.0);
                    this.sync_settings();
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
                    this.settings.zoom = (this.settings.zoom + 0.05).min(2.5);
                    this.sync_settings();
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
                            .child(if auto_apply { "âœ“" } else { "" }),
                    )
                    .child(
                        div()
                            .text_sm()
                            .text_color(rgb(TEXT))
                            .child("After a game patch, re-apply everything automatically"),
                    )
                    .on_click(cx.listener(|this: &mut AppState, _: &gpui::ClickEvent, _w, cx| {
                        this.settings.auto_apply = !this.settings.auto_apply;
                        this.sync_settings();
                        cx.notify();
                    })),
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
                    .bg(rgb(if busy { PANEL_2 } else { ACCENT }))
                    .text_color(rgb(if busy { MUTED } else { 0xffffff }))
                    .text_sm()
                    .font_weight(gpui::FontWeight::SEMIBOLD)
                    .cursor_pointer()
                    .child("Apply mods")
                    .on_click(cx.listener(|this: &mut AppState, _: &gpui::ClickEvent, _w, cx| {
                        this.spawn_apply();
                        cx.notify();
                    })),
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
                    .on_click(cx.listener(|this: &mut AppState, _: &gpui::ClickEvent, _w, cx| {
                        this.spawn_reapply();
                        cx.notify();
                    })),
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
                    .on_click(cx.listener(|this: &mut AppState, _: &gpui::ClickEvent, _w, cx| {
                        this.spawn_revert();
                        cx.notify();
                    })),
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
                    .on_click(cx.listener(|this: &mut AppState, _: &gpui::ClickEvent, _w, cx| {
                        this.refresh();
                        cx.notify();
                    })),
            );

        // log
        let log_lines = self
            .log
            .iter()
            .rev()
            .take(60)
            .rev()
            .map(|l| {
                div()
                    .text_xs()
                    .text_color(rgb(MUTED))
                    .child(l.clone())
            })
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
            .size_full()
            .flex()
            .flex_col()
            .gap_3()
            .p_5()
            .bg(rgb(BG))
            .text_color(rgb(TEXT))
            .child(header)
            .child(div().text_xs().text_color(rgb(MUTED)).child("Game folder (Path of Exile or Path of Exile 2)"))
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
    if poe2_mod_manager::cli::wants_cli(&args) {
        #[cfg(windows)]
        poe2_mod_manager::cli::attach_parent_console();
        std::process::exit(poe2_mod_manager::cli::run(&args));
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
            |_window, cx| {
                let state = AppState::new();
                cx.new(|cx| {
                    let mut s = state;
                    s.refresh();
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
                })
            },
        )
        .detach();
        cx.activate(true);
    });
}
