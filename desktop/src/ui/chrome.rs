use super::*;

impl Takt {
    pub(super) fn title_bar(&self, t: Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let modes = [ViewMode::Board, ViewMode::Outline, ViewMode::Matrix];
        div()
            .h(px(TITLE_BAR_HEIGHT))
            .flex_none()
            .flex()
            .items_center()
            .justify_between()
            .pl(px(80.))
            .pr_2()
            .bg(t.chrome)
            .border_b_1()
            .border_color(t.border)
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap_2()
                    .child(div().text_color(t.text).child(self.app.scope_title()))
                    .when(self.app.prefs.hide_completed, |d| {
                        d.child(
                            div()
                                .text_size(px(11.))
                                .text_color(t.placeholder)
                                .child("finished hidden"),
                        )
                    }),
            )
            .child(
                div()
                    .flex()
                    .gap_1()
                    .children(modes.into_iter().enumerate().map(|(ix, mode)| {
                        let current = self.app.view_mode == mode;
                        div()
                            .id(("mode", ix))
                            .px_2()
                            .py(px(2.))
                            .rounded(px(4.))
                            .text_size(px(12.))
                            .text_color(if current { t.text } else { t.muted })
                            .when(current, |d| d.bg(t.selected))
                            .hover(|d| d.bg(t.hover))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.app.select_view_mode(mode);
                                this.after_change(cx);
                                cx.notify();
                            }))
                            .flex()
                            .items_center()
                            .gap_1()
                            .child(mode.title())
                            .when_some(self.app.key_hint(mode_command(mode)), |d, keys| {
                                d.child(super::widgets::key_hint(keys, t))
                            })
                    })),
            )
            .child(self.account_button(t, cx))
    }

    /// The account at the top right, as Zed shows yours: the picture the
    /// sign-in gave, else an initial, else a figure; a click opens its menu.
    fn account_button(&self, t: Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        const SIZE: f32 = 16.;
        let signed_in = self.app.sync.signed_in();
        let picture = signed_in
            .then(|| self.app.sync.avatar_url())
            .flatten()
            .and_then(|url| crate::sync::avatar_file(&url));
        let initial = signed_in
            .then(|| self.app.sync.status().email)
            .flatten()
            .and_then(|email| email.chars().next())
            .map(|c| c.to_uppercase().to_string());
        let face: AnyElement = match (picture, initial) {
            (Some(path), _) => gpui::img(path)
                .size(px(SIZE))
                .rounded_full()
                .into_any_element(),
            (None, Some(letter)) => div()
                .size(px(SIZE))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .bg(t.accent)
                .text_color(t.background)
                .text_size(px(9.))
                .font_weight(FontWeight::SEMIBOLD)
                .child(letter)
                .into_any_element(),
            (None, None) => div()
                .size(px(SIZE))
                .rounded_full()
                .flex()
                .items_center()
                .justify_center()
                .border_1()
                .border_color(t.border)
                .text_color(t.muted)
                .child(super::icons::icon("user", 10.))
                .into_any_element(),
        };
        div()
            .id("account")
            .ml_2()
            .p(px(2.))
            .rounded_full()
            .hover(|d| d.bg(t.hover))
            .tooltip(super::widgets::tip(
                if signed_in { "Account" } else { "Sign in" },
                t,
            ))
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, e: &gpui::MouseDownEvent, _, cx| {
                    cx.stop_propagation();
                    this.app.open_account_menu(
                        crate::ui::zoom::unzoom(e.position.x) - 200.,
                        crate::ui::zoom::unzoom(e.position.y) + 14.,
                    );
                    cx.notify();
                }),
            )
            .child(face)
    }

    pub(super) fn left_dock(&self, t: Tokens, cx: &mut Context<Self>) -> AnyElement {
        let agent = self.app.prefs.left_dock_tab == "agent" && !self.app.prefs.ai_off;
        // Its right edge drags to resize it, as Zed's docks do; a double
        // click puts it back to the width it starts at.
        let edge = div()
            .id("sidebar-edge")
            .absolute()
            .top_0()
            .bottom_0()
            .right_0()
            .w(px(5.))
            .cursor_col_resize()
            .on_drag(super::DockEdge::Left, |edge, _, _, cx| cx.new(|_| *edge))
            .on_click(cx.listener(|this, e: &ClickEvent, _, cx| {
                if e.click_count() >= 2 {
                    this.app.prefs.sidebar_width = 240.;
                    this.app.prefs.save();
                    cx.notify();
                }
            }));
        div()
            .relative()
            .w(px(self
                .app
                .prefs
                .sidebar_width
                .clamp(super::SIDEBAR_MIN, super::SIDEBAR_MAX)))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .bg(t.surface)
            // A plain hairline: which pane has the keyboard shows in its
            // cursor, not in the edge.
            .border_r_1()
            .border_color(t.border)
            .child(if agent {
                self.agent_pane(t).into_any_element()
            } else {
                self.sidebar(t, cx).into_any_element()
            })
            .child(edge)
            .into_any_element()
    }

    pub(super) fn agent_pane(&self, t: Tokens) -> impl IntoElement {
        use crate::state::agent::{Client, Entry};
        let client = self
            .app
            .agent
            .client
            .clone()
            .unwrap_or_else(|| Client::from_pref(&self.app.prefs.agent_client));
        let typing = matches!(self.app.editing, Some(Editing::AgentMessage));
        let entries = self
            .app
            .agent
            .entries
            .iter()
            .enumerate()
            .map(|(ix, entry)| {
                let base = div().id(("agent-entry", ix)).px_3().py_1();
                match entry {
                    Entry::User(text) => base
                        .bg(t.background)
                        .border_l_2()
                        .border_color(t.accent)
                        .child(text.clone())
                        .into_any_element(),
                    Entry::Assistant(text) => base.child(text.clone()).into_any_element(),
                    Entry::Tool {
                        name,
                        summary,
                        write,
                        failed,
                        ..
                    } => base
                        .mx_2()
                        .rounded(px(4.))
                        .border_1()
                        .border_color(match failed {
                            Some(true) => t.error,
                            _ if *write => t.success,
                            _ => t.border_variant,
                        })
                        .text_size(px(11.))
                        .child(
                            div()
                                .font_family(MONO_FONT)
                                .text_color(if *write { t.text } else { t.muted })
                                .child(format!(
                                    "{}{name}{}",
                                    if *write { "✎ " } else { "· " },
                                    match failed {
                                        None => "…",
                                        Some(true) => " — failed",
                                        Some(false) if *write => " — done, ⌘Z undoes",
                                        Some(false) => "",
                                    }
                                )),
                        )
                        .when(!summary.is_empty(), |d| {
                            d.child(div().text_color(t.placeholder).child(summary.clone()))
                        })
                        .into_any_element(),
                    Entry::Notice { text, error } => base
                        .text_size(px(11.))
                        .text_color(if *error { t.error } else { t.muted })
                        .child(text.clone())
                        .into_any_element(),
                }
            });
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                div()
                    .px_3()
                    .py_1()
                    .flex()
                    .justify_between()
                    .text_size(px(11.))
                    .text_color(t.placeholder)
                    .child(client.name())
                    .child(if self.app.agent.working { "working…" } else { "⌘N new thread" }),
            )
            .child(
                div()
                    .id("agent-entries")
                    .flex_1()
                    .min_h_0()
                    .overflow_y_scroll()
                    .flex()
                    .flex_col()
                    .gap_1()
                    .when(self.app.agent.entries.is_empty(), |d| {
                        d.child(
                            div()
                                .p_3()
                                .text_color(t.placeholder)
                                .child("Ask about your tasks, or ask for a change. Changes apply at once; ⌘Z takes each back."),
                        )
                    })
                    .children(entries),
            )
            .child(
                div()
                    .m_2()
                    .px_2()
                    .py_1()
                    .min_w_0()
                    .min_h(px(54.))
                    .rounded(px(4.))
                    .border_1()
                    .border_color(if typing { t.accent } else { t.border })
                    .bg(t.background)
                    .child(if typing {
                        wrapped_field(&self.field, "Message…", t, self.input_hook())
                    } else {
                        div()
                            .text_color(t.placeholder)
                            .child("Message… (click or ⇧⌘A)")
                            .into_any_element()
                    }),
            )
    }

    pub(super) fn sidebar(&self, t: Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let active = self.app.region == Region::Sidebar;
        // A new list or folder is named in a row of its own, opened under
        // the list or folder you are in, so it reads as going there.
        let slot = self.app.new_item_slot();
        let rows = self.app.sidebar_rows.len() + usize::from(slot.is_some());
        div()
            .flex_1()
            .min_h_0()
            .flex()
            .flex_col()
            .child(
                uniform_list(
                    "sidebar",
                    rows,
                    cx.processor(move |this, range: std::ops::Range<usize>, _, cx| {
                        let slot = this.app.new_item_slot();
                        range
                            .map(|ix| match slot {
                                Some((at, depth)) if ix == at => {
                                    let placeholder = match &this.app.editing {
                                        Some(Editing::NewFolder { .. }) => "New folder",
                                        _ => "New list",
                                    };
                                    this.field_row(
                                        t,
                                        placeholder,
                                        depth as f32 * SIDEBAR_INDENT,
                                        true,
                                    )
                                    .into_any_element()
                                }
                                Some((at, _)) if ix > at => {
                                    this.sidebar_row(ix - 1, active, t, cx)
                                }
                                _ => this.sidebar_row(ix, active, t, cx),
                            })
                            .collect::<Vec<_>>()
                    }),
                )
                .track_scroll(self.sidebar_scroll.clone())
                .flex_1()
                // The first row against the title bar, as Zed's project panel.
                .pb_1(),
            )
    }

    pub(super) fn sidebar_row(
        &self,
        ix: usize,
        active: bool,
        t: Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        let row = self.app.sidebar_rows[ix].clone();
        let current = self.app.row_is_current(&row);
        let cursor = active
            && self
                .app
                .sidebar_cursor_row()
                .is_some_and(|cursor| cursor.id == row.id);
        if let Some(Editing::SidebarName { row_id }) = &self.app.editing
            && *row_id == row.id
        {
            return self
                .field_row(t, "Name", row.depth as f32 * SIDEBAR_INDENT, true)
                .into_any_element();
        }
        if let RowKind::Heading(label) = row.kind {
            // A section heading: the label, then a hairline running on to
            // the edge. The sidebar's rows are all one height, so there is
            // no extra space to put round it; set in the row's middle (a
            // touch low, nearer the rows it heads), the gaps above and below
            // come out even. Not a row the cursor or a click lands on.
            return div()
                .id(("sidebar-row", ix))
                .h(px(ROW_HEIGHT))
                .w_full()
                .pl(px(SIDEBAR_INSET))
                .pr(px(12.))
                .pt(px(4.))
                .flex()
                .items_center()
                .gap_2()
                .child(
                    div()
                        .flex_none()
                        .text_size(px(11.))
                        .font_weight(gpui::FontWeight::SEMIBOLD)
                        .text_color(t.muted)
                        .child(label),
                )
                .child(div().flex_1().h(px(1.)).bg(t.border_variant))
                .into_any_element();
        }
        let (icon, count) = match &row.kind {
            RowKind::Heading(_) => ("list", None),
            RowKind::Today => ("sun", None),
            RowKind::Everything => ("infinity", None),
            RowKind::List(id) => (
                if self.app.inbox().is_some_and(|inbox| &inbox.id == id) {
                    "inbox"
                } else if self.app.shared_list_ids.contains(id) {
                    "users"
                } else {
                    "list"
                },
                self.app.task_counts.get(id).copied(),
            ),
            RowKind::NestedList(id) => ("corner-down-right", self.app.task_counts.get(id).copied()),
            RowKind::Folder(id) => (
                if self.app.prefs.expanded_folders.contains(id) {
                    "folder-open"
                } else {
                    "folder"
                },
                None,
            ),
            RowKind::FilterList(_) => ("filter", None),
        };
        let custom = match &row.kind {
            RowKind::List(id) | RowKind::NestedList(id) | RowKind::FilterList(id) => {
                self.app.prefs.icons.get(id).cloned()
            }
            _ => None,
        };
        let title = self.row_title(&row.kind);
        let target = row.clone();
        let depth = row.depth as f32;
        div()
            .id(("sidebar-row", ix))
            .relative()
            .h(px(ROW_HEIGHT))
            .w_full()
            .pl(px(SIDEBAR_INSET + depth * SIDEBAR_INDENT))
            .pr_3()
            .flex()
            .items_center()
            .gap(px(8.))
            .border_1()
            .border_color(if cursor {
                t.focus
            } else {
                gpui::transparent_black()
            })
            .when(current, |d| d.bg(t.selected))
            .when(!current, |d| d.hover(|d| d.bg(t.hover)))
            // Zed's indent guides: a hairline under each ancestor's icon,
            // through the row's own 1px border (which an absolute child
            // sits inside), so a level's line runs on unbroken.
            .children((0..row.depth).map(|level| {
                div()
                    .absolute()
                    .top(px(-1.))
                    .bottom(px(-1.))
                    .left(px(SIDEBAR_INSET + level as f32 * SIDEBAR_INDENT + 7.5))
                    .w(px(1.))
                    .bg(t.indent_guide)
            }))
            .when_some(
                match &target.kind {
                    crate::state::sidebar::RowKind::List(list_id) => Some(list_id.clone()),
                    _ => None,
                },
                |d, list_id| {
                    d.drag_over::<DraggedTask>(move |style, _, _, _| style.bg(t.selected))
                        .on_drop(cx.listener(move |this, drag: &DraggedTask, _, cx| {
                            this.app.drop_task_into_list(&drag.id, &list_id);
                            this.after_change(cx);
                            cx.notify();
                        }))
                },
            )
            .on_mouse_down(gpui::MouseButton::Right, {
                let row_id = target.id.clone();
                cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                    this.app.open_sidebar_menu(
                        &row_id,
                        crate::ui::zoom::unzoom(e.position.x),
                        crate::ui::zoom::unzoom(e.position.y),
                    );
                    this.after_change(cx);
                    cx.stop_propagation();
                    cx.notify();
                })
            })
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                this.app.click_sidebar_row(&target);
                this.app.region = Region::Sidebar;
                this.after_change(cx);
                cx.notify();
            }))
            .child(match custom {
                Some(glyph) => super::icons::chosen_icon(&glyph, 16., t.muted),
                None => super::icons::icon(icon, 16.)
                    .text_color(t.muted)
                    .into_any_element(),
            })
            .child(div().flex_1().min_w_0().truncate().child(title))
            .when_some(count.filter(|c| *c > 0), |d, count| {
                d.child(
                    div()
                        .text_size(px(11.))
                        .text_color(t.placeholder)
                        .child(count.to_string()),
                )
            })
            .into_any_element()
    }

    /// One of the status bar's icon buttons, lit while what it shows is up.
    fn status_icon(
        &self,
        id: &'static str,
        (icon, name, command): (&'static str, &'static str, &'static str),
        lit: bool,
        t: Tokens,
        cx: &mut Context<Self>,
        click: impl Fn(&mut Self, &mut Context<Self>) + 'static,
    ) -> AnyElement {
        div()
            .id(id)
            .size(px(24.))
            .flex_none()
            .flex()
            .items_center()
            .justify_center()
            .rounded(px(4.))
            .hover(|d| d.bg(t.hover))
            .tooltip(super::widgets::tip(
                match self.app.key_hint(command) {
                    Some(keys) => format!("{name}  {keys}"),
                    None => name.to_string(),
                },
                t,
            ))
            .child(super::icons::icon(icon, 15.).text_color(if lit {
                t.accent
            } else {
                t.status_icon
            }))
            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                click(this, cx);
                this.after_change(cx);
                cx.notify();
            }))
            .into_any_element()
    }

    fn status_divider(t: Tokens) -> impl IntoElement {
        div().w(px(1.)).h(px(16.)).mx_2().bg(t.border)
    }

    /// The status bar's icons: what each dock can show, Zed's way.
    fn status_icons(&self, left: bool, t: Tokens, cx: &mut Context<Self>) -> Vec<AnyElement> {
        let p = &self.app.prefs;
        if left {
            let lists = p.sidebar_visible && p.left_dock_tab != "agent";
            let agent = p.sidebar_visible && p.left_dock_tab == "agent";
            let ai = !p.ai_off;
            let mut icons = vec![
                self.status_icon(
                    "status-lists",
                    ("panel-left", "Lists", "windowToggleSidebar"),
                    lists,
                    t,
                    cx,
                    |this, _| {
                        let p = &mut this.app.prefs;
                        if p.sidebar_visible && p.left_dock_tab != "agent" {
                            this.app.toggle_sidebar();
                        } else {
                            p.sidebar_visible = true;
                            p.left_dock_tab = "lists".into();
                            if this.app.region == Region::Agent {
                                this.app.region = Region::Sidebar;
                                this.app.editing = None;
                            }
                            this.app.prefs.save();
                        }
                    },
                ),
                Self::status_divider(t).into_any_element(),
                self.status_icon(
                    "status-agent",
                    ("sparkles", "Agent", "windowToggleAgentPanel"),
                    agent,
                    t,
                    cx,
                    |this, _| {
                        this.app.toggle_agent_panel();
                        if matches!(this.app.editing, Some(Editing::AgentMessage)) {
                            this.begin_editing();
                        }
                    },
                ),
                Self::status_divider(t).into_any_element(),
                self.status_icon(
                    "status-search",
                    ("search", "Search", "goSearch"),
                    false,
                    t,
                    cx,
                    |this, _| {
                        this.app.open_overlay(Overlay::Search);
                        this.open_overlay_field();
                    },
                ),
            ];
            if !ai {
                // The agent's icon and the divider after it.
                icons.drain(2..4);
            }
            return icons;
        }
        let bottom = |tab: &str| p.bottom_dock_visible && p.bottom_dock_tab == tab;
        let right = |tab: &str| p.right_dock_visible && p.right_dock_tab == tab;
        let bottom_icon = |this: &Self,
                           id: &'static str,
                           tab: &'static str,
                           icon,
                           tip: (&'static str, &'static str),
                           cx: &mut Context<Self>| {
            this.status_icon(
                id,
                (icon, tip.0, tip.1),
                bottom(tab),
                t,
                cx,
                move |this, _| {
                    let p = &this.app.prefs;
                    if p.bottom_dock_visible && p.bottom_dock_tab == tab {
                        this.app.hide_bottom_dock();
                    } else {
                        this.app.show_bottom_tab(tab);
                    }
                },
            )
        };
        let right_icon = |this: &Self,
                          id: &'static str,
                          tab: &'static str,
                          icon,
                          tip: (&'static str, &'static str),
                          cx: &mut Context<Self>| {
            this.status_icon(
                id,
                (icon, tip.0, tip.1),
                right(tab),
                t,
                cx,
                move |this, _| {
                    let p = &this.app.prefs;
                    if p.right_dock_visible && p.right_dock_tab == tab {
                        this.app.hide_right_dock();
                    } else {
                        this.app.show_right_tab(tab, true);
                    }
                },
            )
        };
        vec![
            bottom_icon(
                self,
                "status-progress",
                "progress",
                "chart",
                ("Progress", "windowToggleProgressDock"),
                cx,
            ),
            bottom_icon(
                self,
                "status-done",
                "done",
                "circle-check",
                ("Done", "windowToggleDoneRail"),
                cx,
            ),
            bottom_icon(
                self,
                "status-timeline",
                "timeline",
                "clock",
                ("Timeline", "goTimeline"),
                cx,
            ),
            Self::status_divider(t).into_any_element(),
            right_icon(
                self,
                "status-inspector",
                "inspector",
                "info",
                ("Inspector", "windowToggleInspectorPane"),
                cx,
            ),
            right_icon(
                self,
                "status-conditions",
                "conditions",
                "sliders",
                ("Conditions", "focusSetAvailable"),
                cx,
            ),
        ]
    }

    pub(super) fn status_bar(&self, t: Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let prefix = self.app.sequence.prefix().to_string();
        let pending = !prefix.is_empty() || self.app.pending_delete.is_some();
        let celebrated = self
            .app
            .celebration
            .as_ref()
            .filter(|(_, at)| crate::state::store::now_ms() - at < 5000)
            .map(|(title, _)| format!("✓ Finished \u{201c}{title}\u{201d}"));
        let left = if let Some(text) = celebrated {
            text
        } else if let Some(digits) = &self.app.number_jump {
            format!(":{digits}")
        } else if !prefix.is_empty() {
            format!("{prefix}…")
        } else if let Some(message) = &self.app.message {
            message.clone()
        } else {
            match self.app.region {
                Region::Sidebar => "Sidebar".into(),
                Region::Agent => "Agent".into(),
                Region::Tasks => self.app.view_mode.title().into(),
                Region::Inspector => "Inspector".into(),
                Region::Conditions => "Conditions".into(),
                Region::Done => "Done".into(),
                Region::Timeline => "Timeline".into(),
            }
        };
        // The history, as Zed's status bar keeps one quiet line: what was
        // just undone or redone, else the last thing done. A click lists
        // the steps to go back to.
        let history = self.app.history_status().unwrap_or_default();
        let focus = self.app.focus_status();
        // What is syncing now, if anything, beside a spinner.
        let takt_syncing = matches!(self.app.sync.status().phase, crate::sync::Phase::Syncing);
        let syncing = match (takt_syncing, self.app.google.busy()) {
            (true, true) => Some("Syncing Takt and Google"),
            (true, false) => Some("Syncing"),
            (false, true) => Some("Syncing Google"),
            (false, false) => None,
        };
        let left_icons = self.status_icons(true, t, cx);
        let right_icons = self.status_icons(false, t, cx);
        div()
            .h(px(30.))
            .flex_none()
            .px_1()
            .gap_3()
            .flex()
            .items_center()
            .justify_between()
            .bg(t.status_bar)
            .border_t_1()
            .border_color(t.border)
            .text_size(px(11.))
            .text_color(t.status_text)
            .child(div().flex().items_center().children(left_icons))
            .child(
                div()
                    .truncate()
                    .flex_1()
                    .min_w_0()
                    .when(pending, |d| d.text_color(t.warning))
                    .child(left),
            )
            .when_some(focus, |d, (title, clock, over)| {
                d.child(
                    div()
                        .flex()
                        .gap_2()
                        .items_center()
                        .child(div().text_color(t.accent).child("●"))
                        .child(
                            div()
                                .max_w(px(260.))
                                .truncate()
                                .text_color(t.text)
                                .child(title),
                        )
                        .child(
                            div()
                                .font_family(MONO_FONT)
                                .text_color(if over { t.warning } else { t.text })
                                .child(clock),
                        ),
                )
            })
            .when_some(syncing, |d, said| {
                d.child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .child(spinner("status-sync-spinner", 12., t.accent))
                        .child(said),
                )
            })
            .child(
                div()
                    .id("status-history")
                    .px_1()
                    .rounded(px(4.))
                    .text_color(t.status_text)
                    .hover(|d| d.bg(t.hover))
                    .tooltip(super::widgets::tip(
                        "History: choose a step to go back to it",
                        t,
                    ))
                    .child(if history.is_empty() {
                        "No history".to_string()
                    } else {
                        history
                    })
                    .on_click(cx.listener(|this, e: &ClickEvent, _, cx| {
                        let at = e.position();
                        this.app.open_history_menu(
                            crate::ui::zoom::unzoom(at.x),
                            crate::ui::zoom::unzoom(at.y),
                        );
                        this.after_change(cx);
                        cx.notify();
                    })),
            )
            .child(div().flex().items_center().children(right_icons))
    }

    pub(super) fn overlay_view(&self, t: Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let placeholder: String = match self.app.overlay {
            Some(Overlay::CommandPalette) => "Run a command…".into(),
            Some(Overlay::ListNavigator) => "Go to a list…".into(),
            Some(Overlay::Search) => match &self.app.scope {
                Scope::List { list_id, .. } => self
                    .app
                    .list(list_id)
                    .map(|l| format!("Search tasks ({} first)…", l.name))
                    .unwrap_or_else(|| "Search tasks…".into()),
                Scope::Folder(folder_id) => self
                    .app
                    .folders
                    .iter()
                    .find(|f| f.id == *folder_id)
                    .map(|f| format!("Search tasks ({} first)…", f.name))
                    .unwrap_or_else(|| "Search tasks…".into()),
                _ => "Search tasks…".into(),
            },
            Some(Overlay::KeyboardReference) => "Filter keys…".into(),
            Some(Overlay::Picker(crate::state::pickers::Picker::Link { .. })) => {
                self.app.link_prompt().into()
            }
            Some(Overlay::Picker(crate::state::pickers::Picker::DeleteRecurring {
                ref title,
                is_daily,
                ..
            })) => {
                let kind = if is_daily { "daily" } else { "repeating task" };
                format!("Delete \u{201c}{title}\u{201d} ({kind}) — Return skips this instance…")
            }
            Some(Overlay::Picker(ref picker)) => App::picker_prompt(picker).into(),
            Some(Overlay::Settings) => "Settings…".into(),
            Some(Overlay::Diagnostics) => "Diagnostics…".into(),
            None => String::new(),
        };
        let items = self.overlay.items.clone();
        let selected = self.overlay.index;
        // As tall as its rows, up to ten; no rows, no list.
        let list_height = items.len().min(10) as f32 * (ROW_HEIGHT + 2.);
        let help = matches!(
            self.app.overlay,
            Some(Overlay::Picker(crate::state::pickers::Picker::Link { .. }))
        )
        .then(|| self.app.link_help());
        div()
            .absolute()
            .top(px(TITLE_BAR_HEIGHT + 8.))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(
                div()
                    .id("overlay")
                    .occlude()
                    .w(px(560.))
                    .flex()
                    .flex_col()
                    .rounded(px(8.))
                    .bg(t.surface)
                    .border_1()
                    .border_color(t.border)
                    .shadow_lg()
                    .child(
                        div()
                            .px_3()
                            .py_2()
                            .border_b_1()
                            .border_color(t.border_variant)
                            .child(field_text(
                                &self.overlay.field,
                                &placeholder,
                                t,
                                self.input_hook(),
                            )),
                    )
                    // The padding sits on a wrapper: uniform_list offsets its
                    // rows by its own top padding without growing to match,
                    // which left the gap above the rows twice the one below.
                    .when(!items.is_empty(), |d| {
                        d.child(
                            div().p_1().child(
                                uniform_list(
                                    "overlay-items",
                                    items.len(),
                                    cx.processor(move |_, range: std::ops::Range<usize>, _, _| {
                                        range
                                            .map(|ix| {
                                                let item = &items[ix];
                                                div()
                                                    .id(("overlay-item", ix))
                                                    .w_full()
                                                    .min_w_0()
                                                    .overflow_hidden()
                                                    .h(px(ROW_HEIGHT + 2.))
                                                    .px_2()
                                                    .flex()
                                                    .items_center()
                                                    .gap_2()
                                                    .rounded(px(4.))
                                                    .when(ix == selected, |d| d.bg(t.selected))
                                                    .when_some(
                                                        match &item.pick {
                                                            crate::overlay::Pick::Choice(
                                                                _,
                                                                crate::state::pickers::Choice::Icon(value),
                                                            ) if crate::material_symbols::glyph(value)
                                                                .is_some() =>
                                                            {
                                                                Some(value.clone())
                                                            }
                                                            _ => None,
                                                        },
                                                        |d, value| {
                                                            d.child(super::icons::chosen_icon(
                                                                &value, 18., t.text,
                                                            ))
                                                        },
                                                    )
                                                    .child(primary_fading(item.title.clone()))
                                                    .when(!item.detail.is_empty(), |d| {
                                                        d.child(secondary_fading(
                                                            item.detail.clone(),
                                                            t,
                                                        ))
                                                    })
                                                    .when(!item.keys.is_empty(), |d| {
                                                        d.child(
                                                            div()
                                                                .flex_none()
                                                                .font_family(MONO_FONT)
                                                                .text_size(px(11.))
                                                                .text_color(t.muted)
                                                                .child(item.keys.clone()),
                                                        )
                                                    })
                                            })
                                            .collect::<Vec<_>>()
                                    }),
                                )
                                .h(px(list_height)),
                            ),
                        )
                    })
                    .when_some(help, |d, help| {
                        d.child(
                            div()
                                .px_3()
                                .py_2()
                                .border_t_1()
                                .border_color(t.border_variant)
                                .text_size(px(11.))
                                .text_color(t.muted)
                                .child(help),
                        )
                    }),
            )
    }

    /// A text field drawn as a row: the draft task, a new list's name.
    pub(super) fn field_row(
        &self,
        t: Tokens,
        placeholder: &str,
        indent: f32,
        _focused: bool,
    ) -> impl IntoElement {
        div()
            .h(px(ROW_HEIGHT))
            .mx_1()
            .pl(px(8. + indent))
            .pr_3()
            .flex()
            .items_center()
            .rounded(px(4.))
            .border_1()
            .border_color(t.accent)
            .bg(t.background)
            .child(field_text(&self.field, placeholder, t, self.input_hook()))
    }

    /// A one-line field in a row of fixed height. Text longer than the row
    /// is clipped rather than spilling over its neighbours, and while the
    /// caret is at the end the end is shown, so you see what you type. The
    /// text is at least the row's width, so short text stays left-aligned.
    pub(super) fn field_inline(&self, t: Tokens, placeholder: &str) -> impl IntoElement {
        let at_end = self.field.cursor == self.field.text.len();
        div()
            .flex_1()
            .min_w_0()
            .overflow_hidden()
            .flex()
            .when(at_end, |d| d.justify_end())
            .child(
                div()
                    .flex_none()
                    .min_w_full()
                    .child(field_text(&self.field, placeholder, t, self.input_hook())),
            )
    }

    /// A field in a board or matrix card, whose box grows: long text wraps
    /// onto more lines, as the card's title does once saved.
    pub(super) fn field_card(&self, t: Tokens, placeholder: &str) -> impl IntoElement {
        div()
            .flex_1()
            .min_w_0()
            .child(wrapped_field(&self.field, placeholder, t, self.input_hook()))
    }

    /// The rules editor: the rules as lines, what they read as, and every
    /// field the core knows. ⌘↩ saves, Esc leaves it.
    pub(super) fn rules_sheet(&self, t: Tokens) -> impl IntoElement {
        let Some(Editing::Rules(target)) = self.app.editing.clone() else {
            return div();
        };
        let title = target.title();
        let (reading, help) = if target.is_form() {
            (
                self.app.form_describe(&target, &self.field.text),
                App::form_help(&target),
            )
        } else {
            (
                crate::state::rules::describe(&self.field.text),
                crate::state::rules::catalogue_help(),
            )
        };
        div()
            .absolute()
            .top(px(TITLE_BAR_HEIGHT + 8.))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(
                div()
                    .id("rules-sheet")
                    .occlude()
                    .w(px(620.))
                    .flex()
                    .flex_col()
                    .rounded(px(8.))
                    .bg(t.surface)
                    .border_1()
                    .border_color(t.border)
                    .child(
                        div()
                            .px_3()
                            .py_2()
                            .flex()
                            .justify_between()
                            .border_b_1()
                            .border_color(t.border_variant)
                            .child(div().text_color(t.text).child(title))
                            .child(
                                div()
                                    .font_family(MONO_FONT)
                                    .text_size(px(11.))
                                    .text_color(t.muted)
                                    .child("⌘↩ save · esc cancel"),
                            ),
                    )
                    .child(
                        div()
                            .px_3()
                            .py_2()
                            .min_h(px(120.))
                            .font_family(MONO_FONT)
                            .child(field_text(&self.field, "show open", t, self.input_hook())),
                    )
                    .child(
                        div()
                            .px_3()
                            .py_2()
                            .border_t_1()
                            .border_color(t.border_variant)
                            .text_color(t.accent)
                            .child(reading),
                    )
                    .child(
                        div()
                            .px_3()
                            .py_2()
                            .border_t_1()
                            .border_color(t.border_variant)
                            .font_family(MONO_FONT)
                            .text_size(px(11.))
                            .text_color(t.placeholder)
                            .flex()
                            .flex_col()
                            .children(help),
                    ),
            )
    }
}

impl Takt {
    /// A sheet asking for one thing: sync's email and password, a server,
    /// Checkvist's key. A secret is drawn as dots.
    pub(super) fn ask_sheet(&self, t: Tokens) -> impl IntoElement {
        let Some(Editing::Ask(ask)) = self.app.editing.clone() else {
            return div();
        };
        let shown = if ask.secret() {
            self.field.masked()
        } else {
            self.field.clone()
        };
        let hint = self.app.ask_hint(&ask);
        div()
            .absolute()
            .top(px(TITLE_BAR_HEIGHT + 48.))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(
                div()
                    .id("ask")
                    .occlude()
                    .w(px(440.))
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .rounded(px(8.))
                    .bg(t.surface)
                    .border_1()
                    .border_color(t.border)
                    .child(div().text_size(px(15.)).child(ask.title()))
                    .child(
                        div()
                            .px_2()
                            .py_1()
                            .min_w_0()
                            .rounded(px(6.))
                            .border_1()
                            .border_color(t.accent)
                            .bg(t.background)
                            .child(wrapped_field(
                                &shown,
                                ask.placeholder(),
                                t,
                                self.input_hook(),
                            )),
                    )
                    .when(!hint.is_empty(), |d| {
                        d.child(
                            div()
                                .id("ask-hint")
                                .max_h(px(320.))
                                .overflow_y_scroll()
                                .flex()
                                .flex_col()
                                .gap_1()
                                .text_size(px(12.))
                                .text_color(t.muted)
                                .children(
                                    hint.lines()
                                        .map(|line| div().child(line.to_string()))
                                        .collect::<Vec<_>>(),
                                ),
                        )
                    })
                    .when_some(self.app.message.clone(), |d, message| {
                        d.child(
                            div()
                                .text_size(px(12.))
                                .text_color(t.warning)
                                .child(message),
                        )
                    })
                    .child(div().text_size(px(11.)).text_color(t.placeholder).child(
                        if matches!(
                            ask,
                            crate::state::ask::Ask::Agent | crate::state::ask::Ask::JoinList
                        ) {
                            "↩ continue · esc close"
                        } else {
                            "↩ continue · esc back to settings"
                        },
                    )),
            )
    }

    pub(super) fn focus_prompt_sheet(&self, t: Tokens) -> impl IntoElement {
        let Some(prompt) = self.app.focus_prompt.clone() else {
            return div();
        };
        let note_open = matches!(self.app.editing, Some(Editing::FocusNote));
        let minutes = prompt.seconds / 60;
        div()
            .absolute()
            .top(px(TITLE_BAR_HEIGHT + 48.))
            .left_0()
            .right_0()
            .flex()
            .justify_center()
            .child(
                div()
                    .id("focus-prompt")
                    .occlude()
                    .w(px(480.))
                    .p_4()
                    .flex()
                    .flex_col()
                    .gap_3()
                    .rounded(px(8.))
                    .bg(t.surface)
                    .border_1()
                    .border_color(t.border)
                    .child(
                        div()
                            .text_size(px(15.))
                            .child(if prompt.time_is_up && prompt.scores {
                                "Time's up. How did it go?"
                            } else if prompt.time_is_up {
                                "Time's up."
                            } else {
                                "How did it go?"
                            }),
                    )
                    .child(div().text_color(t.muted).child(format!(
                        "{minutes} minutes on \u{201c}{}\u{201d}",
                        prompt.title
                    )))
                    .when(prompt.scores, |d| {
                        d.child(
                            div()
                                .flex()
                                .items_center()
                                .gap_3()
                                .child(
                                    div()
                                        .font_family(MONO_FONT)
                                        .text_size(px(28.))
                                        .text_color(t.accent)
                                        .child(format!("×{:.1}", prompt.multiplier())),
                                )
                                .child(div().text_color(t.muted).child(format!(
                                    "{:.1} pts · ↑↓ to change · r resets · \\ scores nothing",
                                    prompt.points()
                                ))),
                        )
                    })
                    .child(
                        div()
                            .px_2()
                            .py_1()
                            .rounded(px(4.))
                            .border_1()
                            .border_color(if note_open {
                                t.accent
                            } else {
                                t.border_variant
                            })
                            .child(if note_open {
                                field_text(&self.field, "A note for the task", t, self.input_hook())
                                    .into_any_element()
                            } else if prompt.note.is_empty() {
                                div()
                                    .text_color(t.placeholder)
                                    .child("n adds a note to the task")
                                    .into_any_element()
                            } else {
                                div().child(prompt.note.clone()).into_any_element()
                            }),
                    )
                    .child(super::widgets::prompt_choices(&prompt, t))
                    .child(
                        div()
                            .text_size(px(11.))
                            .text_color(t.placeholder)
                            .child("\u{2190}\u{2192} choose \u{b7} \u{21a9} takes it"),
                    ),
            )
    }
}

impl Takt {
    /// The open right-click menu, kept inside the window, over a backdrop
    /// that closes it when clicked.
    pub(super) fn context_menu_view(
        &self,
        t: Tokens,
        viewport: gpui::Size<Pixels>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let Some(menu) = self.app.context_menu.clone() else {
            return div().into_any_element();
        };
        const WIDTH: f32 = 260.;
        const ITEM: f32 = 24.;
        let height: f32 = menu
            .entries
            .iter()
            .map(|e| match e {
                crate::state::context_menu::MenuEntry::Item(_) => ITEM,
                crate::state::context_menu::MenuEntry::Divider => 9.,
            })
            .sum::<f32>()
            + 10.;
        let x = menu
            .x
            .min(crate::ui::zoom::unzoom(viewport.width) - WIDTH - 8.)
            .max(4.);
        let y = menu
            .y
            .min(crate::ui::zoom::unzoom(viewport.height) - height - 8.)
            .max(4.);
        let rows = menu
            .entries
            .iter()
            .enumerate()
            .map(|(ix, entry)| match entry {
                crate::state::context_menu::MenuEntry::Divider => div()
                    .my(px(4.))
                    .h(px(1.))
                    .bg(t.border_variant)
                    .into_any_element(),
                crate::state::context_menu::MenuEntry::Item(item) => {
                    let action = item.action.clone();
                    let here = menu.index == Some(ix);
                    div()
                        .id(("menu-item", ix))
                        .h(px(ITEM))
                        .px_2()
                        .flex()
                        .items_center()
                        .gap_2()
                        .rounded(px(4.))
                        .when(here, |d| d.bg(t.selected))
                        .hover(|d| d.bg(t.hover))
                        .text_color(if item.destructive { t.error } else { t.text })
                        .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                            this.app.pick_from_menu(&action);
                            if this.app.overlay.is_some() {
                                this.open_overlay_field();
                            }
                            this.begin_editing();
                            this.after_change(cx);
                            this.open_requested_windows(cx);
                            cx.notify();
                        }))
                        .child(div().flex_1().truncate().child(item.title.clone()))
                        .child(
                            div()
                                .font_family(MONO_FONT)
                                .text_size(px(11.))
                                .text_color(t.placeholder)
                                .child(item.keys.clone()),
                        )
                        .into_any_element()
                }
            });
        div()
            .id("context-menu-backdrop")
            .absolute()
            .top_0()
            .left_0()
            .size_full()
            .on_mouse_down(
                gpui::MouseButton::Left,
                cx.listener(|this, _: &gpui::MouseDownEvent, _, cx| {
                    this.app.context_menu = None;
                    cx.notify();
                }),
            )
            .on_mouse_down(
                gpui::MouseButton::Right,
                cx.listener(|this, _: &gpui::MouseDownEvent, _, cx| {
                    this.app.context_menu = None;
                    cx.notify();
                }),
            )
            .child(
                div()
                    .id("context-menu")
                    .occlude()
                    .absolute()
                    .left(px(x))
                    .top(px(y))
                    .w(px(WIDTH))
                    .p_1()
                    .rounded(px(6.))
                    .bg(t.surface)
                    .border_1()
                    .border_color(t.border)
                    .on_mouse_down(gpui::MouseButton::Left, |_, _, cx| cx.stop_propagation())
                    .children(rows),
            )
            .into_any_element()
    }
}

/// The command that goes to a view, for its key hint.
fn mode_command(mode: ViewMode) -> &'static str {
    match mode {
        ViewMode::Board => "goBoard",
        ViewMode::Outline => "goOutline",
        ViewMode::Matrix => "goMatrix",
    }
}
