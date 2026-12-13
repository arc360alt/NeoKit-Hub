//! The hub window: the app list, Settings and About.

use crate::{
    assets, launch,
    theme::Colors,
    ui::{self, btn, button, icon, icon_btn, Variant},
};
use futures::{channel::mpsc, StreamExt};
use gpui::{
    div, prelude::*, px, svg, Context, Decorations, ElementId, FontWeight, MouseButton,
    Pixels, Point, ResizeEdge, SharedString, Size, Task, Window,
};
use neokit_core::{
    desktop, format_bytes,
    packs::{self, InstalledPack, Phase, Progress, RemotePack},
    paths,
    registry,
    settings::{Settings, Theme},
    AppEntry, Registry,
};
use std::{collections::HashMap, process::Child, time::Duration};

#[derive(Clone, Copy, PartialEq)]
pub enum Page {
    Apps,
    Settings,
    About,
}

enum Job {
    Installing(Progress),
    Removing,
}

struct Installed {
    info: InstalledPack,
    size: u64,
}

pub struct Hub {
    registry: Registry,
    settings: Settings,
    page: Page,
    installed: HashMap<String, Installed>,
    /// Latest versions from the app list, once it has been fetched.
    available: HashMap<String, RemotePack>,
    list_error: Option<String>,
    checking: bool,
    jobs: HashMap<String, Job>,
    confirm_remove: Option<String>,
    /// App processes started from this hub.
    running: HashMap<String, Vec<Child>>,
    toast: Option<(SharedString, bool)>,
    _toast_timer: Option<Task<()>>,
    _poll: Task<()>,
}

fn id(prefix: &str, app: &str) -> ElementId {
    ElementId::Name(SharedString::from(format!("{prefix}-{app}")))
}

fn logo_text(entry: &AppEntry) -> String {
    assets::file(&entry.logo)
        .map(|b| String::from_utf8_lossy(b).into_owned())
        .unwrap_or_default()
}

impl Hub {
    pub fn new(window: &mut Window, cx: &mut Context<Self>) -> Self {
        let registry = Registry::load();
        packs::clean_leftovers();
        let installed = registry
            .apps
            .iter()
            .filter_map(|a| {
                packs::installed(&a.id).map(|info| {
                    (a.id.clone(), Installed { info, size: packs::disk_size(&a.id) })
                })
            })
            .collect::<HashMap<_, _>>();

        // Menu entries point at this executable; refresh them in case it moved.
        let entries: Vec<(AppEntry, String)> = registry
            .apps
            .iter()
            .filter(|a| installed.contains_key(&a.id))
            .map(|a| (a.clone(), logo_text(a)))
            .collect();
        cx.background_executor()
            .spawn(async move {
                for (entry, logo) in entries {
                    let _ = desktop::install(&entry, &logo);
                }
            })
            .detach();

        cx.observe_window_appearance(window, |_, _, cx| cx.notify()).detach();

        // Notice when apps started from here are closed.
        let poll = cx.spawn(async move |this, cx| loop {
            cx.background_executor().timer(Duration::from_millis(1500)).await;
            if this.update(cx, |this, cx| this.reap(cx)).is_err() {
                break;
            }
        });

        let mut hub = Self {
            registry,
            settings: Settings::load(),
            page: Page::Apps,
            installed,
            available: HashMap::new(),
            list_error: None,
            checking: false,
            jobs: HashMap::new(),
            confirm_remove: None,
            running: HashMap::new(),
            toast: None,
            _toast_timer: None,
            _poll: poll,
        };
        hub.check(true, cx);
        hub
    }

    // ---- actions -------------------------------------------------------

    /// Fetches the app list. With `auto`, then updates installed apps if allowed.
    fn check(&mut self, auto: bool, cx: &mut Context<Self>) {
        if self.checking {
            return;
        }
        self.checking = true;
        cx.notify();
        let url = self.settings.manifest_url(&self.registry);
        let apps = self.registry.apps.clone();
        cx.spawn(async move |this, cx| {
            // Web apps come from the pack list, native ones from their GitHub releases.
            let (list, error) = cx
                .background_executor()
                .spawn(async move { packs::fetch_available(&url, &apps) })
                .await;
            this.update(cx, |this, cx| {
                this.checking = false;
                this.list_error = error;
                // Keep what an earlier check found for anything this one couldn't reach.
                for (id, pack) in list {
                    this.available.insert(id, pack);
                }
                if auto && this.settings.auto_update {
                    let updates: Vec<String> = this
                        .installed
                        .keys()
                        .filter(|id| this.update_available(id) && !this.is_running(id))
                        .cloned()
                        .collect();
                    for id in updates {
                        this.install(id, cx);
                    }
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn install(&mut self, id: String, cx: &mut Context<Self>) {
        let (Some(pack), Some(entry)) = (self.available.get(&id).cloned(), self.registry.app(&id).cloned())
        else {
            return;
        };
        if self.jobs.contains_key(&id) {
            return;
        }
        self.jobs.insert(
            id.clone(),
            Job::Installing(Progress { phase: Phase::Downloading, received: 0, total: pack.size }),
        );
        cx.notify();

        let (tx, mut rx) = mpsc::unbounded::<Progress>();
        let logo = logo_text(&entry);
        let work_id = id.clone();
        let work_entry = entry.clone();
        let work = cx.background_executor().spawn(async move {
            let info = packs::install(&work_id, &pack, |p| {
                let _ = tx.unbounded_send(p);
            })?;
            if let Err(e) = desktop::install(&work_entry, &logo) {
                eprintln!("neokit: couldn't add {} to the app menu: {e}", work_entry.name);
            }
            anyhow::Ok(Installed { info, size: packs::disk_size(&work_id) })
        });

        cx.spawn(async move |this, cx| {
            // The sender lives in the job, so this ends when the job does.
            while let Some(p) = rx.next().await {
                let alive = this.update(cx, |this, cx| {
                    this.jobs.insert(id.clone(), Job::Installing(p));
                    cx.notify();
                });
                if alive.is_err() {
                    return;
                }
            }
            let result = work.await;
            this.update(cx, |this, cx| {
                this.jobs.remove(&id);
                match result {
                    Ok(installed) => {
                        let updated = this.installed.contains_key(&id);
                        this.installed.insert(id.clone(), installed);
                        let msg = if updated {
                            format!("{} is up to date", entry.name)
                        } else {
                            format!("{} is installed. It's in your app menu too.", entry.name)
                        };
                        this.show_toast(msg, false, cx);
                    }
                    Err(e) => this.show_toast(format!("Couldn't install {}: {e}", entry.name), true, cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn remove(&mut self, id: String, cx: &mut Context<Self>) {
        self.confirm_remove = None;
        let name = self.name(&id);
        if self.is_running(&id) {
            self.show_toast(format!("Close {name} first, then remove it."), true, cx);
            return;
        }
        self.jobs.insert(id.clone(), Job::Removing);
        cx.notify();
        let work_id = id.clone();
        let work = cx
            .background_executor()
            .spawn(async move { packs::uninstall(&work_id, true) });
        cx.spawn(async move |this, cx| {
            let result = work.await;
            this.update(cx, |this, cx| {
                this.jobs.remove(&id);
                match result {
                    Ok(()) => {
                        this.installed.remove(&id);
                        this.show_toast(format!("{name} was removed. Your projects were kept."), false, cx);
                    }
                    Err(e) => this.show_toast(format!("Couldn't remove {name}: {e}"), true, cx),
                }
                cx.notify();
            })
            .ok();
        })
        .detach();
    }

    fn open(&mut self, id: &str, window: &mut Window, cx: &mut Context<Self>) {
        self.open_at(id, None, window, cx)
    }

    fn open_at(&mut self, id: &str, path: Option<&str>, window: &mut Window, cx: &mut Context<Self>) {
        match launch::start(id, path) {
            Ok(child) => {
                self.running.entry(id.to_string()).or_default().push(child);
                if self.settings.close_hub_on_launch {
                    window.remove_window();
                }
            }
            Err(e) => self.show_toast(e, true, cx),
        }
        cx.notify();
    }

    fn reap(&mut self, cx: &mut Context<Self>) {
        let before: usize = self.running.values().map(Vec::len).sum();
        for children in self.running.values_mut() {
            children.retain_mut(|c| matches!(c.try_wait(), Ok(None)));
        }
        self.running.retain(|_, c| !c.is_empty());
        let after: usize = self.running.values().map(Vec::len).sum();
        if before != after {
            cx.notify();
        }
    }

    fn save_settings(&mut self, cx: &mut Context<Self>) {
        if let Err(e) = self.settings.save() {
            self.show_toast(format!("Couldn't save settings: {e}"), true, cx);
        }
        cx.notify();
    }

    fn show_toast(&mut self, message: impl Into<SharedString>, error: bool, cx: &mut Context<Self>) {
        self.toast = Some((message.into(), error));
        self._toast_timer = Some(cx.spawn(async move |this, cx| {
            cx.background_executor().timer(Duration::from_secs(6)).await;
            this.update(cx, |this, cx| {
                this.toast = None;
                cx.notify();
            })
            .ok();
        }));
        cx.notify();
    }

    // ---- queries -------------------------------------------------------

    fn is_running(&self, id: &str) -> bool {
        self.running.get(id).is_some_and(|c| !c.is_empty())
    }

    fn update_available(&self, id: &str) -> bool {
        matches!(
            (self.installed.get(id), self.available.get(id)),
            (Some(i), Some(a)) if i.info.version != a.version
        )
    }

    fn name(&self, id: &str) -> String {
        self.registry.app(id).map(|a| a.name.clone()).unwrap_or_else(|| id.to_string())
    }

    // ---- layout --------------------------------------------------------

    fn sidebar(&self, c: &Colors, client: bool, cx: &mut Context<Self>) -> impl IntoElement {
        let nav = [
            (Page::Apps, "Apps", "apps"),
            (Page::Settings, "Settings", "settings"),
            (Page::About, "About", "info"),
        ];
        let installed: Vec<&AppEntry> = self
            .registry
            .apps
            .iter()
            .filter(|a| self.installed.contains_key(&a.id))
            .collect();

        div()
            .w(px(240.))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .bg(c.sidebar)
            .border_r_1()
            .border_color(c.border)
            .child(drag_strip(if client { 22. } else { 14. }, client))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(10.))
                    .px(px(20.))
                    .pb(px(22.))
                    .child(svg().path("logos/neokit.svg").size(px(26.)).text_color(c.foreground))
                    .child(div().text_size(px(18.)).font_weight(FontWeight::BOLD).child("NeoKit"))
                    .child(
                        div()
                            .mt(px(2.))
                            .text_size(px(14.))
                            .font_weight(FontWeight::MEDIUM)
                            .text_color(c.muted_foreground)
                            .child("Hub"),
                    ),
            )
            .child(div().flex().flex_col().gap(px(2.)).px(px(12.)).children(nav.map(
                |(page, label, icon_name)| {
                    let active = self.page == page;
                    div()
                        .id(label)
                        .h(px(36.))
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .px(px(12.))
                        .rounded(px(8.))
                        .cursor_pointer()
                        .text_size(px(13.5))
                        .font_weight(FontWeight::MEDIUM)
                        .when(active, |d| d.bg(c.accent).text_color(c.foreground))
                        .when(!active, |d| {
                            d.text_color(c.muted_foreground)
                                .hover(|s| s.bg(c.accent.opacity(0.6)))
                        })
                        .child(icon(icon_name, 18., if active { c.foreground } else { c.muted_foreground }))
                        .child(label)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            this.page = page;
                            this.confirm_remove = None;
                            cx.notify();
                        }))
                },
            )))
            .child(
                div()
                    .mt(px(28.))
                    .px(px(24.))
                    .pb(px(8.))
                    .text_size(px(11.))
                    .font_weight(FontWeight::MEDIUM)
                    .text_color(c.muted_foreground)
                    .child("INSTALLED"),
            )
            .child(
                div()
                    .flex()
                    .flex_col()
                    .gap(px(2.))
                    .px(px(12.))
                    .when(installed.is_empty(), |d| {
                        d.child(
                            div()
                                .px(px(12.))
                                .text_size(px(12.5))
                                .text_color(c.muted_foreground)
                                .child("Apps you install appear here."),
                        )
                    })
                    .children(installed.into_iter().map(|entry| {
                        let app_id = entry.id.clone();
                        let running = self.is_running(&entry.id);
                        div()
                            .id(id("quick", &entry.id))
                            .h(px(40.))
                            .flex()
                            .items_center()
                            .gap(px(12.))
                            .px(px(8.))
                            .rounded(px(8.))
                            .cursor_pointer()
                            .hover(|s| s.bg(c.accent.opacity(0.6)))
                            .child(ui::logo_tile(&entry.logo, 28., c))
                            .child(
                                div()
                                    .flex_1()
                                    .text_size(px(13.5))
                                    .font_weight(FontWeight::MEDIUM)
                                    .child(entry.name.clone()),
                            )
                            .when(running, |d| d.child(div().mr(px(4.)).child(ui::dot(c.primary))))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.open(&app_id, window, cx)
                            }))
                    })),
            )
            .child(
                div().mt_auto().p(px(16.)).child(
                    div()
                        .id("github")
                        .flex()
                        .items_center()
                        .gap(px(12.))
                        .p(px(12.))
                        .rounded(px(10.))
                        .border_1()
                        .border_color(c.border)
                        .cursor_pointer()
                        .hover(|s| s.bg(c.accent.opacity(0.6)))
                        .child(icon("github", 18., c.foreground))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .font_weight(FontWeight::MEDIUM)
                                        .child("Free & open source"),
                                )
                                .child(
                                    div()
                                        .text_size(px(12.))
                                        .text_color(c.muted_foreground)
                                        .child("Star NeoKit on GitHub"),
                                ),
                        )
                        .on_click(|_, _, cx| cx.open_url("https://github.com/arc360alt/NeoKit")),
                ),
            )
    }

    fn apps_page(&self, window: &Window, c: &Colors, cx: &mut Context<Self>) -> impl IntoElement {
        let width = window.viewport_size().width - px(240. + 80.);
        let cols: usize = if width > px(980.) {
            3
        } else if width > px(640.) {
            2
        } else {
            1
        };
        let open_count = self.running.len();
        let missing: Vec<String> = self
            .registry
            .apps
            .iter()
            .filter(|a| {
                !self.installed.contains_key(&a.id)
                    && self.available.contains_key(&a.id)
                    && !self.jobs.contains_key(&a.id)
            })
            .map(|a| a.id.clone())
            .collect();

        let (title, subtitle) = if self.installed.is_empty() {
            (
                "Welcome to NeoKit",
                "Install an app to get started. Everything is free, forever, and runs on this computer.".to_string(),
            )
        } else if open_count > 0 {
            (
                "Your apps",
                format!(
                    "{open_count} {} open. Pick up where you left off.",
                    if open_count == 1 { "app is" } else { "apps are" }
                ),
            )
        } else {
            ("Your apps", "Pick an app to start creating.".to_string())
        };

        page_column(1120.)
            .child(header(title, &subtitle, c))
            .when_some(self.list_error.clone(), |d, err| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .justify_between()
                        .gap(px(16.))
                        .px(px(18.))
                        .py(px(12.))
                        .rounded(px(10.))
                        .border_1()
                        .border_color(c.border)
                        .child(
                            div()
                                .flex_1()
                                .text_size(px(13.))
                                .text_color(c.caution)
                                .child(format!("Couldn't get the list of apps to install: {err}")),
                        )
                        .child(
                            button("retry", btn(Variant::Outline, "Try again").icon("refresh"), c)
                                .on_click(cx.listener(|this, _, _, cx| this.check(false, cx))),
                        ),
                )
            })
            .when(missing.len() > 1, |d| {
                let size: u64 = missing.iter().filter_map(|id| self.available.get(id)).map(|p| p.size).sum();
                let names: Vec<String> = missing.iter().map(|id| self.name(id)).collect();
                let list = match names.split_last() {
                    Some((last, rest)) if !rest.is_empty() => format!("{} and {last}", rest.join(", ")),
                    _ => names.join(""),
                };
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(20.))
                        .px(px(24.))
                        .py(px(20.))
                        .rounded(px(12.))
                        .border_1()
                        .border_color(c.border)
                        .child(
                            div()
                                .size(px(44.))
                                .flex_none()
                                .rounded(px(10.))
                                .bg(c.primary.opacity(0.15))
                                .flex()
                                .items_center()
                                .justify_center()
                                .child(icon("airplane", 22., c.primary)),
                        )
                        .child(
                            div()
                                .flex_1()
                                .min_w(px(0.))
                                .flex()
                                .flex_col()
                                .gap(px(2.))
                                .child(div().font_weight(FontWeight::SEMIBOLD).child("Install once, edit anywhere"))
                                .child(div().text_size(px(13.)).text_color(c.muted_foreground).child(format!(
                                    "Install {list} on this {}. They run without an internet connection. {} download.",
                                    neokit_core::registry::device_name(),
                                    format_bytes(size)
                                ))),
                        )
                        .child(
                            button("install-all", btn(Variant::Primary, "Install all").icon("download").large(), c)
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    for id in missing.clone() {
                                        this.install(id, cx);
                                    }
                                })),
                        ),
                )
            })
            .children(self.registry.apps.chunks(cols).map(|row| {
                // Rows of equal-width cards; a short last row keeps the same widths.
                div()
                    .flex()
                    .gap(px(20.))
                    .children(row.iter().map(|entry| {
                        div().flex_1().min_w(px(0.)).flex().child(self.app_card(entry, c, cx))
                    }))
                    .children((row.len()..cols).map(|_| div().flex_1()))
            }))
            .child(
                div()
                    .flex()
                    .when(cols == 1, |d| d.flex_col())
                    .gap(px(20.))
                    .child(fact(
                        "lock",
                        "Your work stays on this computer",
                        "Projects, photos and boards are saved on your device by each app. Nothing is uploaded unless you turn on sync yourself.",
                        c,
                    ))
                    .child(fact(
                        "drive",
                        "Real apps, no browser needed",
                        "Installed apps run on their own built-in engine, so they work offline and behave the same on every system.",
                        c,
                    )),
            )
    }

    fn app_card(&self, entry: &AppEntry, c: &Colors, cx: &mut Context<Self>) -> impl IntoElement {
        let app = entry.id.clone();
        let installed = self.installed.get(&entry.id);
        let available = self.available.get(&entry.id);
        let running = self.is_running(&entry.id);
        let job = self.jobs.get(&entry.id);

        let status = match (installed, available) {
            (Some(i), _) => format!("Installed · {} · version {}", format_bytes(i.size), i.info.version),
            (None, Some(p)) => format!("{} download", format_bytes(p.size)),
            (None, _) if !entry.supported_here() => format!("Not available for {} yet", registry::device_name()),
            (None, None) if self.checking => "Checking for downloads…".into(),
            (None, None) => "Not available to install yet".into(),
        };

        let footer: gpui::AnyElement = if let Some(job) = job {
            match job {
                Job::Installing(p) => {
                    let label = match p.phase {
                        Phase::Downloading if p.total > 0 => format!(
                            "Downloading… {} of {}",
                            format_bytes(p.received),
                            format_bytes(p.total)
                        ),
                        Phase::Downloading => "Downloading…".into(),
                        Phase::Verifying => "Checking the download…".into(),
                        Phase::Installing => "Installing…".into(),
                    };
                    let fraction = match p.phase {
                        Phase::Downloading if p.total > 0 => p.received as f32 / p.total as f32 * 0.9,
                        Phase::Downloading => 0.05,
                        Phase::Verifying => 0.92,
                        Phase::Installing => 0.96,
                    };
                    div()
                        .flex()
                        .flex_col()
                        .gap(px(8.))
                        .child(div().text_size(px(12.5)).text_color(c.muted_foreground).child(label))
                        .child(ui::progress_bar(fraction, c))
                        .into_any_element()
                }
                Job::Removing => div()
                    .text_size(px(12.5))
                    .text_color(c.muted_foreground)
                    .child("Removing…")
                    .into_any_element(),
            }
        } else if self.confirm_remove.as_deref() == Some(&entry.id) {
            let b = app.clone();
            div()
                .flex()
                .items_center()
                .gap(px(8.))
                .child(
                    div()
                        .flex_1()
                        .text_size(px(12.5))
                        .text_color(c.muted_foreground)
                        .child(format!("Remove {}? Your projects are kept.", entry.name)),
                )
                .child(
                    button(id("cancel", &app), btn(Variant::Ghost, "Cancel"), c).on_click(cx.listener(
                        |this, _, _, cx| {
                            this.confirm_remove = None;
                            cx.notify();
                        },
                    )),
                )
                .child(
                    button(id("confirm-remove", &app), btn(Variant::Destructive, "Remove"), c)
                        .on_click(cx.listener(move |this, _, _, cx| this.remove(b.clone(), cx))),
                )
                .into_any_element()
        } else if installed.is_some() {
            let update = self.update_available(&entry.id);
            let (open_id, update_id, remove_id) = (app.clone(), app.clone(), app.clone());
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap(px(8.))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(7.))
                        .text_size(px(12.5))
                        .text_color(c.muted_foreground)
                        .child(ui::dot(if running { c.primary } else { c.constructive }))
                        .child(if running { "Open" } else if update { "Update available" } else { "Ready" }),
                )
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap(px(8.))
                        .child(
                            button(id("remove", &app), icon_btn(Variant::Ghost, "trash"), c)
                                .tooltip(move |_, cx| cx.new(|_| Tip("Remove")).into())
                                .on_click(cx.listener(move |this, _, _, cx| {
                                    this.confirm_remove = Some(remove_id.clone());
                                    cx.notify();
                                })),
                        )
                        .when(update, |d| {
                            d.child(
                                button(id("update", &app), btn(Variant::Secondary, "Update").icon("download"), c)
                                    .on_click(cx.listener(move |this, _, _, cx| {
                                        this.install(update_id.clone(), cx)
                                    })),
                            )
                        })
                        .child(
                            button(id("open", &app), btn(Variant::Primary, "Open").icon("arrow-right"), c)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.open(&open_id, window, cx)
                                })),
                        ),
                )
                .into_any_element()
        } else {
            let install_id = app.clone();
            div()
                .flex()
                .items_center()
                .justify_end()
                .child(
                    button(
                        id("install", &app),
                        btn(Variant::Primary, "Install").icon("download").disabled(available.is_none()),
                        c,
                    )
                    .when(available.is_some(), |b| {
                        b.on_click(cx.listener(move |this, _, _, cx| this.install(install_id.clone(), cx)))
                    }),
                )
                .into_any_element()
        };

        let hero_app = app.clone();
        div()
            .flex_1()
            .min_w(px(0.))
            .flex()
            .flex_col()
            .rounded(px(12.))
            .border_1()
            .border_color(c.border)
            .bg(c.card)
            .overflow_hidden()
            .child(
                div()
                    .id(id("hero", &app))
                    .m(px(16.))
                    .mb(px(0.))
                    .h(px(140.))
                    .rounded(px(10.))
                    .border_1()
                    .border_color(c.border)
                    .bg(c.background)
                    .flex()
                    .flex_col()
                    .items_center()
                    .justify_center()
                    .gap(px(12.))
                    .child(ui::logo_tile(&entry.logo, 56., c))
                    .child(
                        div()
                            .text_size(px(22.))
                            .font_weight(FontWeight::BOLD)
                            .child(entry.kind.clone()),
                    )
                    .when(installed.is_some() && job.is_none(), |d| {
                        d.cursor_pointer()
                            .hover(|s| s.bg(c.primary.opacity(0.05)))
                            .on_click(cx.listener(move |this, _, window, cx| {
                                this.open(&hero_app, window, cx)
                            }))
                    }),
            )
            .child(
                div()
                    .flex()
                    .items_start()
                    .justify_between()
                    .gap(px(12.))
                    .px(px(20.))
                    .pt(px(16.))
                    .child(
                        div()
                            .flex()
                            .flex_col()
                            .min_w(px(0.))
                            .child(
                                div()
                                    .text_size(px(17.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(entry.name.clone()),
                            )
                            .child(
                                div()
                                    .text_size(px(12.5))
                                    .text_color(c.muted_foreground)
                                    .truncate()
                                    .child(status),
                            ),
                    )
                    .child(ui::badge(entry.kind.clone(), entry.badge == "amber", c)),
            )
            .child(
                div()
                    .flex_1()
                    .px(px(20.))
                    .pt(px(10.))
                    .text_size(px(13.))
                    .line_height(px(20.))
                    .text_color(c.muted_foreground)
                    .child(entry.description()),
            )
            .when(installed.is_some() && job.is_none() && !entry.shortcuts.is_empty(), |d| {
                // Open one of the app's tools directly.
                d.child(
                    div()
                        .flex()
                        .flex_wrap()
                        .gap(px(6.))
                        .px(px(20.))
                        .pt(px(14.))
                        .children(entry.shortcuts.iter().map(|s| {
                            let (app_id, path) = (s.target(&app).to_string(), s.path.clone());
                            button(id(&format!("tool-{}", s.id), &app), btn(Variant::Outline, s.name.clone()), c)
                                .on_click(cx.listener(move |this, _, window, cx| {
                                    this.open_at(&app_id, Some(&path), window, cx)
                                }))
                        })),
                )
            })
            .child(div().px(px(20.)).pt(px(16.)).pb(px(20.)).child(footer))
    }

    fn settings_page(&self, c: &Colors, cx: &mut Context<Self>) -> impl IntoElement {
        let theme_option = |value: Theme, label: &'static str| {
            let active = self.settings.theme == value;
            div()
                .id(label)
                .h(px(28.))
                .px(px(12.))
                .flex()
                .items_center()
                .rounded(px(6.))
                .cursor_pointer()
                .text_size(px(12.5))
                .font_weight(FontWeight::MEDIUM)
                .when(active, |d| d.bg(c.accent).text_color(c.foreground))
                .when(!active, |d| d.text_color(c.muted_foreground))
                .child(label)
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.settings.theme = value;
                    this.save_settings(cx);
                }))
        };

        let manifest = self.settings.manifest_url(&self.registry);
        let list_status = if self.checking {
            "Checking…".to_string()
        } else if let Some(e) = &self.list_error {
            format!("Couldn't check: {e}")
        } else {
            format!("{} apps available.", self.available.len())
        };
        let data_dir = paths::data_dir();

        page_column(760.)
            .child(header("Settings", "How NeoKit Hub looks and runs your apps.", c))
            .child(
                section("General").child(
                    ui::panel(c)
                        .child(
                            setting_row(c, true, "Theme", Some("The hub's appearance. Each app has its own theme switch too."))
                                .child(
                                    div()
                                        .flex()
                                        .gap(px(2.))
                                        .p(px(3.))
                                        .rounded(px(9.))
                                        .border_1()
                                        .border_color(c.border)
                                        .child(theme_option(Theme::System, "System"))
                                        .child(theme_option(Theme::Light, "Light"))
                                        .child(theme_option(Theme::Dark, "Dark")),
                                ),
                        )
                        .child(
                            setting_row(
                                c,
                                false,
                                "Close the hub after opening an app",
                                Some("Installed apps are also in your system's app menu, so you rarely need the hub open."),
                            )
                            .child(ui::switch("close-on-launch", self.settings.close_hub_on_launch, c).on_click(
                                cx.listener(|this, _, _, cx| {
                                    this.settings.close_hub_on_launch = !this.settings.close_hub_on_launch;
                                    this.save_settings(cx);
                                }),
                            )),
                        ),
                ),
            )
            .child(
                section("Apps").child(
                    ui::panel(c)
                        .child(
                            setting_row(
                                c,
                                true,
                                "Update apps automatically",
                                Some("When the hub starts, installed apps that aren't open download their new versions."),
                            )
                            .child(ui::switch("auto-update", self.settings.auto_update, c).on_click(cx.listener(
                                |this, _, _, cx| {
                                    this.settings.auto_update = !this.settings.auto_update;
                                    this.save_settings(cx);
                                },
                            ))),
                        )
                        .child(
                            setting_row(c, false, "App downloads", None)
                                .child(
                                    button(
                                        "check-now",
                                        btn(Variant::Outline, "Check now").icon("refresh").disabled(self.checking),
                                        c,
                                    )
                                    .on_click(cx.listener(|this, _, _, cx| this.check(false, cx))),
                                )
                                .map(|row| {
                                    // Put the details under the label.
                                    row.flex_wrap()
                                }),
                        )
                        .child(
                            div()
                                .px(px(20.))
                                .pb(px(16.))
                                .flex()
                                .flex_col()
                                .gap(px(6.))
                                .text_size(px(12.))
                                .text_color(c.muted_foreground)
                                .child(
                                    div()
                                        .when(self.list_error.is_some(), |d| d.text_color(c.caution))
                                        .child(list_status),
                                )
                                .child(div().truncate().child(format!("From {manifest}")))
                                .child(format!(
                                    "Advanced: to install from another list (like packs-dist/manifest.json from scripts/build-packs.mjs), set \"packsManifestUrl\" in {} or the NEOKIT_PACKS_MANIFEST environment variable.",
                                    paths::settings_file().display()
                                )),
                        ),
                ),
            )
            .child(
                section("Storage").child(
                    ui::panel(c).child(
                        setting_row(
                            c,
                            true,
                            "Apps and projects",
                            Some(&format!("Stored in {}", data_dir.display())),
                        )
                        .child(
                            button("open-data", btn(Variant::Outline, "Open folder").icon("folder"), c).on_click(
                                move |_, _, cx| {
                                    let _ = std::fs::create_dir_all(&data_dir);
                                    cx.open_with_system(&data_dir);
                                },
                            ),
                        ),
                    ),
                ),
            )
    }

    fn about_page(&self, c: &Colors) -> impl IntoElement {
        page_column(760.)
            .child(
                ui::panel(c).child(
                    div()
                        .flex()
                        .flex_col()
                        .items_center()
                        .gap(px(16.))
                        .px(px(32.))
                        .py(px(44.))
                        .child(svg().path("logos/neokit.svg").size(px(56.)).text_color(c.foreground))
                        .child(
                            div()
                                .flex()
                                .flex_col()
                                .items_center()
                                .gap(px(4.))
                                .child(div().text_size(px(28.)).font_weight(FontWeight::BOLD).child("NeoKit Hub"))
                                .child(
                                    div()
                                        .text_size(px(13.))
                                        .text_color(c.muted_foreground)
                                        .child(format!("Version {}", env!("CARGO_PKG_VERSION"))),
                                ),
                        )
                        .child(
                            div()
                                .max_w(px(440.))
                                .text_center()
                                .text_size(px(14.5))
                                .line_height(px(22.))
                                .text_color(c.muted_foreground)
                                .child("Open source creative tools that run on your device. Private, free and no account needed."),
                        )
                        .child(
                            div()
                                .flex()
                                .gap(px(12.))
                                .pt(px(8.))
                                .child(
                                    button("site", btn(Variant::Primary, "neokit.org").icon("globe").large(), c)
                                        .on_click(|_, _, cx| cx.open_url("https://neokit.org")),
                                )
                                .child(
                                    button("gh", btn(Variant::Outline, "GitHub").icon("github").large(), c)
                                        .on_click(|_, _, cx| cx.open_url("https://github.com/arc360alt/NeoKit")),
                                ),
                        ),
                ),
            )
            .child(
                section("Included apps").child(ui::panel(c).children(self.registry.apps.iter().enumerate().map(
                    |(i, entry)| {
                        let repo = entry.repo.clone();
                        ui::panel_row(c, i == 0)
                            .id(id("repo", &entry.id))
                            .cursor_pointer()
                            .hover(|s| s.bg(c.accent.opacity(0.5)))
                            .child(ui::logo_tile(&entry.logo, 32., c))
                            .child(
                                div()
                                    .flex_1()
                                    .flex()
                                    .flex_col()
                                    .child(div().text_size(px(13.5)).font_weight(FontWeight::MEDIUM).child(entry.name.clone()))
                                    .child(
                                        div()
                                            .text_size(px(12.5))
                                            .text_color(c.muted_foreground)
                                            .child(entry.tagline.clone()),
                                    ),
                            )
                            .child(div().text_size(px(12.5)).text_color(c.muted_foreground).child("Source ↗"))
                            .on_click(move |_, _, cx| cx.open_url(&repo))
                    },
                ))),
            )
            .child(
                div()
                    .text_size(px(12.))
                    .line_height(px(18.))
                    .text_color(c.muted_foreground)
                    .child("NeoCut and NeoImage are built on OpenCut. Apps run on a built-in Chromium engine (Electron). All NeoKit apps are MIT licensed."),
            )
    }
}

impl Render for Hub {
    fn render(&mut self, window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let c = Colors::for_window(self.settings.theme, window);
        let client = matches!(window.window_decorations(), Decorations::Client { .. });

        let page = match self.page {
            Page::Apps => self.apps_page(window, &c, cx).into_any_element(),
            Page::Settings => self.settings_page(&c, cx).into_any_element(),
            Page::About => self.about_page(&c).into_any_element(),
        };

        div()
            .id("root")
            .size_full()
            .relative()
            .flex()
            .bg(c.background)
            .text_color(c.foreground)
            .font_family("Inter")
            .text_size(px(14.))
            // Without a system title bar (GNOME on Wayland), edges resize the window.
            .when(client, |d| {
                d.on_mouse_down(MouseButton::Left, |e, window, _| {
                    let size = window.window_bounds().get_bounds().size;
                    if let Some(edge) = resize_edge(e.position, px(6.), size) {
                        window.start_window_resize(edge);
                    }
                })
            })
            .child(self.sidebar(&c, client, cx))
            .child(
                div()
                    .flex_1()
                    .min_w(px(0.))
                    .h_full()
                    .flex()
                    .flex_col()
                    .child(title_bar(&c, client))
                    .child(
                        div()
                            .id(match self.page {
                                Page::Apps => "apps-page",
                                Page::Settings => "settings-page",
                                Page::About => "about-page",
                            })
                            .flex_1()
                            .overflow_y_scroll()
                            .child(page),
                    ),
            )
            .when_some(self.toast.clone(), |d, (message, error)| {
                d.child(
                    div().absolute().bottom(px(24.)).left_0().right_0().flex().justify_center().child(
                        div()
                            .id("toast")
                            .max_w(px(640.))
                            .flex()
                            .items_center()
                            .gap(px(10.))
                            .px(px(16.))
                            .py(px(10.))
                            .rounded(px(10.))
                            .border_1()
                            .border_color(c.border)
                            .bg(c.card)
                            .shadow_lg()
                            .text_size(px(13.))
                            .child(icon(
                                if error { "info" } else { "check" },
                                16.,
                                if error { c.destructive } else { c.constructive },
                            ))
                            .child(message)
                            .cursor_pointer()
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.toast = None;
                                cx.notify();
                            })),
                    ),
                )
            })
    }
}

struct Tip(&'static str);

impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(8.))
            .py(px(4.))
            .rounded(px(6.))
            .bg(gpui::black())
            .text_color(gpui::white())
            .text_size(px(12.))
            .font_family("Inter")
            .child(self.0)
    }
}

// ---- layout helpers ----------------------------------------------------

/// Empty space at the top that moves the window when the system draws no title bar.
fn drag_strip(height: f32, client: bool) -> impl IntoElement {
    div()
        .h(px(height))
        .flex_none()
        .w_full()
        .when(client, |d| {
            d.on_mouse_down(MouseButton::Left, |_, window, _| window.start_window_move())
        })
}

fn title_bar(c: &Colors, client: bool) -> impl IntoElement {
    let control = |name: &'static str, icon_name: &'static str| {
        div()
            .id(name)
            .size(px(28.))
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(6.))
            .cursor_pointer()
            .hover(|s| s.bg(c.accent))
            .child(icon(icon_name, 14., c.muted_foreground))
            .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation())
    };
    div()
        .h(px(if client { 40. } else { 20. }))
        .flex_none()
        .flex()
        .items_center()
        .justify_end()
        .gap(px(4.))
        .px(px(10.))
        .when(client, |d| {
            d.on_mouse_down(MouseButton::Left, |e, window, _| {
                if e.click_count == 2 {
                    window.zoom_window();
                } else {
                    window.start_window_move();
                }
            })
            .child(control("minimize", "minimize").on_click(|_, window, _| window.minimize_window()))
            .child(control("maximize", "maximize").on_click(|_, window, _| window.zoom_window()))
            .child(control("close", "close").on_click(|_, window, _| window.remove_window()))
        })
}

fn page_column(max_width: f32) -> gpui::Div {
    div()
        .mx_auto()
        .w_full()
        .max_w(px(max_width))
        .px(px(40.))
        .pt(px(8.))
        .pb(px(48.))
        .flex()
        .flex_col()
        .gap(px(28.))
}

fn header(title: &str, subtitle: &str, c: &Colors) -> impl IntoElement {
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .text_size(px(30.))
                .font_weight(FontWeight::BOLD)
                .child(SharedString::from(title.to_string())),
        )
        .child(
            div()
                .text_size(px(14.5))
                .text_color(c.muted_foreground)
                .child(SharedString::from(subtitle.to_string())),
        )
}

fn section(title: &str) -> gpui::Div {
    div().flex().flex_col().gap(px(12.)).child(ui::section_title(title))
}

fn setting_row(c: &Colors, first: bool, label: &str, hint: Option<&str>) -> gpui::Div {
    ui::panel_row(c, first).justify_between().child(
        div()
            .flex_1()
            .flex()
            .flex_col()
            .gap(px(2.))
            .child(
                div()
                    .text_size(px(13.5))
                    .font_weight(FontWeight::MEDIUM)
                    .child(SharedString::from(label.to_string())),
            )
            .when_some(hint, |d, h| {
                d.child(
                    div()
                        .text_size(px(12.))
                        .text_color(c.muted_foreground)
                        .child(SharedString::from(h.to_string())),
                )
            }),
    )
}

fn fact(icon_name: &'static str, title: &str, body: &str, c: &Colors) -> impl IntoElement {
    div()
        .flex_1()
        .min_w(px(0.))
        .flex()
        .gap(px(16.))
        .p(px(20.))
        .rounded(px(12.))
        .border_1()
        .border_color(c.border)
        .child(
            div()
                .size(px(40.))
                .flex_none()
                .rounded(px(9.))
                .bg(c.accent)
                .flex()
                .items_center()
                .justify_center()
                .child(icon(icon_name, 20., c.foreground)),
        )
        .child(
            div()
                .flex_1()
                .min_w(px(0.))
                .flex()
                .flex_col()
                .gap(px(4.))
                .child(div().font_weight(FontWeight::SEMIBOLD).child(SharedString::from(title.to_string())))
                .child(
                    div()
                        .text_size(px(13.))
                        .line_height(px(20.))
                        .text_color(c.muted_foreground)
                        .child(SharedString::from(body.to_string())),
                ),
        )
}

fn resize_edge(pos: Point<Pixels>, margin: Pixels, size: Size<Pixels>) -> Option<ResizeEdge> {
    let left = pos.x < margin;
    let right = pos.x > size.width - margin;
    let top = pos.y < margin;
    let bottom = pos.y > size.height - margin;
    Some(match (top, bottom, left, right) {
        (true, _, true, _) => ResizeEdge::TopLeft,
        (true, _, _, true) => ResizeEdge::TopRight,
        (_, true, true, _) => ResizeEdge::BottomLeft,
        (_, true, _, true) => ResizeEdge::BottomRight,
        (true, ..) => ResizeEdge::Top,
        (_, true, ..) => ResizeEdge::Bottom,
        (.., true, _) => ResizeEdge::Left,
        (.., true) => ResizeEdge::Right,
        _ => return None,
    })
}
