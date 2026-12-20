use super::*;
use core_ipc::{Probe, ProfileInfo, Subscription, TestPhase};
use std::collections::{HashMap, HashSet};

const SEARCH: &str = "profiles-search";
const PASTE: &str = "profiles-import";
const NAME: &str = "profiles-name";
const SUB_URL: &str = "profiles-sub-url";
const NODE: &str = "profiles-node";
const AUTO_NAME: &str = "profiles-auto-name";
const AUTO_SEARCH: &str = "profiles-auto-search";

#[derive(Default)]
pub(super) struct State {
    search: bool,
    focus: Option<FocusHandle>,
    strip_scroll: ScrollHandle,
    sub_filter: Option<String>,
    selected: HashSet<String>,
    visible: Vec<String>,
    anchor: Option<String>,
    hovered: Option<String>,
    notice: Option<String>,
    notice_id: u64,
    own_copy: bool,
    sub_error: Option<String>,

    scroll: ScrollHandle,
    sorting: Option<Sort>,
    collapsed: HashSet<String>,
    menu: Option<(Point<Pixels>, Vec<Item>)>,
    menu_viewport: Size<Pixels>,
    armed: Option<usize>,
    overlay: Option<Overlay>,
    import_note: Option<(String, bool)>,
    import_editing: bool,
    preview: Option<String>,
    overlay_session: u64,
    editing: Option<(String, String)>,
    node_load_id: u64,
    editor_id: u64,
    sub_editor_id: u64,
    edit_error: Option<String>,
    focus_editor: bool,
    fields: Option<NodeFields>,
    renaming: Option<String>,
    order: Vec<String>,
    sub_order: Vec<String>,
    drag_order: Option<(DragProfile, Vec<String>)>,
}

impl State {
    #[cfg(debug_assertions)]
    pub(super) fn demo_layer(&self) -> &'static str {
        match self.overlay {
            Some(Overlay::Import) if self.preview.is_some() => "preview",
            Some(Overlay::Import) if self.import_editing => "import-edit",
            Some(Overlay::Import) => "import",
            Some(Overlay::AutoProfile { .. }) => "auto-profile",
            Some(Overlay::Qr(_)) => "qr",
            Some(_) => "dialog",
            None if self.menu.is_some() => "menu",
            None => "none",
        }
    }

    fn begin_search(&mut self) {
        self.selected.clear();
        self.search = true;
    }

    fn set_menu(&mut self, at: Point<Pixels>, items: Vec<Item>, viewport: Size<Pixels>) {
        self.armed = None;
        self.menu = Some((at, items));
        self.menu_viewport = viewport;
    }
}

#[derive(Clone, Copy, PartialEq, Eq, Default)]
enum Sort {
    #[default]
    Manual,
    Latency,
}

#[derive(Clone)]
enum Action {
    Request(Request),
    Sort(Sort),
    Node(String, NodeAction),
    Rename(Subscription),
    Export(Vec<String>),
    Remove(Vec<String>, bool),

    Refresh(Vec<String>),
}
#[derive(Clone, Copy)]
enum NodeAction {
    Edit,
    EditOwn,
    Copy,
    Qr,
}

#[derive(Clone)]
struct Item {
    label: String,
    hint: String,
    action: Action,
    disabled: bool,
    mark: bool,
    danger: bool,
    confirm: bool,
}
impl Item {
    fn new(label: String, hint: String, action: Action) -> Self {
        Self {
            label,
            hint,
            action,
            disabled: false,
            mark: false,
            danger: false,
            confirm: false,
        }
    }
}

#[derive(Clone)]
enum Overlay {
    Import,
    AutoProfile {
        selected: Vec<String>,
        error: Option<String>,
    },
    Qr(String),
    EditSubscription,
    Remove {
        title: String,
        notes: Vec<String>,
        names: Vec<String>,
    },
}

#[derive(Clone, PartialEq, Eq)]
struct DragProfile {
    group: Option<String>,
    name: String,
    label: String,
    order: std::sync::Arc<[String]>,
    subscription: bool,
}

#[derive(Clone, Copy)]
struct GroupHeader<'a> {
    sub: Option<&'a Subscription>,
    count: usize,
    total: usize,
    alive: usize,
    measured: bool,
    stripped: bool,
    collapsed: bool,
    order: Option<&'a std::sync::Arc<[String]>>,
}

fn seat(order: &[String], name: &str) -> usize {
    order
        .iter()
        .position(|item| item == name)
        .unwrap_or(usize::MAX)
}

impl Shell {
    fn profile_pane_width(&self) -> f32 {
        if self.width >= 1100. {
            (self.width - 88.) / 3.3
        } else {
            self.width - if self.width <= 470. { 48. } else { 88. }
        }
    }

    fn profile_ago(&self, at: u64) -> Option<String> {
        (at != 0).then(|| {
            let sec = (chrono::Utc::now().timestamp().max(0) as u64).saturating_sub(at);
            match sec {
                0..90 => self.t("agoNow"),
                90..3600 => self.tr("agoMin", &[&((sec + 30) / 60)]),
                3600..86400 => self.tr("agoHour", &[&((sec + 1800) / 3600)]),
                _ => self.tr("agoDay", &[&((sec + 43200) / 86400)]),
            }
        })
    }

    fn profile_dismiss_overlay(&mut self) {
        match self.profiles.overlay.take() {
            Some(Overlay::Import) => {
                self.inputs.remove(PASTE);
                self.profiles.import_editing = false;
                self.profiles.preview = None;
                self.profiles.import_note = None;
            }
            Some(Overlay::EditSubscription) => {
                self.profiles.renaming = None;
                self.profiles.sub_error = None;
                self.inputs.remove(NAME);
                self.inputs.remove(SUB_URL);
            }
            Some(Overlay::AutoProfile { .. }) => {
                self.inputs.remove(AUTO_NAME);
                self.inputs.remove(AUTO_SEARCH);
            }
            _ => {}
        }
    }

    fn profile_close_overlay(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.profile_dismiss_overlay();
        self.focus.focus(win, cx);
        cx.notify();
    }

    fn profile_close_editor(&mut self) {
        self.profiles.node_load_id = self.profiles.node_load_id.wrapping_add(1);
        self.profiles.editing = None;
        self.profiles.fields = None;
        self.profiles.edit_error = None;
        self.inputs.retain(|id, _| {
            !matches!(
                id.as_str(),
                EDIT_NAME | NODE | HOST | PORT | USER | PASSWORD
            ) && !id.starts_with("profile-param-")
        });
    }

    fn profile_import_open(&mut self, value: String, win: &mut Window, cx: &mut Context<Self>) {
        self.profiles.overlay_session = self.profiles.overlay_session.wrapping_add(1);
        self.profiles.overlay = Some(Overlay::Import);
        self.profiles.import_editing = false;
        self.profiles.import_note = None;
        self.profiles.preview = None;
        self.set_value(PASTE, value, cx);
        self.focus_input(PASTE, win, cx);
        cx.notify();
    }

    fn profile_open_auto(&mut self, win: &mut Window, cx: &mut Context<Self>) {
        self.profile_dismiss_overlay();
        self.profiles.overlay_session = self.profiles.overlay_session.wrapping_add(1);
        self.profiles.overlay = Some(Overlay::AutoProfile {
            selected: Vec::new(),
            error: None,
        });
        self.focus_input(AUTO_NAME, win, cx);
        cx.notify();
    }

    fn profile_auto_candidates(&self) -> impl Iterator<Item = &ProfileInfo> {
        self.status
            .iter()
            .flat_map(|status| &status.profiles)
            .filter(|profile| profile.auto_candidate)
    }

    fn profile_auto_sources(&self, selected: &[String]) -> Vec<String> {
        let candidates: HashSet<_> = self.profile_auto_candidates().map(|profile| &profile.name).collect();
        selected.iter().filter(|name| candidates.contains(name)).cloned().collect()
    }

    fn profile_save_auto(&mut self, cx: &mut Context<Self>) {
        let Some(Overlay::AutoProfile { selected, .. }) = &self.profiles.overlay else {
            return;
        };
        let name = self.value(AUTO_NAME, cx).trim().to_owned();
        let profiles = self.profile_auto_sources(selected);
        if self.busy > 0 || name.is_empty() || profiles.len() < 2 {
            return;
        }
        if let Some(Overlay::AutoProfile { error, .. }) = &mut self.profiles.overlay {
            *error = None;
        }
        let session = self.profiles.overlay_session;
        self.act_local(Request::CreateAutoProfile { name, profiles }, cx, move |this, reply, _| {
            if session != this.profiles.overlay_session
                || !matches!(this.profiles.overlay, Some(Overlay::AutoProfile { .. }))
            {
                return;
            }
            let message = match reply {
                Some(Response::Done) => {
                    this.profile_dismiss_overlay();
                    return;
                }
                Some(Response::Error { message }) => message,
                _ => this.t("serviceDown"),
            };
            if let Some(Overlay::AutoProfile { error, .. }) = &mut this.profiles.overlay {
                *error = Some(message);
            }
        });
    }

    fn profile_action(&mut self, action: Action, win: &mut Window, cx: &mut Context<Self>) {
        match action {
            Action::Sort(order) => {
                let current = self.profiles.sorting.unwrap_or_default();
                let next = if order == current {
                    Sort::Manual
                } else {
                    order
                };
                self.profiles.sorting = Some(next);
                self.save(
                    "pg.profiles.byLatency",
                    match next {
                        Sort::Manual => "0",
                        Sort::Latency => "1",
                    },
                );
            }
            Action::Request(req) => {
                if !self.demo
                    || demo::profile_audit()
                    || matches!(
                        req,
                        Request::On { .. }
                            | Request::SetFavorite { .. }
                            | Request::RemoveProfile { .. }
                    )
                {
                    self.act(req, cx);
                }
            }
            Action::Refresh(mut urls) => {
                urls.reverse();
                self.profile_refresh(urls, cx);
            }
            Action::Export(names) => self.profile_export(names, cx),
            Action::Remove(names, dead) => self.profile_confirm_remove(names, dead, cx),
            Action::Rename(sub) => {
                self.set_value(SUB_URL, sub.url.clone(), cx);
                self.profiles.sub_editor_id = self.profiles.sub_editor_id.wrapping_add(1);
                self.profiles.renaming = Some(sub.url);
                self.profiles.overlay = Some(Overlay::EditSubscription);
                self.profiles.sub_error = None;
                self.set_value(NAME, sub.name, cx);
                self.focus_input(NAME, win, cx);
            }
            Action::Node(name, kind) if !self.demo || demo::profile_audit() => {
                self.profiles.node_load_id = self.profiles.node_load_id.wrapping_add(1);
                let node_load_id = self.profiles.node_load_id;
                self.act_then(
                    Request::ProfileNode { name: name.clone() },
                    cx,
                    move |this, reply, cx| {
                        if this.profiles.node_load_id != node_load_id {
                            return;
                        }
                        let Some(Response::ProfileNode { json, link }) = reply else {
                            return;
                        };
                        match kind {
                            NodeAction::Edit | NodeAction::EditOwn => {
                                this.profiles.own_copy = matches!(kind, NodeAction::EditOwn);
                                let text = if link.is_empty() { json } else { link };
                                this.set_value(NODE, text.clone(), cx);
                                this.set_value(EDIT_NAME, name.clone(), cx);
                                this.profile_load_fields(&text, cx);
                                this.profiles.editor_id = this.profiles.editor_id.wrapping_add(1);
                                this.profiles.editing = Some((name, text));
                                this.profiles.edit_error = None;
                                this.profiles.focus_editor = true;
                            }
                            _ if link.is_empty() => this.error = Some(this.t("noLink")),
                            NodeAction::Copy if !this.demo => {
                                cx.write_to_clipboard(ClipboardItem::new_string(link))
                            }
                            NodeAction::Copy => {
                                this.profiles.notice = Some(this.tr("exported", &[&1, &0]));
                            }
                            NodeAction::Qr => this.profiles.overlay = Some(Overlay::Qr(link)),
                        }
                        cx.notify();
                    },
                );
            }
            Action::Node(_, _) => {}
        }
        cx.notify();
    }

    fn profile_refresh(&mut self, mut reversed: Vec<String>, cx: &mut Context<Self>) {
        if self.demo && !demo::profile_audit() {
            return;
        }
        if let Some(link) = reversed.pop() {
            self.act_then(Request::AddProfile { link }, cx, move |this, _, cx| {
                this.profile_refresh(reversed, cx)
            });
        }
    }

    fn profile_pick_item(&mut self, entry: Item, win: &mut Window, cx: &mut Context<Self>) {
        if entry.disabled {
            return;
        }
        self.profiles.menu = None;
        self.profiles.armed = None;
        self.profile_action(entry.action, win, cx);
        cx.notify();
    }

    fn profile_list_tools(&self, sort: Sort) -> Vec<Item> {
        let Some(status) = &self.status else {
            return vec![];
        };
        let mut tools = Vec::new();
        let names = status
            .profiles
            .iter()
            .map(|p| p.name.clone())
            .collect::<Vec<_>>();
        let by_name = names.iter().collect::<HashSet<_>>();
        let fastest = status
            .probes
            .iter()
            .filter(|probe| probe.latency_ms.is_some() && by_name.contains(&probe.name))
            .min_by_key(|probe| probe.latency_ms);
        if fastest.is_some() {
            let by_lat = sort == Sort::Latency;
            let mut item = Item::new(
                self.t(if by_lat { "byLatencyOff" } else { "byLatency" }),
                self.t("byLatencyHint"),
                Action::Sort(Sort::Latency),
            );
            item.mark = by_lat;
            tools.push(item);
        }
        if let Some(probe) = fastest.filter(|probe| status.profile.as_ref() != Some(&probe.name)) {
            let mut item = Item::new(
                self.t("fastest"),
                self.t("fastestHint"),
                Action::Request(Request::On {
                    profile: probe.name.clone(),
                }),
            );
            item.disabled = self.busy != 0;
            tools.push(item);
        }
        if status.subscriptions.len() > 1 {
            let mut item = Item::new(
                self.t("refreshAll"),
                self.t("refreshAllHint"),
                Action::Refresh(
                    status
                        .subscriptions
                        .iter()
                        .map(|sub| sub.url.clone())
                        .collect(),
                ),
            );
            item.disabled = self.busy != 0;
            tools.push(item);
        }
        if !names.is_empty() {
            let label = match &status.testing {
                Some(progress) => self.tr("testingProgress", &[&progress.done, &progress.total]),
                None if self.busy != 0 => self.t("testing"),
                None => self.t("testProfiles"),
            };
            let mut item = Item::new(
                label,
                self.t("testProfilesHint"),
                Action::Request(Request::TestProfiles { only: None }),
            );
            item.disabled = self.busy != 0 || status.testing.is_some();
            tools.push(item);
            tools.push(Item::new(
                self.t("exportLinks"),
                self.t("exportLinksHint"),
                Action::Export(names.clone()),
            ));
            tools.push(self.profile_remove_dead(&names));
        }
        tools
    }

    fn profile_dead(&self, scope: &[String]) -> Vec<String> {
        let names = scope.iter().collect::<HashSet<_>>();
        self.status
            .iter()
            .flat_map(|status| &status.probes)
            .filter(|probe| {
                names.contains(&probe.name)
                    && probe.latency_ms.is_none()
                    && (probe.error.is_some() || probe.brief.is_some())
            })
            .map(|probe| probe.name.clone())
            .collect()
    }

    fn profile_remove_dead(&self, scope: &[String]) -> Item {
        let names = self.profile_dead(scope);
        let mut item = Item::new(
            self.t("removeDead"),
            self.t("removeDeadHint"),
            Action::Remove(names.clone(), true),
        );
        item.disabled = self.busy != 0
            || names.is_empty()
            || self.status.as_ref().is_some_and(|s| s.testing.is_some());
        item.danger = true;
        item
    }

    fn profile_remove_many(&mut self, names: Vec<String>, cx: &mut Context<Self>) {
        self.profiles.overlay = None;
        self.profiles.selected.clear();
        if !self.demo || demo::profile_audit() {
            self.act(Request::RemoveProfiles { names }, cx);
        }
        cx.notify();
    }

    fn profile_confirm_remove(&mut self, names: Vec<String>, dead: bool, cx: &mut Context<Self>) {
        if names.is_empty() {
            return;
        }
        let mut notes = Vec::new();
        if let Some(status) = &self.status {
            if status
                .profile
                .as_ref()
                .is_some_and(|name| names.contains(name))
            {
                notes.push(self.t("confirmActiveNote"));
            }
            if status
                .browser_profiles
                .iter()
                .any(|b| names.contains(&b.node) && status.browsers.contains(&b.name))
            {
                notes.push(self.t("confirmBrowserNote"));
            }
            if status
                .subscriptions
                .iter()
                .any(|sub| sub.nodes.iter().any(|name| names.contains(name)))
            {
                notes.push(self.t("confirmSubNote"));
            }
        }
        if dead || names.len() > 1 || !notes.is_empty() {
            let title = self.tr(
                if dead {
                    "removeDeadTitle"
                } else {
                    "removeMany"
                },
                &[&names.len()],
            );
            self.profiles.overlay = Some(Overlay::Remove {
                title,
                notes,
                names,
            });
        } else {
            self.profile_remove_many(names, cx);
        }
        cx.notify();
    }

    fn profile_export(&mut self, names: Vec<String>, cx: &mut Context<Self>) {
        if self.demo && !demo::profile_audit() {
            return;
        }
        self.act_then(Request::ExportLinks { names }, cx, |this, reply, cx| {
            if let Some(Response::Links { links, skipped }) = reply {
                if !this.demo && !links.is_empty() {
                    cx.write_to_clipboard(ClipboardItem::new_string(links.join("\n")));
                }
                this.profiles.notice = Some(this.tr("exported", &[&links.len(), &skipped]));
                this.profiles.notice_id = this.profiles.notice_id.wrapping_add(1);
                let notice_id = this.profiles.notice_id;
                cx.spawn(async move |entity, cx| {
                    cx.background_executor().timer(Duration::from_secs(5)).await;
                    let _ = entity.update(cx, |this, cx| {
                        if this.profiles.notice_id == notice_id {
                            this.profiles.notice = None;
                            cx.notify();
                        }
                    });
                })
                .detach();
                cx.notify();
            }
        });
    }

    fn profile_select(
        &mut self,
        name: &str,
        mods: Modifiers,
        forced: bool,
        cx: &mut Context<Self>,
    ) -> bool {
        let handled = forced
            || mods.shift
            || mods.control
            || mods.platform
            || !self.profiles.selected.is_empty();
        if mods.shift {
            let from =
                self.profiles.anchor.as_ref().and_then(|anchor| {
                    self.profiles.visible.iter().position(|name| name == anchor)
                });
            let to = self
                .profiles
                .visible
                .iter()
                .position(|visible| visible == name);
            self.profiles.selected = match from.zip(to) {
                Some((from, to)) => self.profiles.visible[from.min(to)..=from.max(to)]
                    .iter()
                    .cloned()
                    .collect(),
                None => HashSet::from([name.to_string()]),
            };
        } else {
            if handled && !self.profiles.selected.remove(name) {
                self.profiles.selected.insert(name.to_string());
            }
            self.profiles.anchor = Some(name.to_string());
        }
        cx.notify();
        handled
    }

    pub(super) fn profiles(&mut self, win: &mut Window, cx: &mut Context<Self>) -> Div {
        if std::mem::take(&mut self.profiles.focus_editor) {
            cx.on_next_frame(win, |this, win, cx| {
                if this.profiles.editing.is_some() {
                    this.focus_input(EDIT_NAME, win, cx);
                }
            });
        }
        if !cx.has_active_drag()
            && let Some((drag, next)) = self.profiles.drag_order.take()
        {
            cx.on_next_frame(win, move |this, _, cx| {
                this.profile_commit_order(&drag, next, cx)
            });
        }
        let sort = *self.profiles.sorting.get_or_insert(Sort::Manual);
        let sort = match (sort, self.pref("pg.profiles.byLatency").as_deref()) {
            (Sort::Manual, Some("1")) => Sort::Latency,
            _ => sort,
        };
        self.profiles.sorting = Some(sort);
        let status = self.status.clone();
        let profiles = status
            .as_ref()
            .map(|s| s.profiles.as_slice())
            .unwrap_or_default();
        let mut subscriptions = status
            .as_ref()
            .map(|s| s.subscriptions.clone())
            .unwrap_or_default();
        let drag_order = self.profiles.drag_order.as_ref();
        let subs = drag_order
            .filter(|(drag, _)| drag.subscription)
            .map(|(_, order)| order)
            .unwrap_or(&self.profiles.sub_order);
        let node_order = drag_order
            .filter(|(drag, _)| !drag.subscription)
            .map(|(_, order)| order)
            .unwrap_or(&self.profiles.order);
        let sub_seat: HashMap<_, _> = subs
            .iter()
            .enumerate()
            .map(|(i, url)| (url.as_str(), i))
            .collect();
        let node_seat: HashMap<_, _> = node_order
            .iter()
            .enumerate()
            .map(|(i, name)| (name.as_str(), i))
            .collect();
        subscriptions.sort_by_key(|sub| {
            sub_seat
                .get(sub.url.as_str())
                .copied()
                .unwrap_or(usize::MAX)
        });
        let memberships: HashSet<_> = subscriptions
            .iter()
            .flat_map(|sub| sub.nodes.iter())
            .collect();
        let by_name: HashMap<_, _> = profiles
            .iter()
            .map(|profile| (&profile.name, profile))
            .collect();
        let probes: HashMap<_, _> = status
            .iter()
            .flat_map(|s| &s.probes)
            .map(|p| (p.name.as_str(), p))
            .collect();
        let effective_sort = if probes.values().any(|probe| probe.latency_ms.is_some()) {
            sort
        } else {
            Sort::Manual
        };
        let filtered = self.profiles.sub_filter.clone().filter(|url| {
            subscriptions.len() > 1 && subscriptions.iter().any(|sub| &sub.url == url)
        });
        let query = self.value(SEARCH, cx);
        let needle = query.trim().to_lowercase();
        let mut groups = vec![(
            None,
            profiles
                .iter()
                .filter(|p| !memberships.contains(&p.name))
                .collect::<Vec<_>>(),
        )];
        groups.extend(subscriptions.iter().map(|sub| {
            (
                Some(sub),
                sub.nodes
                    .iter()
                    .filter_map(|name| by_name.get(name).copied())
                    .collect(),
            )
        }));
        let members = groups.clone();
        for (sub, nodes) in &mut groups {
            if filtered
                .as_ref()
                .is_some_and(|url| sub.is_none_or(|sub| &sub.url != url))
            {
                nodes.clear();
                continue;
            }
            nodes.retain(|node| {
                needle.is_empty()
                    || node.name.to_lowercase().contains(&needle)
                    || node.server.to_lowercase().contains(&needle)
            });
            nodes.sort_by_key(|node| {
                let probe = probes.get(node.name.as_str());
                let latency = probe.and_then(|probe| probe.latency_ms).unwrap_or(u32::MAX);
                match effective_sort {
                    Sort::Manual => (
                        false,
                        0,
                        node_seat
                            .get(node.name.as_str())
                            .copied()
                            .unwrap_or(usize::MAX),
                    ),
                    Sort::Latency => (!node.favorite, latency, 0),
                }
            });
        }
        let shown = groups.iter().map(|(_, nodes)| nodes.len()).sum::<usize>();
        self.profiles.visible = groups
            .iter()
            .filter(|(sub, _)| {
                filtered.is_some()
                    || !self
                        .profiles
                        .collapsed
                        .contains(sub.map_or("", |sub| &sub.url))
            })
            .flat_map(|(_, nodes)| nodes.iter().map(|p| p.name.clone()))
            .collect();
        let visible = self.profiles.visible.iter().collect::<HashSet<_>>();
        self.profiles.selected.retain(|name| visible.contains(name));
        let stripped = subscriptions.len() > 1;
        let wide = self.width >= 1100.;
        let compact = self.profile_pane_width() < 760.;
        let synced = self
            .profile_ago(
                status
                    .as_ref()
                    .and_then(|status| status.refreshed_at)
                    .unwrap_or_default(),
            )
            .map(|ago| self.tr("synced", &[&ago]))
            .unwrap_or_else(|| self.t("neverSynced"));
        let shown_note = if query.is_empty() {
            String::new()
        } else {
            self.tr("appsShown", &[&shown])
        };
        let note = if profiles.is_empty() {
            String::new()
        } else {
            let count = profiles.len().to_string();
            [
                count.as_str(),
                shown_note.as_str(),
                if subscriptions.is_empty() {
                    ""
                } else {
                    &synced
                },
            ]
            .into_iter()
            .filter(|part| !part.is_empty())
            .collect::<Vec<_>>()
            .join(" · ")
        };
        let pane_focus = self
            .profiles
            .focus
            .get_or_insert_with(|| cx.focus_handle())
            .clone();
        let mut body = col()
            .track_focus(&pane_focus)
            .tab_group()
            .flex_1()
            .min_h_0()
            .min_w_0();
        if wide {
            body = body.child(self.panel_note(self.t("profiles"), note.clone(), div()));
        }
        let mut bar = row()
            .h(px(41.))
            .flex_shrink_0()
            .gap(px(8.))
            .border_b_1()
            .border_color(self.p.edge)
            .pr(px(4.));
        let testing = status.as_ref().is_some_and(|s| s.testing.is_some());
        if self.profiles.selected.is_empty() {
            if profiles.len() > 8 || self.profiles.search || !query.is_empty() {
                let input = self.input_flush(SEARCH, self.t("searchProfiles"), cx);
                bar = bar.child(row().min_w(px(128.)).flex_1().child(input.flex_1()).when(
                    !query.is_empty(),
                    |row| {
                        row.child(
                            self.ib("profiles-clear", "close", self.t("cancel"))
                                .on_click(cx.listener(|this, _, win, cx| {
                                    this.set_value(SEARCH, "", cx);
                                    this.focus_input(SEARCH, win, cx);
                                })),
                        )
                    },
                ));
            }
            bar = bar.child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.))
                    .text_color(self.p.muted)
                    .child(if !wide && !stripped {
                        note
                    } else {
                        String::new()
                    }),
            );
            let tools = self.profile_list_tools(effective_sort);
            if compact {
                if !tools.is_empty() {
                    bar = bar.child(self.profile_menu_button("profiles-tools".into(), tools, cx));
                }
            } else {
                let mut overflow = Vec::new();
                for (i, mut item) in tools.into_iter().enumerate() {
                    let fast = matches!(item.action, Action::Request(Request::On { .. }));
                    let test = matches!(item.action, Action::Request(Request::TestProfiles { .. }));
                    if fast || test {
                        if fast {
                            item.label = self.t("fastestShort");
                        }
                        bar = bar.child(self.profile_tool_button(
                            format!("profile-tool-{i}"),
                            item,
                            fast.then_some("bolt"),
                            cx,
                        ));
                    } else {
                        overflow.push(item);
                    }
                }
                if !overflow.is_empty() {
                    bar =
                        bar.child(self.profile_menu_button("profiles-tools".into(), overflow, cx));
                }
            }
            let add = self
                .btn("profiles-add", "", true)
                .tab_index(0)
                .when(compact, |el| el.size(px(32.)).px(px(0.)))
                .child(icon("plus", 14., self.p.on_accent))
                .when(!compact, |el| el.child(self.t("addProfile")));
            bar =
                bar.child(
                    add.when(
                        self.profiles.overlay.is_none() && self.profiles.menu.is_none(),
                        |el| el.tooltip(tip(self.t("linkPlaceholder"))),
                    )
                    .on_click(cx.listener(|this, _, win, cx| {
                        this.profile_import_open(String::new(), win, cx)
                    })),
                );
        } else {
            let names = self
                .profiles
                .visible
                .iter()
                .filter(|name| self.profiles.selected.contains(*name))
                .cloned()
                .collect::<Vec<_>>();
            let mut measure = Item::new(
                self.t("testOne"),
                self.t("testOneHint"),
                Action::Request(Request::TestProfiles {
                    only: Some(names.clone()),
                }),
            );
            measure.disabled = self.busy != 0 || testing;
            let export = Item::new(
                self.t("exportShort"),
                self.t("exportLinksHint"),
                Action::Export(names.clone()),
            );
            let dead = self.profile_remove_dead(&names);
            let mut remove = Item::new(
                self.t("remove"),
                String::new(),
                Action::Remove(names, false),
            );
            remove.danger = true;
            remove.disabled = self.busy != 0;
            bar = bar.pl(px(16.)).child(
                div()
                    .min_w_0()
                    .flex_1()
                    .truncate()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(self.tr("selectedCount", &[&self.profiles.selected.len()])),
            );
            let overflow = if compact {
                vec![measure, export, dead]
            } else {
                bar = bar
                    .child(self.profile_tool_button(
                        "profiles-test-selected".into(),
                        measure,
                        None,
                        cx,
                    ))
                    .child(self.profile_tool_button(
                        "profiles-export-selected".into(),
                        export,
                        None,
                        cx,
                    ));
                vec![dead]
            };
            bar = bar
                .child(self.profile_tool_button(
                    "profiles-remove-selected".into(),
                    remove,
                    None,
                    cx,
                ))
                .child(self.profile_menu_button("profiles-batch-menu".into(), overflow, cx))
                .child(
                    self.ib(
                        "profiles-clear-selection",
                        "close",
                        self.t("clearSelection"),
                    )
                    .on_click(cx.listener(|this, _, _, cx| {
                        this.profiles.selected.clear();
                        cx.notify();
                    })),
                );
        }
        body = body.child(bar);
        if let Some(notice) = &self.profiles.notice {
            body = body.child(
                div()
                    .px(px(12.))
                    .py(px(4.))
                    .border_b_1()
                    .border_color(self.p.edge)
                    .text_size(px(12.))
                    .text_color(self.p.muted)
                    .child(notice.clone()),
            );
        }
        let sub_order: std::sync::Arc<[String]> = subscriptions
            .iter()
            .map(|sub| sub.url.clone())
            .collect::<Vec<_>>()
            .into();
        let allow_drag = effective_sort == Sort::Manual
            && needle.is_empty()
            && self.profiles.selected.is_empty()
            && self.busy == 0;
        if stripped {
            let note = [shown_note.as_str(), synced.as_str()]
                .into_iter()
                .filter(|part| !part.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            body = body.child(self.profile_strip(
                &members,
                &probes,
                filtered.as_deref(),
                if wide { "" } else { &note },
                allow_drag.then_some(&sub_order),
                cx,
            ));
        }
        let scroll = self.profiles.scroll.clone();
        let scroll_top = scroll.bounds().top() - scroll.offset().y;
        let mut list = col()
            .id("profiles-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&scroll)
            .on_scroll(cx.listener(|this, _, _, cx| {
                this.profiles.menu = None;
                cx.notify();
            }));
        let mut sticky = None;
        if subscriptions.is_empty() && profiles.is_empty() {
            list = list.child(
                col()
                    .w_full()
                    .items_center()
                    .p(px(12.))
                    .gap(px(8.))
                    .child(
                        div()
                            .py(px(if self.height <= 600. { 8. } else { 24. }))
                            .text_size(px(13.))
                            .text_color(self.p.muted)
                            .child(self.t("noProfiles")),
                    )
                    .child(
                        self.btn("profiles-empty-add", self.t("importLink"), true)
                            .tab_index(0)
                            .on_click(cx.listener(|this, _, win, cx| {
                                this.profile_import_open(String::new(), win, cx)
                            })),
                    ),
            );
        } else if !needle.is_empty() && shown == 0 {
            list = list.child(
                row()
                    .w_full()
                    .justify_center()
                    .py(px(20.))
                    .text_color(self.p.muted)
                    .child(self.t("noMatches")),
            );
        } else {
            let order: std::sync::Arc<[String]> = groups
                .iter()
                .flat_map(|(_, nodes)| nodes.iter().map(|p| p.name.clone()))
                .collect::<Vec<_>>()
                .into();
            let draggable = allow_drag && filtered.is_none();
            let mut child_index = 0;
            let mut sticky_group = None;
            let mut sticky_height = px(0.);
            let mut next_top = None;
            for (sub, nodes) in groups {
                if filtered
                    .as_ref()
                    .is_some_and(|url| sub.is_none_or(|sub| &sub.url != url))
                {
                    continue;
                }
                if nodes.is_empty() && (sub.is_none() || !needle.is_empty()) {
                    continue;
                }
                let key = sub.map(|sub| sub.url.clone()).unwrap_or_default();
                let grouped = !subscriptions.is_empty() && filtered.is_none();
                let collapsed = grouped && self.profiles.collapsed.contains(&key);
                let all = members
                    .iter()
                    .find(|(member, _)| member.map_or("", |sub| &sub.url) == key)
                    .map(|(_, all)| all.as_slice())
                    .unwrap_or_default();
                let (alive, measured) = profile_alive(all, &probes);
                if grouped {
                    let group = GroupHeader {
                        sub,
                        count: nodes.len(),
                        total: all.len(),
                        alive,
                        measured,
                        stripped,
                        collapsed,
                        order: draggable.then_some(&sub_order),
                    };
                    if let Some(bounds) = scroll.bounds_for_item(child_index) {
                        if bounds.top() < scroll_top {
                            sticky_group = Some(group);
                            sticky_height = bounds.size.height;
                        } else if next_top.is_none() {
                            next_top = Some(bounds.top() - scroll_top);
                        }
                    }
                    child_index += 1;
                    list = list.child(self.profile_header(group, cx));
                }
                if !collapsed {
                    let mut rows = col().id(format!("profiles-group-rows-{key}")).px(px(8.));
                    for node in nodes {
                        rows = rows.child(self.profile_row(
                            node,
                            sub,
                            draggable,
                            &order,
                            status.as_ref(),
                            cx,
                        ));
                        if self
                            .profiles
                            .editing
                            .as_ref()
                            .is_some_and(|(name, _)| name == &node.name)
                        {
                            rows = rows.child(self.profile_editor(cx));
                        }
                    }
                    list = list.child(rows);
                    child_index += 1;
                }
            }
            if let Some(group) = sticky_group {
                let top = next_top
                    .map(|next| (next - sticky_height).min(px(0.)))
                    .unwrap_or(px(0.));
                sticky = Some(
                    div()
                        .id("profiles-sticky-header")
                        // Полупрозрачный фон заголовка рисуется поверх фона панели.
                        .bg(self.p.bg)
                        .block_mouse_except_scroll()
                        .absolute()
                        .left_0()
                        .right_0()
                        .top(top)
                        .child(self.profile_header(group, cx).h(sticky_height)),
                );
            }
        }
        body.child(
            col()
                .relative()
                .flex_1()
                .min_h_0()
                .overflow_hidden()
                .child(list)
                .children(sticky),
        )
    }
}
fn profile_sub_title(sub: &Subscription) -> String {
    if sub.name.is_empty() {
        sub.url
            .strip_prefix("https://")
            .unwrap_or(&sub.url)
            .to_string()
    } else {
        sub.name.clone()
    }
}

fn profile_alive(nodes: &[&ProfileInfo], probes: &HashMap<&str, &Probe>) -> (usize, bool) {
    let measured = nodes
        .iter()
        .filter_map(|node| probes.get(node.name.as_str()))
        .collect::<Vec<_>>();
    (
        measured
            .iter()
            .filter(|probe| probe.latency_ms.is_some())
            .count(),
        !measured.is_empty(),
    )
}

fn profile_moved(order: &[String], from: &str, to: &str) -> Option<Vec<String>> {
    let source = seat(order, from);
    let target = seat(order, to);
    if source == target || source == usize::MAX || target == usize::MAX {
        return None;
    }
    let mut next = order.to_vec();
    let entry = next.remove(source);
    next.insert(target, entry);
    Some(next)
}

struct DragLabel(String);
impl Render for DragLabel {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .px(px(8.))
            .py(px(4.))
            .rounded_md()
            .bg(rgb(0x262a30))
            .text_color(rgb(0xffffff))
            .child(self.0.clone())
    }
}

impl Shell {
    fn profile_drag(
        &self,
        el: Stateful<Div>,
        payload: DragProfile,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let target = payload.clone();
        let over = payload.clone();
        let dragged = self
            .profiles
            .drag_order
            .as_ref()
            .is_some_and(|(current, _)| {
                current.name == payload.name && current.subscription == payload.subscription
            });
        el.when(dragged, |el| el.opacity(0.4))
            .on_drag(payload, |drag, _, _, cx| {
                cx.new(|_| DragLabel(drag.label.clone()))
            })
            .on_drag_move(
                cx.listener(move |this, event: &DragMoveEvent<DragProfile>, _, cx| {
                    let drag = event.drag(cx);
                    if (this.demo && !demo::profile_audit())
                        || drag.subscription != over.subscription
                        || drag.group != over.group
                        || drag.name == over.name
                        || !event.bounds.contains(&event.event.position)
                    {
                        return;
                    }
                    let previous = this
                        .profiles
                        .drag_order
                        .as_ref()
                        .filter(|(old, _)| old == drag)
                        .map(|(_, order)| order.as_slice())
                        .unwrap_or(drag.order.as_ref());
                    if let Some(next) = profile_moved(previous, &drag.name, &over.name) {
                        this.profiles.drag_order = Some((drag.clone(), next));
                        cx.notify();
                    }
                }),
            )
            .on_drop(cx.listener(move |this, drag: &DragProfile, _, cx| {
                let pending = this.profiles.drag_order.take();
                if this.demo && !demo::profile_audit() {
                    return;
                }
                let compatible =
                    drag.subscription == target.subscription && drag.group == target.group;
                let next = pending
                    .filter(|(old, _)| old == drag)
                    .map(|(_, next)| next)
                    .or_else(|| {
                        compatible
                            .then(|| profile_moved(&drag.order, &drag.name, &target.name))
                            .flatten()
                    });
                if let Some(next) = next {
                    this.profile_commit_order(drag, next, cx);
                }
            }))
    }

    fn profile_commit_order(
        &mut self,
        drag: &DragProfile,
        next: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        if drag.order.as_ref() == next.as_slice() {
            cx.notify();
            return;
        }
        let (profiles, subscriptions) = if drag.subscription {
            self.profiles.sub_order = next.clone();
            (Vec::new(), next)
        } else {
            self.profiles.order = next.clone();
            (next, Vec::new())
        };
        self.act_then(
            Request::SetOrder {
                profiles,
                subscriptions,
            },
            cx,
            |this, _, cx| {
                this.profiles.order.clear();
                this.profiles.sub_order.clear();
                cx.notify();
            },
        );
    }

    fn profile_menu_button(
        &self,
        id: String,
        items: Vec<Item>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let p = self.p;
        row()
            .id(id)
            .size(px(32.))
            .flex_none()
            .justify_center()
            .rounded(px(4.))
            .cursor_pointer()
            .hover(move |el| el.bg(p.hover))
            .active(move |el| el.bg(p.press))
            .when(
                self.profiles.menu.is_none() && self.profiles.overlay.is_none(),
                |el| el.tooltip(tip(self.t("actions"))),
            )
            .child(icon("more", 16., p.ink))
            .tab_index(0)
            .on_click(cx.listener(move |this, e: &ClickEvent, win, cx| {
                cx.stop_propagation();
                this.profiles
                    .set_menu(e.position(), items.clone(), win.viewport_size());
                cx.notify();
            }))
    }

    fn profile_tool_button(
        &self,
        id: String,
        item: Item,
        image: Option<&str>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let p = self.p;
        self.btn(id, "", false)
            .tab_index(0)
            .tab_stop(!item.disabled)
            .border_0()
            .bg(gpui::transparent_black())
            .hover(move |el| {
                let el = el.bg(p.hover);
                if item.danger {
                    el.text_color(p.fault)
                } else {
                    el
                }
            })
            .when(item.disabled, |el| el.opacity(0.4))
            .when_some(image, |el, name| el.child(icon(name, 14., p.accent)))
            .child(item.label.clone())
            .tooltip(tip(item.hint.clone()))
            .on_click(
                cx.listener(move |this, _, win, cx| this.profile_pick_item(item.clone(), win, cx)),
            )
    }

    fn profile_sub_menu(&self, sub: &Subscription) -> Vec<Item> {
        let mut refresh = Item::new(
            self.t("refresh"),
            self.tr("refreshSubscription", &[&sub.url]),
            Action::Refresh(vec![sub.url.clone()]),
        );
        refresh.disabled = self.busy != 0;
        let edit = Item::new(
            self.t("editSubscription"),
            String::new(),
            Action::Rename(sub.clone()),
        );
        let mut export = Item::new(
            self.t("exportLinks"),
            self.t("exportLinksHint"),
            Action::Export(sub.nodes.clone()),
        );
        export.disabled = sub.nodes.is_empty();
        let mut remove = Item::new(
            self.t("unsubscribe"),
            self.tr("removeSubscription", &[&sub.url]),
            Action::Request(Request::RemoveSubscription {
                url: sub.url.clone(),
            }),
        );
        remove.danger = true;
        remove.confirm = true;
        vec![refresh, edit, export, remove]
    }

    fn profile_refresh_button(
        &self,
        sub: &Subscription,
        suffix: &str,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let url = sub.url.clone();
        let disabled = self.busy != 0;
        self.ib(
            format!("profiles-refresh-{suffix}-{url}"),
            "refresh",
            self.tr("refreshSubscription", &[&url]),
        )
        .when(disabled, |el| el.opacity(0.4))
        .on_click(cx.listener(move |this, _, _, cx| {
            cx.stop_propagation();
            if !disabled {
                this.profile_refresh(vec![url.clone()], cx);
            }
        }))
    }

    fn profile_quota(&self, sub: &Subscription) -> (String, String, Hsla, f32) {
        let Some(quota) = &sub.quota else {
            return (String::new(), String::new(), self.p.muted, 0.);
        };
        let used = quota.upload.saturating_add(quota.download);
        let date = i64::try_from(quota.expire)
            .ok()
            .filter(|n| *n > 0)
            .and_then(|n| chrono::DateTime::from_timestamp(n, 0));
        let days = date.map(|date| (date - chrono::Utc::now()).num_seconds() as f64 / 86400.);
        let expired = days.is_some_and(|days| days < 0.);
        let low =
            quota.total > 0 && quota.total.saturating_sub(used) as f64 / (quota.total as f64) < 0.1;
        let tone = if expired {
            self.p.fault
        } else if low || days.is_some_and(|days| days < 3.) {
            self.p.wait
        } else {
            self.p.muted
        };
        let amount = if quota.total > 0 {
            self.tr("quotaOf", &[&self.bytes(used), &self.bytes(quota.total)])
        } else if used > 0 {
            self.tr("quotaUsedNoLimit", &[&self.bytes(used)])
        } else {
            String::new()
        };
        let expires = if let Some(date) = date {
            if expired {
                self.t("quotaExpired")
            } else {
                self.tr(
                    "quotaUntil",
                    &[&date.with_timezone(&chrono::Local).format("%d.%m.%Y")],
                )
            }
        } else {
            String::new()
        };
        let fraction = if quota.total == 0 {
            0.
        } else {
            (used as f64 / quota.total as f64).clamp(0., 1.) as f32
        };
        (amount, expires, tone, fraction)
    }

    fn profile_strip(
        &self,
        groups: &[(Option<&Subscription>, Vec<&ProfileInfo>)],
        probes: &HashMap<&str, &Probe>,
        filter: Option<&str>,
        note: &str,
        order: Option<&std::sync::Arc<[String]>>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let all = groups
            .iter()
            .flat_map(|(_, nodes)| nodes.iter().copied())
            .collect::<Vec<_>>();
        let mut strip = row()
            .id("profiles-sub-strip")
            .items_stretch()
            .min_w_0()
            .flex_shrink_0()
            .overflow_x_scroll()
            .track_scroll(&self.profiles.strip_scroll)
            .on_scroll(cx.listener(|this, event: &ScrollEvent, _, cx| {
                let delta = match event.delta {
                    ScrollDelta::Pixels(delta) if delta.x == px(0.) => delta.y,
                    ScrollDelta::Lines(delta) if delta.x == 0. => px(delta.y * 24.),
                    _ => return,
                };
                let scroll = &this.profiles.strip_scroll;
                let maximum = scroll.max_offset().x;
                if maximum > px(0.) && delta != px(0.) {
                    let offset = (scroll.offset().x + delta).clamp(-maximum, px(0.));
                    scroll.set_offset(point(offset, px(0.)));
                    this.profiles.menu = None;
                    cx.notify();
                }
            }))
            .border_b_1()
            .border_color(self.p.edge);
        let every = std::iter::once((None, all.as_slice())).chain(
            groups
                .iter()
                .filter_map(|(sub, nodes)| sub.map(|sub| (Some(sub), nodes.as_slice()))),
        );
        for (index, (sub, nodes)) in every.enumerate() {
            let url = sub.map(|sub| sub.url.clone());
            let key = url.as_deref().unwrap_or_default();
            let selected = filter == url.as_deref();
            let title = sub
                .map(profile_sub_title)
                .unwrap_or_else(|| self.t("allSubs"));
            let (alive, measured) = profile_alive(nodes, probes);
            let count = if measured {
                format!("{alive}/{}", nodes.len())
            } else {
                nodes.len().to_string()
            };
            let (amount, expires, tone, fraction) = sub
                .map(|sub| self.profile_quota(sub))
                .unwrap_or((String::new(), String::new(), self.p.muted, 0.));
            let amount_visible = sub
                .and_then(|sub| sub.quota.as_ref())
                .is_some_and(|quota| quota.total > 0);
            let caption = if sub.is_some() {
                format!("{} · {title}", self.t("subFilter"))
            } else {
                title.clone()
            };
            let tooltip = [
                caption,
                if measured {
                    self.tr("groupAlive", &[&alive, &nodes.len()])
                } else {
                    String::new()
                },
                amount.clone(),
                expires.clone(),
            ]
            .into_iter()
            .filter(|text| !text.is_empty())
            .collect::<Vec<_>>()
            .join("\n");
            let pick = url.clone();
            let hover = self.p.hover;
            let info = row()
                .gap(px(8.))
                .min_w_0()
                .child(
                    div()
                        .min_w_0()
                        .truncate()
                        .font_weight(FontWeight::SEMIBOLD)
                        .text_size(px(13.))
                        .child(title),
                )
                .when(sub.is_none() && !note.is_empty(), |row| {
                    row.child(
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.))
                            .text_color(self.p.faint)
                            .child(note.to_string()),
                    )
                })
                .child(
                    div()
                        .flex_none()
                        .text_size(px(12.))
                        .font_family("Geist Mono")
                        .text_color(if measured && alive == 0 {
                            self.p.fault
                        } else {
                            self.p.muted
                        })
                        .child(count),
                );
            let content = col()
                .id(format!("profiles-strip-select-{key}"))
                .tab_index(0)
                .w_full()
                .h_full()
                .justify_center()
                .gap(px(2.))
                .px(px(16.))
                .py(px(6.))
                .cursor_pointer()
                .tooltip(tip(tooltip))
                .on_click(cx.listener(move |this, _, _, cx| {
                    this.profiles.sub_filter = if selected { None } else { pick.clone() };
                    this.profiles.scroll.set_offset(point(px(0.), px(0.)));
                    this.profiles
                        .strip_scroll
                        .scroll_to_item(if selected { 0 } else { index });
                    cx.notify();
                }))
                .child(info.when(sub.is_some() && selected, |el| el.pr(px(48.))))
                .when(amount_visible, |el| {
                    el.child(
                        row()
                            .gap(px(8.))
                            .child(
                                div()
                                    .h(px(4.))
                                    .flex_1()
                                    .min_w(px(24.))
                                    .bg(self.p.sunken)
                                    .rounded_full()
                                    .child(
                                        div()
                                            .h_full()
                                            .w(relative(fraction))
                                            .rounded_full()
                                            .bg(tone),
                                    ),
                            )
                            .child(div().text_size(px(12.)).text_color(tone).child(amount)),
                    )
                })
                .when(!expires.is_empty(), |el| {
                    el.child(
                        div()
                            .text_size(px(12.))
                            .text_color(tone)
                            .truncate()
                            .child(expires),
                    )
                });
            let mut cell = col()
                .id(format!("profiles-strip-{key}"))
                .relative()
                .flex_1()
                .flex_shrink_0()
                .min_w(px(if selected && sub.is_some() {
                    224.
                } else {
                    160.
                }))
                .hover(move |el| el.bg(hover))
                .when(selected, |el| {
                    el.bg(self.p.hover).border_b_2().border_color(self.p.accent)
                })
                .child(content);
            if let Some(sub) = sub {
                let menu = self.profile_sub_menu(sub);
                let items = menu.clone();
                cell = cell.on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, e: &MouseDownEvent, win, cx| {
                        this.profiles
                            .set_menu(e.position, items.clone(), win.viewport_size());
                        cx.notify();
                    }),
                );
                if selected {
                    cell = cell.child(
                        row()
                            .absolute()
                            .right(px(4.))
                            .top(px(3.))
                            .child(self.profile_refresh_button(sub, "strip", cx).size(px(24.)))
                            .child(
                                self.profile_menu_button(
                                    format!("profiles-strip-menu-{key}"),
                                    menu,
                                    cx,
                                )
                                .size(px(24.)),
                            ),
                    );
                }
                if let Some(order) = order {
                    cell = self.profile_drag(
                        cell,
                        DragProfile {
                            group: None,
                            name: key.into(),
                            label: profile_sub_title(sub),
                            order: order.clone(),
                            subscription: true,
                        },
                        cx,
                    );
                }
            }
            strip = strip.child(cell);
        }
        strip
    }

    fn profile_subscription_editor(&mut self, cx: &mut Context<Self>) -> Option<AnyElement> {
        let url = self.profiles.renaming.clone()?;
        let original = self
            .status
            .as_ref()?
            .subscriptions
            .iter()
            .find(|sub| sub.url == url)?;
        let name_text = self.value(NAME, cx);
        let address_text = self.value(SUB_URL, cx);
        let changed = name_text.trim() != original.name.trim() || address_text.trim() != url;
        let disabled = self.busy != 0 || !changed || address_text.trim().is_empty();
        let name = self.input(NAME, self.t("subName"), cx);
        let address = self.input(SUB_URL, self.t("subAddress"), cx);
        let error = self.profiles.sub_error.clone();
        let body = col()
            .gap(px(12.))
            .child(col().gap(px(4.)).child(self.t("subName")).child(name))
            .child(col().gap(px(4.)).child(self.t("subAddress")).child(address))
            .child(
                div()
                    .text_size(px(12.))
                    .text_color(if error.is_some() {
                        self.p.fault
                    } else {
                        self.p.muted
                    })
                    .child(error.unwrap_or_else(|| self.t("subAddressHint"))),
            );
        let footer = row()
            .w_full()
            .justify_end()
            .gap(px(8.))
            .child(
                self.btn("profiles-cancel-sub", self.t("cancel"), false)
                    .tab_index(0)
                    .on_click(cx.listener(|this, _, win, cx| this.profile_close_overlay(win, cx))),
            )
            .child(
                self.btn("profiles-save-sub", self.t("save"), true)
                    .tab_index(0)
                    .when(disabled, |el| el.opacity(0.4))
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if !disabled {
                            this.profile_rename(cx);
                        }
                    })),
            );
        Some(self.profile_modal(self.t("editSubscription"), body.child(footer), cx))
    }

    fn profile_header(&self, group: GroupHeader<'_>, cx: &mut Context<Self>) -> Stateful<Div> {
        let GroupHeader {
            sub,
            count,
            total,
            alive,
            measured,
            stripped,
            collapsed,
            order,
        } = group;
        let key = sub.map_or("", |sub| sub.url.as_str());
        let title = sub
            .map(profile_sub_title)
            .unwrap_or_else(|| self.t("ownProfiles"));
        let expanded_key = key.to_string();
        let name_id = ElementId::from(SharedString::from(format!("subscription-title-{key}")));
        let p = self.p;
        let label = row()
            .id(format!("profiles-group-toggle-{key}"))
            .tab_index(0)
            .flex_1()
            .min_w_0()
            .gap(px(8.))
            .h_full()
            .cursor_pointer()
            .child(icon(
                if collapsed { "chevron" } else { "expand" },
                12.,
                p.muted,
            ))
            .child(if sub.is_some() {
                self.selectable_block(name_id.clone(), title, None, cx)
                    .min_w_0()
                    .truncate()
                    .into_any_element()
            } else {
                div().min_w_0().truncate().child(title).into_any_element()
            })
            .when_some(sub, |el, sub| el.tooltip(tip(sub.url.clone())))
            .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                if matches!(event, ClickEvent::Mouse(_)) && this.has_selection(&name_id) {
                    return;
                }
                if !this.profiles.collapsed.remove(&expanded_key) {
                    this.profiles.collapsed.insert(expanded_key.clone());
                }
                cx.notify();
            }));
        let count = count.to_string();
        let mut header = row()
            .id(format!("profiles-group-{key}"))
            .group(format!("profiles-head-hover-{key}"))
            .h(px(36.))
            .flex_shrink_0()
            .pl(px(16.))
            .pr(px(8.))
            .gap(px(8.))
            .bg(p.hover)
            .border_b_1()
            .border_color(p.edge)
            .text_size(px(13.))
            .font_weight(FontWeight::SEMIBOLD)
            .hover(move |el| el.bg(p.tile))
            .child(label);
        if let Some(sub) = sub
            && !stripped
        {
            let (amount, expires, tone, fraction) = self.profile_quota(sub);
            let full = [amount, expires]
                .into_iter()
                .filter(|s| !s.is_empty())
                .collect::<Vec<_>>()
                .join(" · ");
            if !full.is_empty() {
                let display = if self.profile_pane_width() < 430. {
                    let quota = sub.quota.as_ref().unwrap();
                    let amount = if quota.total > 0 {
                        format!("{:.0}%", fraction * 100.)
                    } else if quota.upload != 0 || quota.download != 0 {
                        self.bytes(quota.upload.saturating_add(quota.download))
                    } else {
                        String::new()
                    };
                    let expiry = if let Ok(expire) = i64::try_from(quota.expire)
                        && expire > 0
                        && let Some(date) = chrono::DateTime::from_timestamp(expire, 0)
                    {
                        if date < chrono::Utc::now() {
                            self.t("quotaExpired")
                        } else {
                            date.with_timezone(&chrono::Local)
                                .format("%d.%m")
                                .to_string()
                        }
                    } else {
                        String::new()
                    };
                    [amount, expiry]
                        .into_iter()
                        .filter(|s| !s.is_empty())
                        .collect::<Vec<_>>()
                        .join(" · ")
                } else {
                    full.clone()
                };
                header = header.child(
                    div()
                        .id(format!("profiles-quota-{key}"))
                        .max_w(px(if self.profile_pane_width() < 430. {
                            96.
                        } else {
                            216.
                        }))
                        .truncate()
                        .text_size(px(12.))
                        .text_color(tone)
                        .font_weight(FontWeight::NORMAL)
                        .tooltip(tip(format!("{full}\n{}", self.t("quotaHint"))))
                        .child(display),
                );
            }
        }
        header = header.child(
            div()
                .id(format!("profiles-count-{key}"))
                .text_size(px(12.))
                .font_weight(FontWeight::NORMAL)
                .text_color(p.muted)
                .when(measured, |el| {
                    el.tooltip(tip(self.tr("groupAlive", &[&alive, &total])))
                })
                .child(count),
        );
        let action_size = px(28.);
        let action_gap = px(2.);
        if let Some(sub) = sub {
            let items = self.profile_sub_menu(sub);
            let right_click = items.clone();
            let group = format!("profiles-head-hover-{key}");
            header = header
                .child(
                    row()
                        .gap(action_gap)
                        .child(
                            self.profile_refresh_button(sub, "head", cx)
                                .size(action_size)
                                .opacity(0.)
                                .group_hover(group.clone(), |el| el.opacity(1.)),
                        )
                        .child(
                            self.profile_menu_button(format!("profiles-sub-menu-{key}"), items, cx)
                                .size(action_size)
                                .opacity(0.)
                                .group_hover(group, |el| el.opacity(1.)),
                        ),
                )
                .on_mouse_down(
                    MouseButton::Right,
                    cx.listener(move |this, e: &MouseDownEvent, win, cx| {
                        this.profiles.set_menu(
                            e.position,
                            right_click.clone(),
                            win.viewport_size(),
                        );
                        cx.notify();
                    }),
                );
            if let Some(order) = order {
                header = self.profile_drag(
                    header,
                    DragProfile {
                        group: None,
                        name: key.into(),
                        label: profile_sub_title(sub),
                        order: order.clone(),
                        subscription: true,
                    },
                    cx,
                );
            }
        } else {
            header = header.child(div().flex_shrink_0().w(action_size * 2. + action_gap));
        }
        header
    }

    fn profile_rename(&mut self, cx: &mut Context<Self>) {
        if self.demo && !demo::profile_audit() || self.busy != 0 {
            return;
        }
        let Some(url) = self.profiles.renaming.clone() else {
            return;
        };
        let new_url = self.value(SUB_URL, cx).trim().to_string();
        if new_url.is_empty() {
            return;
        }
        let name = self.value(NAME, cx).trim().to_string();
        if self
            .status
            .as_ref()
            .and_then(|status| status.subscriptions.iter().find(|sub| sub.url == url))
            .is_none_or(|sub| sub.url == new_url && sub.name.trim() == name)
        {
            return;
        }
        self.profiles.sub_error = None;
        let editor_id = self.profiles.sub_editor_id;
        self.act_local(
            Request::EditSubscription {
                url: url.clone(),
                new_url: new_url.clone(),
                name,
            },
            cx,
            move |this, reply, cx| {
                if this.profiles.renaming.as_ref() != Some(&url)
                    || this.profiles.sub_editor_id != editor_id
                {
                    return;
                }
                match reply {
                    Some(Response::Error { message }) => this.profiles.sub_error = Some(message),
                    Some(_) => {
                        this.profiles.renaming = None;
                        this.profiles.overlay = None;
                        this.inputs.remove(NAME);
                        this.inputs.remove(SUB_URL);
                        if this.profiles.sub_filter.as_ref() == Some(&url) {
                            this.profiles.sub_filter = Some(new_url);
                        }
                    }
                    None => {}
                }
                cx.notify();
            },
        );
    }

    fn profile_row(
        &self,
        item: &ProfileInfo,
        sub: Option<&Subscription>,
        draggable: bool,
        order: &std::sync::Arc<[String]>,
        status: Option<&Status>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let name = &item.name;
        let active = status.and_then(|s| s.profile.as_ref()) == Some(name);
        let tunnel = status.map(|s| s.tunnel).unwrap_or(Tunnel::Off);
        let live = active && tunnel != Tunnel::Off;
        let probe = status.and_then(|s| s.probes.iter().find(|p| p.name == *name));
        let browsing = status.is_some_and(|s| {
            s.browser_profiles
                .iter()
                .any(|b| b.node == *name && s.browsers.contains(&b.name))
        });
        let mut items = Vec::new();
        if !live {
            items.push(Item::new(
                self.t("turnOn"),
                String::new(),
                Action::Request(Request::On {
                    profile: name.clone(),
                }),
            ));
        }
        let mut test = Item::new(
            self.t("testOne"),
            self.t("testOneHint"),
            Action::Request(Request::TestProfiles {
                only: Some(vec![name.clone()]),
            }),
        );
        test.disabled = self.busy != 0 || status.is_some_and(|s| s.testing.is_some());
        items.push(test);
        let mut favorite = Item::new(
            self.t("favoriteItem"),
            self.t("favorite"),
            Action::Request(Request::SetFavorite {
                name: name.clone(),
                on: !item.favorite,
            }),
        );
        favorite.mark = item.favorite;
        items.push(favorite);
        items.push(Item::new(
            self.t("copyLink"),
            self.t("copyLinkHint"),
            Action::Node(name.clone(), NodeAction::Copy),
        ));
        items.push(Item::new(
            self.t("showQr"),
            self.t("showQrHint"),
            Action::Node(name.clone(), NodeAction::Qr),
        ));
        items.push(Item::new(
            if sub.is_some() {
                self.t("editAsOwn")
            } else {
                self.t("edit")
            },
            if sub.is_some() {
                self.t("editAsOwnHint")
            } else {
                self.tr("editProfile", &[name])
            },
            Action::Node(
                name.clone(),
                if sub.is_some() {
                    NodeAction::EditOwn
                } else {
                    NodeAction::Edit
                },
            ),
        ));
        let mut remove = Item::new(
            self.t("remove"),
            if sub.is_some() {
                self.t("removeFromSubHint")
            } else {
                self.tr("removeProfile", &[name])
            },
            Action::Request(Request::RemoveProfile { name: name.clone() }),
        );
        remove.danger = true;
        remove.confirm = live || browsing;
        items.push(remove);
        let right_click = items.clone();
        let (prefix, title) = profile_flag(name);
        let measured_code = probe
            .and_then(|probe| probe.code.clone())
            .filter(|code| code.len() == 2 && code.bytes().all(|c| c.is_ascii_alphabetic()));
        let title = if measured_code
            .as_ref()
            .zip(prefix.as_ref())
            .is_some_and(|(a, b)| !a.eq_ignore_ascii_case(b))
        {
            name.clone()
        } else {
            title
        };
        let code = measured_code.or(prefix);
        let rail = match tunnel {
            Tunnel::Up => self.p.open,
            Tunnel::Connecting => self.p.wait,
            Tunnel::Down => self.p.closed,
            Tunnel::Off => self.p.accent,
        };
        let pick = name.clone();
        let toggle = name.clone();
        let hovered = self.profiles.hovered.as_ref() == Some(name);
        let picked = self.profiles.selected.contains(name);
        let any_picked = !self.profiles.selected.is_empty();
        let mark = code
            .map(|code| flag(&code, 14.))
            .unwrap_or_else(|| icon("server", 14., self.p.faint));
        let country = probe.and_then(|p| p.country.clone()).or_else(|| {
            if active && tunnel == Tunnel::Up {
                status.and_then(|s| s.country.clone())
            } else {
                None
            }
        });
        let p = self.p;
        let hover_name = name.clone();
        let group = format!("profiles-row-hover-{name}");
        let mut el = row()
            .id(format!("profiles-row-{name}"))
            .group(group.clone())
            .relative()
            .h(px(34.))
            .gap(px(8.))
            .pl(px(8.))
            .pr(px(4.))
            .rounded(px(4.))
            .hover(move |el| el.bg(p.hover))
            .on_hover(cx.listener(move |this, inside: &bool, _, cx| {
                if *inside {
                    this.profiles.hovered = Some(hover_name.clone());
                } else if this.profiles.hovered.as_ref() == Some(&hover_name) {
                    this.profiles.hovered = None;
                }
                cx.notify();
            }))
            .when(active || picked, |el| el.bg(p.press))
            .when(picked, |el| el.bg(p.accent.opacity(0.2)))
            .when(active, |el| {
                el.child(
                    div()
                        .absolute()
                        .left_0()
                        .top(px(9.))
                        .h(px(16.))
                        .w(px(3.))
                        .rounded_full()
                        .bg(rail),
                )
            })
            .child(
                row()
                    .id(format!("profiles-flag-{name}"))
                    .tab_index(0)
                    .w(px(20.))
                    .flex_shrink_0()
                    .justify_center()
                    .cursor_pointer()
                    .child(if hovered || any_picked {
                        self.check(picked)
                    } else {
                        mark
                    })
                    .tooltip(tip(if hovered || any_picked {
                        self.tr("selectRow", &[name])
                    } else {
                        country.unwrap_or_default()
                    }))
                    .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                        this.profile_select(&toggle, event.modifiers(), true, cx);
                    })),
            )
            .child(
                row()
                    .id(format!("profile-pick-{name}"))
                    .tab_index(0)
                    .flex_1()
                    .min_w_0()
                    .gap(px(8.))
                    .py(px(4.))
                    .when(!live || any_picked, |el| el.cursor_pointer())
                    .focus_visible(move |style| style.bg(p.hover))
                    .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                        if !this.profile_select(&pick, event.modifiers(), false, cx) && !live {
                            this.act(
                                Request::On {
                                    profile: pick.clone(),
                                },
                                cx,
                            );
                        }
                    }))
                    .tooltip(tip(if item.server.is_empty() {
                        name.clone()
                    } else {
                        format!("{name} · {} → {}", item.kind, item.server)
                    }))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(13.))
                            .when(active, |el| el.font_weight(FontWeight::SEMIBOLD))
                            .child(title),
                    )
                    .when(
                        self.profile_pane_width() >= 430.
                            && active
                            && matches!(tunnel, Tunnel::Up | Tunnel::Connecting),
                        |el| {
                            el.child(
                                div()
                                    .flex_shrink_0()
                                    .text_size(px(12.))
                                    .text_color(rail)
                                    .child(self.t(if tunnel == Tunnel::Up {
                                        "rowConnected"
                                    } else {
                                        "connecting"
                                    })),
                            )
                        },
                    )
                    .when(
                        hovered && (!item.server.is_empty() || !item.kind.is_empty()),
                        |el| {
                            let info = [item.kind.as_str(), item.server.as_str()]
                                .into_iter()
                                .filter(|part| !part.is_empty())
                                .collect::<Vec<_>>()
                                .join(" · ");
                            el.child(
                                div()
                                    .min_w_0()
                                    .truncate()
                                    .text_size(px(12.))
                                    .font_family("Geist Mono")
                                    .text_color(p.faint)
                                    .child(info),
                            )
                        },
                    ),
            );
        for (visible, image, hint, tone) in [
            (item.plain, "lockOpen", "plainHint", self.p.wait),
            (browsing, "browser", "browserOnHint", self.p.accent),
            (item.favorite, "star", "favorite", self.p.accent),
        ] {
            if visible {
                el = el.child(
                    div()
                        .id(format!("profiles-{image}-{name}"))
                        .flex_shrink_0()
                        .tooltip(tip(self.t(hint)))
                        .child(icon(image, 14., tone)),
                );
            }
        }
        let phase = status
            .and_then(|s| s.testing.as_ref())
            .and_then(|run| run.profiles.get(name));
        let verdict_cell = div()
            .id(format!("profiles-verdict-{name}"))
            .w(px(if self.profile_pane_width() < 760. {
                64.
            } else {
                96.
            }))
            .flex_shrink_0()
            .text_right()
            .truncate()
            .font_family("Geist Mono")
            .text_size(px(12.));
        el = el.child(if let (None, Some(probe)) = (phase, probe) {
            let (verdict, hint, color) = if let Some(ms) = probe.latency_ms {
                let hint = self
                    .profile_ago(probe.at)
                    .map(|ago| self.tr("measured", &[&ago]))
                    .unwrap_or_default();
                let hint = if tunnel == Tunnel::Up {
                    if hint.is_empty() {
                        self.t("latencyThroughTunnel")
                    } else {
                        format!("{hint} Â· {}", self.t("latencyThroughTunnel"))
                    }
                } else {
                    hint
                };
                (
                    self.latency(ms),
                    hint,
                    if ms < 120 {
                        self.p.open
                    } else if ms < 300 {
                        self.p.muted
                    } else {
                        self.p.wait
                    },
                )
            } else {
                (
                    probe.brief.clone().unwrap_or_else(|| self.t("probeFailed")),
                    probe.error.clone().unwrap_or_else(|| self.t("probeFailed")),
                    self.p.fault,
                )
            };
            verdict_cell.text_color(color).tooltip(tip(hint)).child(verdict)
        } else if phase == Some(&TestPhase::Running) {
            let indicator = div().text_size(px(10.)).text_color(self.p.accent).child("•••");
            verdict_cell
                .tooltip(tip(self.t("probeRunning")))
                .child(if cx.reduce_motion() {
                    indicator.into_any_element()
                } else {
                    indicator
                        .with_animation(
                            format!("profiles-probe-motion-{name}"),
                            Animation::new(Duration::from_millis(1200)).repeat(),
                            |indicator, t| indicator.opacity(0.65 + 0.35 * (std::f32::consts::TAU * t).cos()),
                        )
                        .into_any_element()
                })
        } else {
            let hint = if phase == Some(&TestPhase::Queued) {
                "probeQueued"
            } else {
                "probeUntested"
            };
            verdict_cell.text_color(self.p.muted).tooltip(tip(self.t(hint))).child("—")
        });
        el = el
            .child(
                self.profile_menu_button(format!("profiles-node-menu-{name}"), items, cx)
                    .opacity(if hovered { 1. } else { 0. })
                    .focus_visible(|el| el.opacity(1.)),
            )
            .on_mouse_down(
                MouseButton::Right,
                cx.listener(move |this, e: &MouseDownEvent, win, cx| {
                    this.profiles
                        .set_menu(e.position, right_click.clone(), win.viewport_size());
                    cx.notify();
                }),
            );
        if draggable {
            el = self.profile_drag(
                el,
                DragProfile {
                    group: sub.map(|sub| sub.url.clone()),
                    name: name.clone(),
                    label: name.clone(),
                    order: order.clone(),
                    subscription: false,
                },
                cx,
            );
        }
        el
    }
}

fn profile_flag(name: &str) -> (Option<String>, String) {
    let mut chars = name.chars();
    let code = chars.next().zip(chars.next()).and_then(|(a, b)| {
        let base = '🇦' as u32;
        let to_ascii = |c: char| {
            ((base..base + 26).contains(&(c as u32)))
                .then(|| (c as u32 - base + b'A' as u32) as u8 as char)
        };
        Some(format!("{}{}", to_ascii(a)?, to_ascii(b)?))
    });
    let label = if code.is_some() {
        chars.as_str().trim_start()
    } else {
        name
    };
    (code, label.to_string())
}
impl Shell {
    fn profile_import(&mut self, apply: bool, win: &mut Window, cx: &mut Context<Self>) {
        let link = self.value(PASTE, cx).trim().to_string();
        if self.demo && !demo::profile_audit() || self.busy != 0 || link.is_empty() {
            return;
        }
        if !apply && !self.profiles.import_editing && has_import_editor(&link) {
            self.profiles.import_editing = true;
            self.profiles.import_note = None;
            self.profiles.preview = None;
            self.focus_input(PASTE, win, cx);
            cx.notify();
            return;
        }
        let preview = !apply && !link.starts_with('{') && link.lines().any(is_subscription_line);
        if apply && self.profiles.preview.as_deref() != Some(&link) {
            return;
        }
        self.profiles.import_note = None;
        self.profiles.preview = None;
        let session = self.profiles.overlay_session;
        let req = if preview {
            Request::Preview { link: link.clone() }
        } else {
            Request::AddProfile { link: link.clone() }
        };
        self.act_then(req, cx, move |this, reply, cx| {
            if !matches!(this.profiles.overlay, Some(Overlay::Import))
                || this.profiles.overlay_session != session
                || this.value(PASTE, cx).trim() != link
            {
                return;
            }
            match reply {
                Some(Response::Imported {
                    added,
                    kept,
                    gone,
                    skipped,
                    skipped_total,
                }) => {
                    let mut lines = vec![this.tr(
                        if preview { "previewNote" } else { "imported" },
                        &[&added, &kept, &gone],
                    )];
                    if skipped_total > 0 {
                        lines.push(this.tr("skipped", &[&skipped_total]));
                        lines.extend(skipped);
                    }
                    this.profiles.import_note =
                        Some((lines.join("\n"), added == 0 && skipped_total > 0));
                    if preview {
                        this.profiles.preview = Some(link);
                    } else {
                        this.profiles.import_editing = false;
                        this.set_value(PASTE, "", cx);
                    }
                }
                Some(Response::Error { message }) => {
                    this.profiles.import_note = Some((message, true))
                }
                Some(_) if !preview => {
                    this.profiles.import_editing = false;
                    this.set_value(PASTE, "", cx);
                }
                _ => {}
            }
            cx.notify();
        });
    }

    fn profile_import_file(&mut self, cx: &mut Context<Self>) {
        if self.demo && !demo::profile_audit() {
            return;
        }
        let session = self.profiles.overlay_session;
        let result = cx.prompt_for_paths(PathPromptOptions {
            files: true,
            directories: false,
            multiple: false,
            prompt: Some(self.t("fromFile").into()),
        });
        cx.spawn(async move |entity, cx| {
            let result = result.await;
            let _ = entity.update(cx, |this, cx| {
                if this.profiles.overlay_session != session
                    || !matches!(this.profiles.overlay, Some(Overlay::Import))
                {
                    return;
                }
                match result {
                    Ok(Ok(Some(paths))) => {
                        if let Some(path) = paths.into_iter().next() {
                            this.profile_read_file(path, cx);
                        }
                    }
                    Ok(Ok(None)) => {}
                    Ok(Err(error)) => this.profiles.import_note = Some((error.to_string(), true)),
                    Err(error) => this.profiles.import_note = Some((error.to_string(), true)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn profile_read_file(&mut self, path: std::path::PathBuf, cx: &mut Context<Self>) {
        if self.demo && !demo::profile_audit() {
            return;
        }
        let session = self.profiles.overlay_session;
        cx.spawn(async move |entity, cx| {
            let text = cx
                .background_executor()
                .spawn(async move {
                    std::fs::read(path).map(|data| {
                        String::from_utf8_lossy(&data)
                            .trim_start_matches('\u{feff}')
                            .to_owned()
                    })
                })
                .await;
            let _ = entity.update(cx, |this, cx| {
                if !matches!(this.profiles.overlay, Some(Overlay::Import))
                    || this.profiles.overlay_session != session
                {
                    return;
                }
                this.profiles.preview = None;
                match text {
                    Ok(text) => {
                        let current = this.value(PASTE, cx);
                        let text = if current.trim().is_empty() {
                            text.trim().into()
                        } else {
                            format!("{}\n{}", current.trim_end(), text.trim())
                        };
                        this.profiles.import_note = None;
                        this.set_value(PASTE, text, cx);
                    }
                    Err(error) => this.profiles.import_note = Some((error.to_string(), true)),
                }
                cx.notify();
            });
        })
        .detach();
    }

    fn profile_sniff(&self, value: &str) -> Option<String> {
        let value = value.trim();
        if value.starts_with('{') {
            return Some(self.t("sniffJson"));
        }
        let lines = value
            .lines()
            .filter(|line| !line.trim().is_empty() && !line.trim_start().starts_with('#'))
            .count();
        if lines > 1 {
            return Some(self.tr("sniffList", &[&lines]));
        }
        let lower = value.to_ascii_lowercase();
        let bare = std::sync::LazyLock::force(&BARE_PROXY).is_match(value);
        let key = if bare
            || core_config::is_proxy_url(value)
            || lower.starts_with("socks5://")
            || lower.starts_with("socks5h://")
        {
            "sniffProxy"
        } else if lower.starts_with("http://") || lower.starts_with("https://") {
            "sniffSub"
        } else if is_share_link(value) {
            "sniffLink"
        } else {
            return None;
        };
        Some(self.t(key))
    }

    fn profile_modal(
        &self,
        title: String,
        body: impl IntoElement,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let p = self.p;
        row()
            .id("profiles-modal-backdrop")
            .absolute()
            .inset_0()
            .size_full()
            .justify_center()
            .bg(rgba(0x0000004d))
            .occlude()
            .on_click(cx.listener(|this, _, win, cx| this.profile_close_overlay(win, cx)))
            .child(
                col()
                    .id("profiles-modal")
                    .tab_group()
                    .occlude()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .w(px((self.width - 32.).clamp(0., 544.)))
                    .max_h(px(self.height * 0.85))
                    .overflow_y_scroll()
                    .rounded(px(8.))
                    .border_1()
                    .border_color(p.edge)
                    .bg(p.surface)
                    .shadow_lg()
                    .gap(px(12.))
                    .px(px(20.))
                    .pt(px(16.))
                    .pb(px(20.))
                    .child(
                        row()
                            .gap(px(12.))
                            .justify_between()
                            .child(
                                div()
                                    .min_w_0()
                                    .flex_1()
                                    .truncate()
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .text_size(px(20.))
                                    .child(title.clone()),
                            )
                            .child(self.ib("profiles-close-modal", "close", title).on_click(
                                cx.listener(|this, _, win, cx| this.profile_close_overlay(win, cx)),
                            )),
                    )
                    .child(body),
            )
            .into_any_element()
    }

    fn profile_auto_overlay(
        &mut self,
        selected: &[String],
        error: Option<String>,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let candidates = self.profile_auto_candidates().cloned().collect::<Vec<_>>();
        let sources = self.profile_auto_sources(selected);
        let query = self.value(AUTO_SEARCH, cx).trim().to_lowercase();
        let name = self.input(AUTO_NAME, self.t("editName"), cx);
        let disabled =
            self.busy > 0 || self.value(AUTO_NAME, cx).trim().is_empty() || sources.len() < 2;
        let hint = if candidates.len() < 2 {
            "autoProfilesMissing"
        } else {
            "autoProfilesHint"
        };
        let mut body = col()
            .gap(px(8.))
            .child(name)
            .child(div().text_size(px(12.)).text_color(self.p.muted).child(self.t(hint)));
        if candidates.len() > 8 || !query.is_empty() {
            body = body.child(self.input(AUTO_SEARCH, self.t("searchProfiles"), cx));
        }
        let mut list = col()
            .id("profiles-auto-sources")
            .max_h(px((self.height * 0.38).clamp(92., 256.)))
            .overflow_y_scroll();
        let mut shown = 0;
        let palette = self.p;
        for profile in candidates {
            if !profile.name.to_lowercase().contains(&query)
                && !profile.server.to_lowercase().contains(&query)
            {
                continue;
            }
            shown += 1;
            let name = profile.name;
            let picked = sources.contains(&name);
            list = list.child(
                row()
                    .id(format!("profiles-auto-source-{name}"))
                    .tab_index(0)
                    .gap(px(8.))
                    .px(px(8.))
                    .py(px(4.))
                    .rounded_md()
                    .cursor_pointer()
                    .hover(move |el| el.bg(palette.hover))
                    .focus_visible(move |el| el.bg(palette.hover))
                    .child(self.check(picked))
                    .child(
                        col().min_w_0()
                            .child(div().truncate().text_size(px(13.)).child(name.clone()))
                            .child(div().truncate().text_size(px(12.)).text_color(self.p.muted).child(profile.server)),
                    )
                    .on_click(cx.listener(move |this, _, _, cx| {
                        if this.busy > 0 {
                            return;
                        }
                        if let Some(Overlay::AutoProfile { selected, .. }) = &mut this.profiles.overlay {
                            if let Some(index) = selected.iter().position(|source| source == &name) {
                                selected.remove(index);
                            } else {
                                selected.push(name.clone());
                            }
                            cx.notify();
                        }
                    })),
            );
        }
        if shown == 0 && !query.is_empty() {
            list = list.child(div().text_size(px(12.)).text_color(self.p.muted).child(self.t("autoProfilesNoMatches")));
        }
        let footer = row()
            .gap(px(8.))
            .child(
                div().flex_1().text_size(px(12.)).text_color(self.p.muted)
                    .when(!sources.is_empty(), |el| el.child(self.tr("autoProfilesSelected", &[&sources.len()]))),
            )
            .child(
                self.btn("profiles-auto-cancel", self.t("cancel"), false)
                    .tab_index(0)
                    .on_click(cx.listener(|this, _, win, cx| this.profile_close_overlay(win, cx))),
            )
            .child(
                self.btn("profiles-auto-save", self.t("save"), true)
                    .tab_index(0)
                    .when(disabled, |el| el.opacity(0.5))
                    .on_click(cx.listener(|this, _, _, cx| this.profile_save_auto(cx))),
            );
        body = body.child(list).when_some(error, |el, error| {
            el.child(div().text_size(px(12.)).text_color(self.p.fault).child(error))
        });
        self.profile_modal(self.t("createAutoProfile"), body.child(footer), cx)
    }

    pub(super) fn profiles_overlay(
        &mut self,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> Option<AnyElement> {
        match self.profiles.overlay.clone() {
            Some(Overlay::Import) => {
                let value = self.value(PASTE, cx);
                let preview = self.profiles.preview.as_deref() == Some(value.trim());
                let editing = self.profiles.import_editing;
                let disabled = self.busy != 0 || value.trim().is_empty();
                let input = self
                    .multiline(
                        PASTE,
                        self.t(if editing {
                            "editNode"
                        } else {
                            "linkPlaceholder"
                        }),
                        cx,
                    )
                    .h(px(if editing {
                        value.lines().count().clamp(5, 12) as f32 * 18. + 10.
                    } else {
                        66.
                    }))
                    .flex_1()
                    .min_w_0()
                    .on_drop(cx.listener(|this, paths: &ExternalPaths, _, cx| {
                        if let Some(path) = paths.paths().first().cloned() {
                            this.profile_read_file(path, cx);
                        }
                    }));
                let actions = col()
                    .gap(px(4.))
                    .flex_shrink_0()
                    .child(
                        self.btn(
                            "profiles-import-submit",
                            self.t(if self.busy != 0 {
                                "importing"
                            } else if editing {
                                "addProfile"
                            } else if has_import_editor(value.trim()) {
                                "edit"
                            } else {
                                "importLink"
                            }),
                            true,
                        )
                        .when(disabled, |el| el.opacity(0.5))
                        .on_click(
                            cx.listener(|this, _, win, cx| this.profile_import(false, win, cx)),
                        ),
                    )
                    .child(
                        self.btn("profiles-import-file", self.t("fromFile"), false)
                            .tab_index(0)
                            .border_0()
                            .bg(self.p.surface)
                            .tooltip(tip(self.t("fromFileHint")))
                            .on_click(cx.listener(|this, _, _, cx| this.profile_import_file(cx))),
                    );
                let mut body = col()
                    .gap(px(4.))
                    .child(row().items_start().gap(px(8.)).child(input).child(actions));
                if let Some((note, bad)) = &self.profiles.import_note {
                    body = body.child(
                        row()
                            .items_start()
                            .gap(px(8.))
                            .child(
                                div()
                                    .id("profiles-import-result")
                                    .flex_1()
                                    .min_w_0()
                                    .max_h(px(180.))
                                    .overflow_y_scroll()
                                    .text_size(px(12.))
                                    .text_color(if *bad { self.p.fault } else { self.p.muted })
                                    .child(note.clone()),
                            )
                            .when(preview, |result| {
                                result.child(
                                    self.btn("profiles-import-apply", self.t("previewApply"), true)
                                        .tab_index(0)
                                        .on_click(cx.listener(|this, _, win, cx| {
                                            this.profile_import(true, win, cx)
                                        })),
                                )
                            }),
                    );
                } else if let Some(sniffed) = self.profile_sniff(&value) {
                    body = body.child(
                        div()
                            .text_size(px(12.))
                            .text_color(self.p.muted)
                            .child(sniffed),
                    );
                }
                if value.trim().is_empty()
                    && self.status.as_ref().is_some_and(|status| !status.profiles.is_empty())
                {
                    body = body.child(
                        row()
                            .border_t_1()
                            .border_color(self.p.edge)
                            .pt(px(8.))
                            .child(self.btn("profiles-create-auto", self.t("createAutoProfile"), false)
                                .tab_index(0)
                                .on_click(cx.listener(|this, _, win, cx| this.profile_open_auto(win, cx)))),
                    );
                }
                Some(self.profile_modal(self.t("importLink"), body, cx))
            }
            Some(Overlay::AutoProfile { selected, error }) => {
                Some(self.profile_auto_overlay(&selected, error, cx))
            }
            Some(Overlay::Qr(link)) => {
                let mut body = col().items_center().gap(px(12.));
                if let Ok(qr) =
                    qrcode::QrCode::with_error_correction_level(link.as_bytes(), qrcode::EcLevel::M)
                {
                    let cells = qr.width();
                    let available = (self.width - 74.).clamp(1., 280.) as usize;
                    let module = px((available / (cells + 8)).max(1) as f32);
                    let size = module * (cells + 8) as f32;
                    body = body.child(
                        canvas(
                            |_, _, _| (),
                            move |bounds, (), window, _| {
                                window.paint_quad(fill(bounds, rgb(0xffffff)));
                                for y in 0..cells {
                                    let mut x = 0;
                                    while x < cells {
                                        if qr[(x, y)] != qrcode::Color::Dark {
                                            x += 1;
                                            continue;
                                        }
                                        let start = x;
                                        while x < cells && qr[(x, y)] == qrcode::Color::Dark {
                                            x += 1;
                                        }
                                        let origin = bounds.origin
                                            + point(
                                                module * (start + 4) as f32,
                                                module * (y + 4) as f32,
                                            );
                                        let bounds = Bounds::new(
                                            origin,
                                            gpui::size(module * (x - start) as f32, module),
                                        );
                                        window.paint_quad(fill(bounds, rgb(0x000000)));
                                    }
                                }
                            },
                        )
                        .size(size),
                    );
                }
                body = body.child(
                    self.selectable_block("qr-link", link.clone(), None, cx)
                        .w_full()
                        .text_size(px(12.))
                        .font_family("Geist Mono")
                        .text_color(self.p.muted),
                );
                let footer = row().gap(px(6.)).child(
                    self.btn("profiles-qr-copy", self.t("copyLink"), false)
                        .tab_index(0)
                        .on_click(cx.listener(move |this, _, _, cx| {
                            if !this.demo {
                                cx.write_to_clipboard(ClipboardItem::new_string(link.clone()));
                            }
                        })),
                );
                Some(self.profile_modal(self.t("showQr"), body.child(footer), cx))
            }
            Some(Overlay::EditSubscription) => {
                let editor = self.profile_subscription_editor(cx);
                if editor.is_none() {
                    self.profile_close_overlay(win, cx);
                }
                editor
            }
            Some(Overlay::Remove {
                title,
                notes,
                names,
            }) => {
                let body = col()
                    .gap(px(4.))
                    .text_size(px(13.))
                    .text_color(self.p.muted)
                    .children(notes.into_iter().map(|note| div().child(note)));
                let footer = row()
                    .w_full()
                    .justify_end()
                    .gap(px(8.))
                    .child(
                        self.btn("profiles-cancel-remove", self.t("cancel"), false)
                            .tab_index(0)
                            .on_click(
                                cx.listener(|this, _, win, cx| this.profile_close_overlay(win, cx)),
                            ),
                    )
                    .child(
                        self.btn("profiles-confirm-remove", self.t("remove"), true)
                            .tab_index(0)
                            .on_click(cx.listener(move |this, _, _, cx| {
                                this.profile_remove_many(names.clone(), cx)
                            })),
                    );
                Some(self.profile_modal(title, body.child(footer), cx))
            }
            None => {
                let (at, entries) = self.profiles.menu.clone()?;
                if self.profiles.menu_viewport != win.viewport_size() {
                    self.profiles.menu = None;
                    return None;
                }
                let height = entries.len() as f32 * 33. + 10.;
                let mut menu = col()
                    .id("profiles-menu")
                    .tab_group()
                    .absolute()
                    .left(at.x.min(px((self.width - 222.).max(0.))))
                    .top(at.y.min(px((self.height - height).max(0.))))
                    .w(px(218.))
                    .p(px(4.))
                    .rounded_md()
                    .border_1()
                    .border_color(self.p.edge)
                    .bg(self.p.surface2)
                    .shadow_md()
                    .on_mouse_down(MouseButton::Left, |_, _, cx| cx.stop_propagation());
                let accent = self.p.accent;
                let hover = self.p.hover;
                let fault = self.p.fault;
                for (i, entry) in entries.into_iter().enumerate() {
                    let armed = self.profiles.armed == Some(i);
                    let label = if armed {
                        self.t("confirmRemove")
                    } else {
                        entry.label.clone()
                    };
                    let action = entry.clone();
                    let pick = cx.listener(move |this, _: &ClickEvent, win, cx| {
                        if action.disabled {
                            return;
                        }
                        if action.confirm && this.profiles.armed != Some(i) {
                            this.profiles.armed = Some(i);
                            cx.notify();
                        } else {
                            this.profile_pick_item(action.clone(), win, cx);
                        }
                    });
                    menu = menu.child(
                        row()
                            .id(format!("profiles-menu-{i}"))
                            .tab_index(0)
                            .tab_stop(!entry.disabled)
                            .h(px(32.))
                            .w_full()
                            .gap(px(8.))
                            .px(px(8.))
                            .rounded_md()
                            .text_size(px(13.))
                            .when(armed, |el| el.text_color(fault))
                            .when(entry.disabled, |el| el.opacity(0.4))
                            .when(!entry.disabled, |el| {
                                el.cursor_pointer().hover(move |style| {
                                    let style = style.bg(hover);
                                    if entry.danger {
                                        style.text_color(fault)
                                    } else {
                                        style
                                    }
                                })
                            })
                            .when(!entry.hint.is_empty(), |el| {
                                el.tooltip(tip(entry.hint.clone()))
                            })
                            .child(
                                row()
                                    .w(px(16.))
                                    .flex_shrink_0()
                                    .justify_center()
                                    .when(entry.mark, |el| el.child(icon("check", 14., accent))),
                            )
                            .child(div().min_w_0().truncate().child(label))
                            .on_click(pick),
                    );
                }
                Some(
                    div()
                        .id("profiles-menu-backdrop")
                        .occlude()
                        .absolute()
                        .inset_0()
                        .on_mouse_down(
                            MouseButton::Left,
                            cx.listener(|this, _, _, cx| {
                                this.profiles.menu = None;
                                cx.notify();
                            }),
                        )
                        .on_mouse_down(
                            MouseButton::Right,
                            cx.listener(|this, _, _, cx| {
                                this.profiles.menu = None;
                                cx.notify();
                            }),
                        )
                        .on_scroll(cx.listener(|this, _, _, cx| {
                            this.profiles.menu = None;
                            cx.notify();
                        }))
                        .child(menu)
                        .into_any_element(),
                )
            }
        }
    }

    pub(super) fn profiles_key(
        &mut self,
        e: &KeyDownEvent,
        win: &mut Window,
        cx: &mut Context<Self>,
    ) -> bool {
        let key = &e.keystroke.key;
        let ctrl = e.keystroke.modifiers.control || e.keystroke.modifiers.platform;
        let focused = self.focused_input(win, cx);
        if key == "escape" {
            if self.profiles.overlay.is_some() {
                self.profile_close_overlay(win, cx);
                return true;
            }
            if self.profiles.menu.take().is_some() {
                cx.notify();
                return true;
            }
            if focused.as_deref() == Some(SEARCH) && !self.value(SEARCH, cx).is_empty() {
                self.set_value(SEARCH, "", cx);
                return true;
            }
            if self.profiles.renaming.take().is_some() {
                self.inputs.remove(NAME);
                self.focus.focus(win, cx);
                cx.notify();
                return true;
            }
            if self.profiles.editing.is_some() {
                self.profile_close_editor();
                self.focus.focus(win, cx);
                cx.notify();
                return true;
            }
        }
        if matches!(self.profiles.overlay, Some(Overlay::Import)) {
            if key == "enter" && focused.as_deref() == Some(PASTE) && !e.keystroke.modifiers.shift {
                self.profile_import(false, win, cx);
                return true;
            }
            return false;
        }
        if matches!(self.profiles.overlay, Some(Overlay::EditSubscription)) {
            if key == "enter" && matches!(focused.as_deref(), Some(NAME | SUB_URL)) {
                self.profile_rename(cx);
                return true;
            }
            return false;
        }
        if matches!(self.profiles.overlay, Some(Overlay::AutoProfile { .. })) {
            if key == "enter" && focused.as_deref() == Some(AUTO_NAME) {
                self.profile_save_auto(cx);
                return true;
            }
            return false;
        }
        if self.profiles.overlay.is_some() || self.profiles.menu.is_some() {
            return false;
        }
        if focused.is_none() {
            if key == "escape" && !self.profiles.selected.is_empty() {
                self.profiles.selected.clear();
                cx.notify();
                return true;
            }
            if matches!(key.as_str(), "a" | "ф")
                && ctrl
                && self
                    .profiles
                    .focus
                    .as_ref()
                    .is_some_and(|focus| focus.within_focused(win, cx))
            {
                self.profiles.selected = self.profiles.visible.iter().cloned().collect();
                cx.notify();
                return true;
            }
        }
        if matches!(key.as_str(), "f" | "а") && ctrl {
            self.profiles.begin_search();
            cx.on_next_frame(win, |this, win, cx| this.focus_input(SEARCH, win, cx));
            cx.notify();
            return true;
        }
        if !self.demo
            && matches!(key.as_str(), "v" | "м")
            && ctrl
            && focused.is_none()
            && let Some(text) = cx.read_from_clipboard().and_then(|item| item.text())
            && !text.trim().is_empty()
        {
            self.profile_import_open(text, win, cx);
            return true;
        }
        if key == "enter" && focused.as_deref() == Some(NAME) && self.profiles.renaming.is_some() {
            self.profile_rename(cx);
            return true;
        }
        if key == "enter"
            && focused.as_deref().is_some_and(profile_editor_single_line)
            && self.profiles.editing.is_some()
        {
            self.profile_edit_save(cx);
            return true;
        }
        false
    }
}

fn is_subscription_line(line: &str) -> bool {
    let line = line.trim();
    let lower = line.to_ascii_lowercase();
    (lower.starts_with("https://") || lower.starts_with("http://"))
        && !core_config::is_proxy_url(line)
}

fn is_share_link(value: &str) -> bool {
    value.split_once("://").is_some_and(|(scheme, _)| {
        scheme
            .as_bytes()
            .first()
            .is_some_and(u8::is_ascii_alphabetic)
            && scheme
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"+.-".contains(&c))
    })
}

fn has_import_editor(value: &str) -> bool {
    value.starts_with('{')
        || value.lines().map(str::trim).any(|line| {
            !line.starts_with('#')
                && !is_subscription_line(line)
                && (is_share_link(line) || BARE_PROXY.is_match(line))
        })
}

static BARE_PROXY: std::sync::LazyLock<regex::Regex> = std::sync::LazyLock::new(|| {
    regex::Regex::new(r"^(?:[^\s:/@]+:\d+(?::[^\s:@]+:\S+)?|[^\s/@]+@[^\s:/@]+:\d+)$").unwrap()
});

const EDIT_NAME: &str = "profile-edit-name";
const HOST: &str = "profile-edit-host";
const PORT: &str = "profile-edit-port";
const USER: &str = "profile-edit-user";
const PASSWORD: &str = "profile-edit-password";

fn profile_editor_single_line(field: &str) -> bool {
    matches!(field, EDIT_NAME | HOST | PORT | USER | PASSWORD)
        || field.starts_with("profile-param-key-")
        || field.starts_with("profile-param-value-")
}

struct NodeFields {
    url: url::Url,
    initial: String,
    normalized: String,
    params: Vec<usize>,
    next: usize,
}

fn profile_with_name(text: &str, want: &str, original: &str) -> String {
    if text.starts_with('{') {
        if want == original {
            return text.to_string();
        }
        if let Ok(Value::Object(mut object)) = serde_json::from_str::<Value>(text)
            && !object.contains_key("outbounds")
        {
            object.insert("tag".into(), Value::String(want.into()));
            return Value::Object(object).to_string();
        }
        return text.to_string();
    }
    let head = text.split('#').next().unwrap_or_default();
    if head
        .get(..8)
        .is_some_and(|prefix| prefix.eq_ignore_ascii_case("vmess://"))
        && !head.contains('@')
    {
        use base64::{
            Engine as _,
            engine::general_purpose::{STANDARD, STANDARD_NO_PAD},
        };
        let blob = head[8..].trim().replace('-', "+").replace('_', "/");
        if let Ok(raw) = STANDARD
            .decode(&blob)
            .or_else(|_| STANDARD_NO_PAD.decode(&blob))
            && let Ok(Value::Object(mut object)) = serde_json::from_slice::<Value>(&raw)
        {
            object.insert("ps".into(), Value::String(want.into()));
            return format!(
                "vmess://{}",
                STANDARD.encode(Value::Object(object).to_string())
            );
        }
        return text.to_string();
    }
    format!("{head}#{}", encode_component(want))
}

fn node_user_fields(scheme: &str) -> (&'static str, Option<&'static str>) {
    match scheme {
        "vless" | "vmess" => ("uuid", None),
        "trojan" | "hy2" | "hysteria2" => ("password", None),
        "ss" => ("method", Some("password")),
        "tuic" => ("uuid", Some("password")),
        "wg" | "wireguard" => ("private-key", None),
        "socks5" | "socks5h" | "http" | "https" => ("username", Some("password")),
        _ => ("", Some("")),
    }
}

fn encode_component(s: &str) -> String {
    const SET: &percent_encoding::AsciiSet = &percent_encoding::NON_ALPHANUMERIC
        .remove(b'-')
        .remove(b'_')
        .remove(b'.')
        .remove(b'!')
        .remove(b'~')
        .remove(b'*')
        .remove(b'\'')
        .remove(b'(')
        .remove(b')');
    percent_encoding::utf8_percent_encode(s, SET).to_string()
}

impl Shell {
    fn profile_load_fields(&mut self, text: &str, cx: &mut Context<Self>) {
        self.profiles.fields = None;
        let Ok(url) = url::Url::parse(text.trim()) else {
            return;
        };
        let decode = |value: &str| {
            percent_encoding::percent_decode_str(value)
                .decode_utf8_lossy()
                .to_string()
        };
        self.set_value(HOST, url.host_str().unwrap_or_default(), cx);
        self.set_value(
            PORT,
            url.port().map(|n| n.to_string()).unwrap_or_default(),
            cx,
        );
        self.set_value(USER, decode(url.username()), cx);
        self.set_value(PASSWORD, decode(url.password().unwrap_or_default()), cx);
        let mut params = Vec::new();
        for (i, (key, value)) in url.query_pairs().enumerate() {
            params.push(i);
            self.set_value(&format!("profile-param-key-{i}"), key.into_owned(), cx);
            self.set_value(&format!("profile-param-value-{i}"), value.into_owned(), cx);
        }
        let next = params.len();
        self.set_value(&format!("profile-param-key-{next}"), "", cx);
        self.set_value(&format!("profile-param-value-{next}"), "", cx);
        let mut fields = NodeFields {
            url,
            initial: text.into(),
            normalized: String::new(),
            params,
            next,
        };
        fields.normalized = self.profile_assemble(&fields, cx);
        self.profiles.fields = Some(fields);
    }

    fn profile_assemble(&self, fields: &NodeFields, cx: &App) -> String {
        let user = self.value(USER, cx);
        let pass = self.value(PASSWORD, cx);
        let secret = [user, pass]
            .iter()
            .filter(|v| !v.is_empty())
            .map(|v| encode_component(v))
            .collect::<Vec<_>>()
            .join(":");
        let at = if secret.is_empty() { "" } else { "@" };
        let host = self.value(HOST, cx);
        let port = self.value(PORT, cx);
        let colon = if port.is_empty() { "" } else { ":" };
        let params = fields
            .params
            .iter()
            .copied()
            .chain(std::iter::once(fields.next))
            .filter_map(|i| {
                let key = self.value(&format!("profile-param-key-{i}"), cx);
                if key.is_empty() {
                    return None;
                }
                let value = self.value(&format!("profile-param-value-{i}"), cx);
                Some(format!(
                    "{}={}",
                    encode_component(&key),
                    encode_component(&value)
                ))
            })
            .collect::<Vec<_>>()
            .join("&");
        let query = if params.is_empty() { "" } else { "?" };
        format!(
            "{}://{secret}{at}{host}{colon}{port}{query}{params}#{}",
            fields.url.scheme(),
            fields.url.fragment().unwrap_or_default()
        )
    }

    fn profile_editor_text(&self, cx: &App) -> String {
        if let Some(fields) = &self.profiles.fields {
            let text = self.profile_assemble(fields, cx);
            if fields.normalized == text {
                fields.initial.clone()
            } else {
                text
            }
        } else {
            self.value(NODE, cx)
        }
    }

    fn profile_edit_save(&mut self, cx: &mut Context<Self>) {
        if self.demo && !demo::profile_audit() || self.busy != 0 {
            return;
        }
        let Some((name, original)) = self.profiles.editing.clone() else {
            return;
        };
        let editor_id = self.profiles.editor_id;
        let rename = self.value(EDIT_NAME, cx).trim().to_string();
        if rename.is_empty() {
            return;
        }
        if self.profiles.own_copy {
            let text = self.profile_editor_text(cx);
            let link = profile_with_name(text.trim(), &rename, &name);
            self.profiles.edit_error = None;
            self.act_local(Request::AddProfile { link }, cx, move |this, reply, cx| {
                if this.profiles.editor_id != editor_id
                    || !this
                        .profiles
                        .editing
                        .as_ref()
                        .is_some_and(|(active, _)| *active == name)
                {
                    return;
                }
                match reply {
                    Some(Response::Error { message }) => this.profiles.edit_error = Some(message),
                    Some(Response::Imported {
                        added: 0,
                        kept,
                        skipped,
                        ..
                    }) => {
                        this.profiles.edit_error = Some(if kept > 0 {
                            this.t("nodeExists")
                        } else {
                            skipped
                                .into_iter()
                                .next()
                                .unwrap_or_else(|| this.t("nodeExists"))
                        });
                    }
                    Some(Response::Imported { .. }) => this.profile_close_editor(),
                    Some(_) => {}
                    None => {}
                }
                cx.notify();
            });
            return;
        }
        let node = self.profile_editor_text(cx);
        let node = if node.trim() == original.trim() {
            String::new()
        } else {
            node.trim().to_owned()
        };
        self.profiles.edit_error = None;
        self.act_local(
            Request::EditProfile {
                name: name.clone(),
                rename,
                node,
            },
            cx,
            move |this, result, cx| {
                if this.profiles.editor_id != editor_id
                    || !this
                        .profiles
                        .editing
                        .as_ref()
                        .is_some_and(|(active, _)| *active == name)
                {
                    return;
                }
                match result {
                    Some(Response::Error { message }) => this.profiles.edit_error = Some(message),
                    Some(_) => {
                        this.profile_close_editor();
                    }
                    None => {}
                }
                cx.notify();
            },
        );
    }

    fn profile_editor(&mut self, cx: &mut Context<Self>) -> Div {
        let disabled = self.busy > 0 || self.value(EDIT_NAME, cx).trim().is_empty();
        let rename = self.input(EDIT_NAME, self.t("editName"), cx);
        let fields = self.profiles.fields.is_some();
        let parsed = fields || url::Url::parse(self.value(NODE, cx).trim()).is_ok();
        let mut form = col()
            .gap(px(8.))
            .p(px(8.))
            .rounded_md()
            .bg(self.p.surface2)
            .child(
                row()
                    .gap(px(8.))
                    .child(rename.flex_1().min_w_0())
                    .child(
                        self.btn("profile-edit-save", self.t("save"), true)
                            .tab_index(0)
                            .when(disabled, |el| el.opacity(0.5))
                            .on_click(cx.listener(|this, _, _, cx| this.profile_edit_save(cx))),
                    )
                    .child(
                        self.btn("profile-edit-cancel", self.t("cancel"), false)
                            .tab_index(0)
                            .on_click(cx.listener(|this, _, _, cx| {
                                this.profile_close_editor();
                                cx.notify();
                            })),
                    ),
            );
        if parsed {
            form = form.child(
                row()
                    .gap(px(4.))
                    .child(
                        self.btn("profile-edit-fields", self.t("nodeFields"), fields)
                            .tab_index(0)
                            .on_click(cx.listener(|this, _, _, cx| {
                                if this.profiles.fields.is_none() {
                                    this.profile_load_fields(&this.value(NODE, cx), cx);
                                    cx.notify();
                                }
                            })),
                    )
                    .child(
                        self.btn("profile-edit-text", self.t("nodeText"), !fields)
                            .tab_index(0)
                            .on_click(cx.listener(|this, _, _, cx| {
                                if this.profiles.fields.is_some() {
                                    this.set_value(NODE, this.profile_editor_text(cx), cx);
                                    this.profiles.fields = None;
                                    cx.notify();
                                }
                            })),
                    ),
            );
        }
        if let Some(next) = self.profiles.fields.as_ref().map(|fields| fields.next) {
            if !self
                .value(&format!("profile-param-key-{next}"), cx)
                .is_empty()
                || !self
                    .value(&format!("profile-param-value-{next}"), cx)
                    .is_empty()
            {
                let fields = self.profiles.fields.as_mut().unwrap();
                fields.params.push(next);
                fields.next += 1;
                self.set_value(&format!("profile-param-key-{}", next + 1), "", cx);
                self.set_value(&format!("profile-param-value-{}", next + 1), "", cx);
            }
            let fields = self.profiles.fields.as_ref().unwrap();
            let scheme = fields.url.scheme().to_string();
            let (user, password) = node_user_fields(&scheme);
            let params = fields.params.clone();
            let next = fields.next;
            let host = self.input(HOST, self.t("nodeHost"), cx);
            let port = self.input(PORT, self.t("nodePort"), cx);
            let user = self.input(USER, user, cx);
            let password = password.map(|label| self.input(PASSWORD, label, cx));
            form = form
                .child(
                    row()
                        .gap(px(8.))
                        .child(
                            div()
                                .text_size(px(12.))
                                .text_color(self.p.muted)
                                .child(scheme),
                        )
                        .child(host.flex_1())
                        .child(port.w(px(76.))),
                )
                .child(
                    row()
                        .gap(px(8.))
                        .child(user.flex_1())
                        .when_some(password, |el, password| el.child(password.flex_1())),
                );
            for i in params.into_iter().chain(std::iter::once(next)) {
                let key = self.input(&format!("profile-param-key-{i}"), "sni", cx);
                let value =
                    self.input(&format!("profile-param-value-{i}"), self.t("nodeParam"), cx);
                form = form.child(
                    row()
                        .gap(px(8.))
                        .child(key.w(px(82.)))
                        .child(value.flex_1())
                        .when(i != next, |el| {
                            el.child(
                                self.ib(
                                    format!("profile-remove-param-{i}"),
                                    "close",
                                    self.t("remove"),
                                )
                                .on_click(cx.listener(
                                    move |this, _, _, cx| {
                                        if let Some(fields) = &mut this.profiles.fields {
                                            fields.params.retain(|idx| *idx != i);
                                        }
                                        cx.notify();
                                    },
                                )),
                            )
                        }),
                );
            }
        } else {
            let lines = self.value(NODE, cx).lines().count().clamp(3, 14) as f32;
            form = form.child(
                self.multiline(NODE, self.t("editNode"), cx)
                    .h(px(lines * 18. + 10.)),
            );
        }
        let error = self.profiles.edit_error.clone();
        let tone = if error.is_some() {
            self.p.fault
        } else {
            self.p.muted
        };
        form.child(
            div()
                .text_size(px(12.))
                .text_color(tone)
                .child(error.unwrap_or_else(|| self.t("editNodeHint"))),
        )
    }
}

#[cfg(test)]
mod tests {
    use super::{
        EDIT_NAME, HOST, NODE, PASTE, State, profile_editor_single_line, profile_moved,
        profile_with_name,
    };
    #[test]
    fn import_editor_opens_for_nodes_and_mixed_batches() {
        assert!(super::has_import_editor(r#"{"type":"socks"}"#));
        assert!(super::has_import_editor("vmess://YWJjZA=="));
        assert!(super::has_import_editor(
            "http://user:pass@proxy.invalid:80"
        ));
        assert!(super::has_import_editor("proxy.invalid:1080"));
        assert!(super::has_import_editor(
            "https://panel.invalid/list\nvless://u@proxy.invalid:443"
        ));
        assert!(!super::has_import_editor("https://panel.invalid/list"));
        assert!(!super::has_import_editor("# vless://u@proxy.invalid:443"));
    }

    #[test]
    fn renaming_preserves_connection_properties() {
        let url = "socks5://user@example.test:1234?key=a%20b#old";
        assert_eq!(
            profile_with_name(url, "A #1", "old"),
            "socks5://user@example.test:1234?key=a%20b#A%20%231"
        );
        let node = r#"{"tag":"Old","type":"socks","server":"example.test"}"#;
        let edited = profile_with_name(node, "Новое имя", "Old");
        let value: serde_json::Value = serde_json::from_str(&edited).unwrap();
        assert_eq!(value["tag"], "Новое имя");
        assert_eq!(value["server"], "example.test");
        let config = r#"{"outbounds":[{"tag":"Original"}]}"#;
        assert_eq!(profile_with_name(config, "New", "Original"), config);
    }

    #[test]
    fn search_replaces_selection_toolbar() {
        let mut state = State::default();
        state.selected.insert("Visible demo profile".into());
        state.begin_search();
        assert!(state.selected.is_empty());
        assert!(state.search);
    }

    #[test]
    fn enter_submits_single_line_editor_fields_without_consuming_text_lines() {
        for field in [EDIT_NAME, HOST, "profile-param-value-3"] {
            assert!(profile_editor_single_line(field), "{field}");
        }
        for field in [NODE, PASTE, "some-other-field"] {
            assert!(!profile_editor_single_line(field), "{field}");
        }
    }

    #[test]
    fn moved_profile_occupies_target_slot_in_both_directions() {
        let order = ["one", "two", "three", "outside-group"].map(str::to_string);
        assert_eq!(
            profile_moved(&order, "one", "three").unwrap(),
            ["two", "three", "one", "outside-group"]
        );
        assert_eq!(
            profile_moved(&order, "three", "one").unwrap(),
            ["three", "one", "two", "outside-group"]
        );
        assert!(profile_moved(&order, "one", "one").is_none());
        assert!(profile_moved(&order, "one", "stale").is_none());
    }
}
