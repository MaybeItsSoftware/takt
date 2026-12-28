use super::icons::icon;
use super::*;
use gpui::{anchored, deferred, point};

/// One line of the window's text: 13pt at gpui's line height of phi. An
/// inspector row's icon, label and buttons are this tall, so they centre on
/// the text beside them rather than sitting a point and a half above it.
const ROW_LINE: f32 = 13. * 1.618;

/// A popover under an inspector row (the calendar, the repeat and log-time
/// selectors): it floats over the rows below rather than pushing them down.
fn floating(panel: AnyElement) -> AnyElement {
    div()
        .relative()
        .h(px(0.))
        .child(
            deferred(
                anchored()
                    .offset(point(px(76.), px(2.)))
                    .snap_to_window_with_margin(px(8.))
                    .child(panel),
            )
            .with_priority(1),
        )
        .into_any_element()
}

impl Takt {
    pub(super) fn right_dock(
        &self,
        t: Tokens,
        stops: Vec<Stop>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let tab = self.app.prefs.right_dock_tab.clone();
        // The highlighted row inside says the pane has the keyboard; its
        // edge stays a plain hairline.
        // Its left edge drags to resize it, as the sidebar's right edge does.
        let edge = div()
            .id("right-dock-edge")
            .absolute()
            .top_0()
            .bottom_0()
            .left_0()
            .w(px(5.))
            .cursor_col_resize()
            .on_drag(super::DockEdge::Right, |edge, _, _, cx| cx.new(|_| *edge))
            .on_click(cx.listener(|this, e: &ClickEvent, _, cx| {
                if e.click_count() >= 2 {
                    this.app.prefs.right_dock_width = 320.;
                    this.app.prefs.save();
                    cx.notify();
                }
            }));
        div()
            .relative()
            .w(px(self
                .app
                .prefs
                .right_dock_width
                .clamp(super::RIGHT_DOCK_MIN, super::RIGHT_DOCK_MAX)))
            .flex_none()
            .h_full()
            .flex()
            .flex_col()
            .bg(t.surface)
            .border_l_1()
            .border_color(t.border)
            .child(if tab == "conditions" {
                self.conditions_pane(t, cx).into_any_element()
            } else {
                self.inspector_pane(t, stops, cx).into_any_element()
            })
            .child(edge)
    }

    pub(super) fn bottom_dock(&self, t: Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let tab = self.app.prefs.bottom_dock_tab.clone();
        let focused = matches!(self.app.region, Region::Done | Region::Timeline);
        div()
            .h(px(260.))
            .flex_none()
            .flex()
            .flex_col()
            .bg(t.surface)
            .border_t_1()
            .border_color(if focused { t.focus } else { t.border })
            .child(match tab.as_str() {
                "timeline" => self.timeline_pane(t, cx).into_any_element(),
                "progress" => self.progress_pane(t, cx).into_any_element(),
                _ => self.done_rail(t, cx).into_any_element(),
            })
    }

    pub(super) fn done_rail(&self, t: Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let mut rows: Vec<AnyElement> = Vec::new();
        let mut last_day = String::new();
        for (ix, task) in self.app.done.iter().enumerate() {
            let day = task.completed_at_ms.map(format_day).unwrap_or_default();
            if day != last_day {
                rows.push(
                    div()
                        .px_3()
                        .pt_2()
                        .pb_1()
                        .text_size(px(11.))
                        .text_color(t.placeholder)
                        .child(day.clone())
                        .into_any_element(),
                );
                last_day = day;
            }
            let selected = self.app.done_cursor.as_deref() == Some(task.id.as_str());
            let cursor = selected && self.app.region == Region::Done;
            let id = task.id.clone();
            let list = self
                .app
                .list(&task.list_id)
                .map(|list| list.name.clone())
                .unwrap_or_default();
            rows.push(
                div()
                    .id(("done-row", ix))
                    .mx_1()
                    .px_2()
                    .py_1()
                    .rounded(px(4.))
                    .border_1()
                    .border_color(if cursor {
                        t.focus
                    } else {
                        gpui::transparent_black()
                    })
                    .when(selected, |d| d.bg(t.selected))
                    .when(!selected, |d| d.hover(|d| d.bg(t.hover)))
                    .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                        this.app.done_cursor = Some(id.clone());
                        this.app.region = Region::Done;
                        if event.click_count() >= 2 {
                            this.app.reveal_done();
                        }
                        cx.notify();
                    }))
                    .child(
                        div()
                            .flex()
                            .gap_2()
                            .child(check(task, t))
                            .child(title(task, t)),
                    )
                    .child(
                        div()
                            .pl(px(20.))
                            .text_size(px(11.))
                            .text_color(t.placeholder)
                            .child(list),
                    )
                    .into_any_element(),
            );
        }
        if rows.is_empty() {
            rows.push(
                div()
                    .p_3()
                    .text_color(t.placeholder)
                    .child("Nothing finished in the last fortnight.")
                    .into_any_element(),
            );
        }
        div()
            .id("done-rail")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .py_1()
            .children(rows)
    }

    pub(super) fn inspector_pane(
        &self,
        t: Tokens,
        stops: Vec<Stop>,
        cx: &mut Context<Self>,
    ) -> impl IntoElement {
        let active = self.app.region == Region::Inspector;
        let cursor = self.app.inspector_cursor.min(stops.len().saturating_sub(1));
        let editing = match &self.app.editing {
            Some(Editing::InspectorField { stop, .. }) => Some(*stop),
            _ => None,
        };
        let body: Vec<AnyElement> = if stops.is_empty() {
            vec![
                div()
                    .text_color(t.placeholder)
                    .child("Nothing selected")
                    .into_any_element(),
            ]
        } else {
            stops
                .iter()
                .enumerate()
                .map(|(ix, stop)| {
                    let ringed = active && ix == cursor;
                    let open = editing == Some(stop.id);
                    let value: AnyElement = if open {
                        div()
                            .flex_1()
                            .min_w_0()
                            .px_1()
                            .rounded(px(4.))
                            .border_1()
                            .border_color(t.accent)
                            .bg(t.background)
                            .flex()
                            .child(editing_field(&self.field, "", t, self.input_hook()))
                            .into_any_element()
                    } else {
                        let tone = if stop.empty {
                            t.placeholder
                        } else if stop.kind == StopKind::Action && stop.label.is_empty() {
                            t.muted
                        } else {
                            t.text
                        };
                        if stop.id == "links" {
                            self.links_row(stop, tone, t, cx)
                        } else if matches!(stop.id, "agent-context" | "list-context") && !stop.empty
                        {
                            context_chip(stop.value.clone(), t, cx)
                        } else {
                            let multiline = matches!(stop.kind, StopKind::Text { multiline: true });
                            div()
                                .flex_1()
                                .min_w_0()
                                .px_1()
                                .text_color(tone)
                                .when(stop.id == "title", |d| {
                                    d.text_size(px(16.)).font_weight(FontWeight::MEDIUM)
                                })
                                .when(!multiline, |d| d.truncate())
                                .when(multiline && !stop.empty, |d| {
                                    d.flex().flex_col().children(
                                        stop.value
                                            .lines()
                                            .map(|line| {
                                                div()
                                                    .min_h(px(18.))
                                                    .child(SharedString::from(line.to_string()))
                                            })
                                            .collect::<Vec<_>>(),
                                    )
                                })
                                .when(!multiline || stop.empty, |d| d.child(stop.value.clone()))
                                .into_any_element()
                        }
                    };
                    let nested_daily = stop.id.starts_with("daily-");
                    div()
                        .id(("inspector-stop", ix))
                        .when(stop.group && ix > 0, |d| {
                            d.mt_2().pt_2().border_t_1().border_color(t.border_variant)
                        })
                        .when(nested_daily, |d| {
                            d.ml(px(10.))
                                .pl(px(8.))
                                .border_l_1()
                                .border_color(t.indent_guide)
                        })
                        .child(
                            div()
                                .id(("inspector-row", ix))
                                .flex()
                                .items_start()
                                .gap_2()
                                .py(px(3.))
                                .px_1()
                                .rounded(px(4.))
                                .border_1()
                                .border_color(if ringed && !open {
                                    t.focus
                                } else {
                                    gpui::transparent_black()
                                })
                                .when(ringed, |d| d.bg(t.hover))
                                .hover(|d| d.bg(t.hover))
                                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                    this.app.enter_inspector_region();
                                    this.app.inspector_cursor = ix;
                                    let before = this.app.editing.clone();
                                    this.app.activate_inspector();
                                    if this.app.editing != before {
                                        this.begin_editing();
                                    }
                                    this.after_change(cx);
                                    cx.notify();
                                }))
                                .when(stop.labelled(), |d| {
                                    d.child(
                                        div()
                                            .w(px(72.))
                                            .h(px(ROW_LINE))
                                            .flex_none()
                                            .flex()
                                            .items_center()
                                            .text_size(px(12.))
                                            .text_color(if ringed { t.accent } else { t.muted })
                                            .child(stop.label),
                                    )
                                })
                                .when_some(stop.icon().filter(|_| !stop.labelled()), |d, glyph| {
                                    d.child(
                                        div()
                                            .id(("inspector-icon", ix))
                                            .when_some(stop.tip(), |d, text| {
                                                d.tooltip(super::widgets::tip(text, t))
                                            })
                                            .w(px(16.))
                                            .h(px(ROW_LINE))
                                            .flex_none()
                                            .flex()
                                            .items_center()
                                            .child(icon(glyph, 14.).text_color(if ringed {
                                                t.accent
                                            } else {
                                                t.muted
                                            })),
                                    )
                                })
                                .child(value)
                                // Beside Start focus, which is a plain timer:
                                // a pomodoro, timed blocks with breaks.
                                .when(stop.id == "focus" && !open, |d| {
                                    d.child(
                                        div()
                                            .id("inspector-pomodoro")
                                            .flex_none()
                                            .h(px(ROW_LINE))
                                            .px(px(3.))
                                            .flex()
                                            .items_center()
                                            .gap_1()
                                            .rounded(px(4.))
                                            .hover(|d| d.bg(t.hover))
                                            .tooltip(super::widgets::tip(
                                                "Start a pomodoro: timed blocks with breaks",
                                                t,
                                            ))
                                            .on_click(cx.listener(|this, _: &ClickEvent, _, cx| {
                                                cx.stop_propagation();
                                                this.app.run(crate::keys::START_POMODORO, None);
                                                this.after_change(cx);
                                                cx.notify();
                                            }))
                                            .child(icon("timer", 13.).text_color(t.muted))
                                            .when_some(
                                                self.app.key_hint(crate::keys::START_POMODORO),
                                                |d, keys| {
                                                    d.child(super::widgets::key_hint(keys, t))
                                                },
                                            ),
                                    )
                                })
                                // The notes share their line with the
                                // Markdown editor's maximise button.
                                .when_some(
                                    (stop.id == "notes" && !open)
                                        .then(|| self.app.selected_task.clone())
                                        .flatten()
                                        .and_then(|id| self.app.notes_editor_tip(&id)),
                                    |d, tip| {
                                        d.child(
                                            div()
                                                .id("inspector-maximise-notes")
                                                .flex_none()
                                                .h(px(18.))
                                                .px(px(3.))
                                                .flex()
                                                .items_center()
                                                .gap_1()
                                                .rounded(px(4.))
                                                .hover(|d| d.bg(t.hover))
                                                .tooltip(super::widgets::tip(tip, t))
                                                .on_click(cx.listener(
                                                    |this, _: &ClickEvent, _, cx| {
                                                        cx.stop_propagation();
                                                        this.app.open_notes_editor();
                                                        this.after_change(cx);
                                                        cx.notify();
                                                    },
                                                ))
                                                .child(icon("maximize-2", 13.).text_color(t.muted))
                                                .when_some(
                                                    self.app.key_hint("taskMaximiseNotes"),
                                                    |d, keys| {
                                                        d.child(super::widgets::key_hint(keys, t))
                                                    },
                                                ),
                                        )
                                    },
                                )
                                .when_some(
                                    stop.command()
                                        .filter(|_| !open && stop.id != "title")
                                        .and_then(|c| self.app.key_hint(c)),
                                    |d, keys| {
                                        // Centred on the row's first line,
                                        // as the hints in its buttons are.
                                        d.child(
                                            div()
                                                .flex_none()
                                                .h(px(ROW_LINE))
                                                .flex()
                                                .items_center()
                                                .child(super::widgets::key_hint(keys, t)),
                                        )
                                    },
                                ),
                        )
                        .when_some(
                            match &self.app.editing {
                                Some(Editing::Date(edit)) if edit.stop == stop.id => Some(edit),
                                _ => None,
                            },
                            |d, edit| d.child(floating(self.date_panel(edit, t, cx))),
                        )
                        .when_some(
                            match &self.app.editing {
                                Some(Editing::Repeat(edit)) if stop.id == "repeat" => Some(edit),
                                _ => None,
                            },
                            |d, edit| d.child(floating(self.repeat_panel(edit, t, cx))),
                        )
                        .when_some(
                            match &self.app.editing {
                                Some(Editing::Log(edit)) if stop.id == "log" => Some(edit),
                                _ => None,
                            },
                            |d, edit| d.child(floating(self.log_panel(edit, t, cx))),
                        )
                        .when_some(
                            (stop.id == "daily")
                                .then(|| self.app.selected_daily_progress())
                                .flatten(),
                            |d, (_, snap)| d.child(daily_horizons_card(&snap, t)),
                        )
                        .into_any_element()
                })
                .collect()
        };
        div()
            .id("inspector")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .p_2()
            .flex()
            .flex_col()
            .children(body)
    }
}

/// Multi-horizon progress breakdown (`Today`, `This week`, `This month`,
/// `Goal` / `Signal` / `Block`) rendered inside the Inspector for daily tasks.
fn daily_horizons_card(
    snap: &takt_core::daily_progress::DailyProgressSnapshot,
    t: Tokens,
) -> AnyElement {
    use crate::state::today::{format_metric_number, short_unit};
    use takt_core::daily_progress::{DailyLens, HorizonProgress};

    let unit = short_unit(snap.metric_unit.as_deref());
    let has_metric = snap.today.metric_done.is_some()
        || snap.latest_metric_value.is_some()
        || snap.today.metric_target.is_some()
        || snap.metric_goal.is_some();

    let bar_row = |label: &'static str, right: String, frac: f32, fill: gpui::Hsla| {
        progress_bar_row(label, right, frac, fill, t)
    };

    let horizon_row = |label: &'static str, h: &HorizonProgress| {
        if has_metric && let Some(target) = h.metric_target.filter(|v| *v > 0.0) {
            let done = h.metric_done.unwrap_or(0.0);
            let frac = (done / target) as f32;
            let fill = if frac >= 1.0 { t.success } else { t.accent };
            let right = format!(
                "{}/{}{unit} · {}/{}d",
                format_metric_number(done),
                format_metric_number(target),
                h.sessions_done,
                h.sessions_scheduled
            );
            bar_row(label, right, frac, fill)
        } else {
            let frac = if h.sessions_scheduled > 0 {
                h.sessions_done as f32 / h.sessions_scheduled as f32
            } else if h.sessions_done > 0 {
                1.0
            } else {
                0.0
            };
            let fill = if frac >= 1.0 { t.success } else { t.accent };
            let right = if let Some(done) = h.metric_done.filter(|v| *v > 0.0) {
                format!(
                    "+{}{unit} · {}/{}d",
                    format_metric_number(done),
                    h.sessions_done,
                    h.sessions_scheduled
                )
            } else {
                format!("{}/{} days", h.sessions_done, h.sessions_scheduled)
            };
            bar_row(label, right, frac, fill)
        }
    };

    let mut rows: Vec<AnyElement> = Vec::new();
    // Today row.
    let today_fill = if snap.today.sessions_done > 0 {
        t.success
    } else {
        t.accent
    };
    if has_metric && let Some(target) = snap.today.metric_target.filter(|v| *v > 0.0) {
        let done = snap.today.metric_done.unwrap_or(0.0);
        let status = if snap.today.sessions_done > 0 {
            "banked"
        } else if snap.ready_to_bank {
            "ready"
        } else {
            ""
        };
        let suffix = if status.is_empty() {
            String::new()
        } else {
            format!(" · {status}")
        };
        rows.push(bar_row(
            "Today",
            format!(
                "+{}/{}{unit}{suffix}",
                format_metric_number(done),
                format_metric_number(target)
            ),
            (done / target) as f32,
            today_fill,
        ));
    } else {
        let right = if snap.today.sessions_done > 0 {
            "Banked".into()
        } else {
            "Not yet".into()
        };
        rows.push(bar_row(
            "Today",
            right,
            if snap.today.sessions_done > 0 {
                1.0
            } else {
                0.0
            },
            today_fill,
        ));
    }

    let (week_label, month_label) = if snap.rolling_horizons {
        ("Last 7 days", "Last 30 days")
    } else {
        ("This week", "This month")
    };
    rows.push(horizon_row(week_label, &snap.this_week));
    rows.push(horizon_row(month_label, &snap.this_month));

    match snap.lens {
        DailyLens::Build => {
            if let (Some(val), Some(goal)) = (snap.latest_metric_value, snap.metric_goal)
                && goal > 0.0
            {
                let frac = (val / goal) as f32;
                let fill = if frac >= 1.0 { t.success } else { t.accent };
                rows.push(bar_row(
                    "Goal",
                    format!(
                        "{}/{}{unit}",
                        format_metric_number(val),
                        format_metric_number(goal)
                    ),
                    frac,
                    fill,
                ));
            } else if snap.total_sessions > 0 {
                // Squares live inline on the task row for immediate visual feedback;
                // the inspector focuses on multi-horizon bars and total banked.
                rows.push(
                    div()
                        .pt(px(2.))
                        .flex()
                        .items_center()
                        .justify_between()
                        .text_size(px(11.))
                        .child(div().text_color(t.muted).child("Total"))
                        .child(
                            div()
                                .font_family(MONO_FONT)
                                .text_color(t.placeholder)
                                .child(format!("{} banked", snap.total_sessions)),
                        )
                        .into_any_element(),
                );
            }
        }
        DailyLens::Sustain => {
            let now_pct = (snap.signal_now * 100.0).round() as i64;
            let next_pct = (snap.signal_if_done * 100.0).round() as i64;
            let fill = if snap.signal_now < 0.50 {
                t.warning
            } else if snap.signal_now >= 0.75 {
                t.success
            } else {
                t.accent
            };
            let label = if next_pct > now_pct {
                format!("{now_pct}% → {next_pct}% tonight")
            } else {
                format!("{now_pct}%")
            };
            rows.push(bar_row("Signal", label, snap.signal_now as f32, fill));
            if let (Some(done), Some(target)) = (snap.block_done, snap.block_target)
                && target > 0
            {
                let left = snap
                    .block_days_left
                    .map(|d| format!(" · {d}d left"))
                    .unwrap_or_default();
                let frac = done as f32 / target as f32;
                let fill = if frac >= 1.0 { t.success } else { t.accent };
                rows.push(bar_row(
                    "Block",
                    format!("{done}/{target}{left}"),
                    frac,
                    fill,
                ));
            }
        }
    }

    // Visually nested under "Make daily progress" with the same indent guide.
    div()
        .ml(px(10.))
        .pl(px(8.))
        .border_l_1()
        .border_color(t.indent_guide)
        .py(px(4.))
        .child(
            div()
                .p_2()
                .rounded(px(5.))
                .border_1()
                .border_color(t.border)
                .bg(t.background)
                .flex()
                .flex_col()
                .gap(px(7.))
                .children(rows),
        )
        .into_any_element()
}

/// High-contrast recessed progress bar readable across both light and dark themes:
/// distinct bordered track (`t.surface` + `t.border`) with solid filled segment
/// and explicit percentage readout.
fn progress_bar_row(
    label: &str,
    right: String,
    frac: f32,
    fill: gpui::Hsla,
    t: Tokens,
) -> AnyElement {
    let clamped = frac.clamp(0.0, 1.0);
    let pct = (clamped * 100.0).round() as i64;
    let label_owned = label.to_string();
    div()
        .flex()
        .flex_col()
        .gap(px(3.))
        .child(
            div()
                .flex()
                .items_center()
                .justify_between()
                .gap_2()
                .text_size(px(11.))
                .child(div().text_color(t.muted).truncate().child(label_owned))
                .child(
                    div()
                        .flex()
                        .items_center()
                        .gap_1()
                        .flex_none()
                        .font_family(MONO_FONT)
                        .child(div().text_color(t.text).child(right))
                        .child(div().text_color(t.placeholder).child(format!("{pct}%"))),
                ),
        )
        .child(
            div()
                .h(px(7.))
                .w_full()
                .rounded(px(3.5))
                .bg(t.surface)
                .border_1()
                .border_color(t.border)
                .overflow_hidden()
                .when(clamped > 0.0, |d| {
                    d.child(
                        div()
                            .h_full()
                            .w(gpui::relative(clamped))
                            .min_w(px(4.))
                            .bg(fill),
                    )
                }),
        )
        .into_any_element()
}

impl Takt {
    pub(super) fn conditions_pane(&self, t: Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let active = self.app.region == Region::Conditions;
        let cursor = self.app.condition_cursor();
        let editing_time = matches!(self.app.editing, Some(Editing::ConditionTime));
        let editing_name = match &self.app.editing {
            Some(Editing::ConditionName(id)) => Some(id.clone()),
            _ => None,
        };
        let editing_category = matches!(self.app.editing, Some(Editing::CategoryName(_)));
        let mut rows: Vec<AnyElement> = Vec::new();
        for (ix, (row, view)) in self.app.condition_views().into_iter().enumerate() {
            if let Some(heading) = &view.heading {
                rows.push(
                    div()
                        .px_3()
                        .pt_3()
                        .pb_1()
                        .text_size(px(11.))
                        .text_color(t.placeholder)
                        .child(heading.clone())
                        .into_any_element(),
                );
            }
            let here = row == cursor;
            let field = (editing_time && row == crate::state::conditions::Row::Time)
                || (editing_name.as_ref().is_some_and(|id| match (&row, id) {
                    (crate::state::conditions::Row::Add, None) => true,
                    (crate::state::conditions::Row::Condition(c), Some(id)) => c == id,
                    _ => false,
                }))
                || (editing_category && here);
            let target = row.clone();
            rows.push(
                div()
                    .id(("condition-row", ix))
                    .h(px(ROW_HEIGHT))
                    .mx_1()
                    .px_2()
                    .when(view.indent, |d| d.pl(px(18.)))
                    .flex()
                    .items_center()
                    .gap_2()
                    .rounded(px(4.))
                    .border_1()
                    .border_color(if here && active {
                        t.focus
                    } else {
                        gpui::transparent_black()
                    })
                    .when(here, |d| d.bg(t.selected))
                    .when(!here, |d| d.hover(|d| d.bg(t.hover)))
                    .on_click(cx.listener(move |this, event: &ClickEvent, _, cx| {
                        this.app.conditions.cursor = Some(target.clone());
                        this.app.region = Region::Conditions;
                        if event.click_count() >= 2 {
                            this.app.run("conditionsToggle", Some("space"));
                        }
                        cx.notify();
                    }))
                    .when_some(row.condition_id().map(str::to_string), |d, id| {
                        d.on_mouse_down(
                            gpui::MouseButton::Right,
                            cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                                this.app.open_condition_menu(
                                    &id,
                                    crate::ui::zoom::unzoom(e.position.x),
                                    crate::ui::zoom::unzoom(e.position.y),
                                );
                                cx.notify();
                            }),
                        )
                    })
                    .when_some(view.on, |d, on| {
                        d.child(
                            div()
                                .w(px(12.))
                                .flex_none()
                                .text_size(px(11.))
                                .text_color(if on { t.success } else { t.placeholder })
                                .child(if on { "☑" } else { "☐" }),
                        )
                    })
                    .child(if field {
                        self.field_inline(t, "Name").into_any_element()
                    } else {
                        div()
                            .flex_1()
                            .min_w_0()
                            .truncate()
                            .text_color(if view.dim { t.muted } else { t.text })
                            .child(view.label.clone())
                            .into_any_element()
                    })
                    .when(!field, |d| {
                        d.child(
                            div()
                                .max_w(px(180.))
                                .truncate()
                                .text_size(px(11.))
                                .text_color(t.placeholder)
                                .child(view.value.clone()),
                        )
                    })
                    .into_any_element(),
            );
        }
        if let Some((id, tasks)) = &self.app.conditions.tasks_for {
            let name = self
                .app
                .condition(id)
                .map(|c| c.name.clone())
                .unwrap_or_default();
            rows.push(
                div()
                    .px_3()
                    .pt_3()
                    .pb_1()
                    .text_size(px(11.))
                    .text_color(t.placeholder)
                    .child(format!("Tasks that need {name}"))
                    .into_any_element(),
            );
            for task in tasks {
                rows.push(
                    div()
                        .px_3()
                        .py(px(2.))
                        .truncate()
                        .child(task.title.clone())
                        .into_any_element(),
                );
            }
        }
        div()
            .id("conditions")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .py_1()
            .children(rows)
    }

    pub(super) fn timeline_pane(&self, t: Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let timeline = &self.app.timeline;
        let active = self.app.region == Region::Timeline;
        let Some(shaped) = timeline.shaped.clone() else {
            return div().p_3().text_color(t.placeholder).child("No focus yet.");
        };
        let layout = &shaped.layout;
        let span_minutes = ((layout.end_ms - layout.start_ms) as f32 / 60_000.).max(60.);
        let lanes = layout.lane_count.max(1);
        let hours = (span_minutes / 60.).ceil() as usize;
        let start_hour = {
            use chrono::{Local, TimeZone, Timelike};
            Local
                .timestamp_millis_opt(layout.start_ms)
                .single()
                .map_or(0, |time| time.hour() as usize)
        };
        let day = if self.app.timeline_is_today() {
            "Today".to_string()
        } else {
            format_day(timeline.day_ms)
        };
        let summaries = timeline.summaries();
        let palette = [t.accent, t.success, t.warning, t.error, t.muted];
        let colour_of = |task: &Option<String>| {
            let ix = summaries
                .iter()
                .position(|(_, id, _, _)| id == task)
                .unwrap_or(0);
            palette[ix % palette.len()]
        };
        let chart = div()
            .flex_1()
            .min_w_0()
            .h_full()
            .p_2()
            .flex()
            .flex_col()
            .child(
                div()
                    .flex()
                    .text_size(px(10.))
                    .text_color(t.placeholder)
                    .children((0..hours).map(|h| {
                        div()
                            .flex_1()
                            .border_l_1()
                            .border_color(t.border_variant)
                            .pl_1()
                            .child(format!("{:02}", (start_hour + h) % 24))
                    })),
            )
            .child(
                div()
                    .relative()
                    .flex_1()
                    .children(layout.placements.iter().filter_map(|placement| {
                        let block = timeline.blocks.get(placement.block as usize)?;
                        let left = placement.offset_minutes as f32 / span_minutes;
                        let width = (placement.minutes as f32 / span_minutes).max(0.004);
                        let top = placement.lane as f32 * 26.;
                        Some(
                            div()
                                .absolute()
                                .left(gpui::relative(left))
                                .w(gpui::relative(width))
                                .top(px(top + 4.))
                                .h(px(22.))
                                .rounded(px(3.))
                                .bg(colour_of(&block.task_id).opacity(0.35))
                                .border_1()
                                .border_color(colour_of(&block.task_id))
                                .px_1()
                                .text_size(px(10.))
                                .truncate()
                                .child(block.title.clone()),
                        )
                    }))
                    .h(px(lanes as f32 * 26. + 8.)),
            );
        let total = shaped.total_seconds / 60;
        let side =
            div()
                .id("timeline-side")
                .w(px(260.))
                .flex_none()
                .h_full()
                .border_l_1()
                .border_color(t.border_variant)
                .overflow_y_scroll()
                .p_2()
                .child(div().pb_2().child(if self.app.prefs.focus_points {
                    format!(
                        "{day} · {}h {:02}m · {:.0} pts",
                        total / 60,
                        total % 60,
                        shaped.points
                    )
                } else {
                    format!("{day} · {}h {:02}m", total / 60, total % 60)
                }))
                .children(summaries.iter().enumerate().map(
                    |(ix, (title, task, seconds, blocks))| {
                        let here = ix == timeline.cursor;
                        let minutes = seconds / 60;
                        div()
                            .id(("timeline-task", ix))
                            .px_1()
                            .py(px(2.))
                            .flex()
                            .gap_2()
                            .rounded(px(4.))
                            .border_1()
                            .border_color(if here && active {
                                t.focus
                            } else {
                                gpui::transparent_black()
                            })
                            .when(here, |d| d.bg(t.selected))
                            .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                                this.app.timeline.cursor = ix;
                                this.app.region = Region::Timeline;
                                cx.notify();
                            }))
                            .child(
                                div()
                                    .w(px(8.))
                                    .h(px(8.))
                                    .mt(px(5.))
                                    .rounded(px(2.))
                                    .bg(colour_of(task)),
                            )
                            .child(div().flex_1().min_w_0().truncate().child(title.clone()))
                            .child(
                                div()
                                    .text_size(px(11.))
                                    .text_color(t.placeholder)
                                    .child(format!("{minutes}m · {blocks}")),
                            )
                    },
                ));
        div().flex_1().min_h_0().flex().child(chart).child(side)
    }

    pub(super) fn progress_pane(&self, t: Tokens, cx: &mut Context<Self>) -> impl IntoElement {
        let dailies = &self.app.daily_progress_board;
        let chart: AnyElement = match self.app.progress.clone() {
            None => div()
                .flex_1()
                .p_3()
                .text_color(t.placeholder)
                .child("No progress yet.")
                .into_any_element(),
            Some(progress) => {
                let most = progress
                    .days
                    .iter()
                    .map(|d| d.completed.max(d.added))
                    .max()
                    .unwrap_or(1)
                    .max(1) as f32;
                let most_focus = progress
                    .days
                    .iter()
                    .map(|d| d.focus_minutes)
                    .max()
                    .unwrap_or(1)
                    .max(1) as f32;
                div()
                    .flex_1()
                    .min_w_0()
                    .min_h_0()
                    .flex()
                    .flex_col()
                    .p_2()
                    .gap_2()
                    .child(div().text_size(px(12.)).text_color(t.muted).child(format!(
                        "Last {} days · {} closed · {} added · {}h {:02}m focused",
                        progress.days.len(),
                        progress.total_completed,
                        progress.total_added,
                        progress.focus_minutes / 60,
                        progress.focus_minutes % 60
                    )))
                    .child(
                        div()
                            .flex_1()
                            .min_h_0()
                            .flex()
                            .items_end()
                            .gap_1()
                            .children(progress.days.iter().enumerate().map(|(ix, day)| {
                                let best = progress.best_day == Some(ix as u32);
                                let label = {
                                    use chrono::{Local, TimeZone};
                                    Local
                                        .timestamp_millis_opt(day.day_start_ms)
                                        .single()
                                        .map(|d| d.format("%a").to_string())
                                        .unwrap_or_default()
                                };
                                div()
                                    .flex_1()
                                    .h_full()
                                    .flex()
                                    .flex_col()
                                    .justify_end()
                                    .items_center()
                                    .gap(px(2.))
                                    .child(
                                        div()
                                            .w_full()
                                            .flex()
                                            .items_end()
                                            .justify_center()
                                            .gap(px(2.))
                                            .h(px(130.))
                                            .child(
                                                div()
                                                    .w(px(8.))
                                                    .h(gpui::relative(day.completed as f32 / most))
                                                    .bg(if best {
                                                        t.success
                                                    } else {
                                                        t.success.opacity(0.7)
                                                    }),
                                            )
                                            .child(
                                                div()
                                                    .w(px(8.))
                                                    .h(gpui::relative(day.added as f32 / most))
                                                    .bg(t.muted.opacity(0.5)),
                                            )
                                            .child(
                                                div()
                                                    .w(px(8.))
                                                    .h(gpui::relative(
                                                        day.focus_minutes as f32 / most_focus,
                                                    ))
                                                    .bg(t.accent.opacity(0.7)),
                                            ),
                                    )
                                    .child(
                                        div()
                                            .text_size(px(10.))
                                            .text_color(t.placeholder)
                                            .child(format!("{label} {}", day.completed)),
                                    )
                            })),
                    )
                    .child(
                        div()
                            .flex()
                            .gap_3()
                            .text_size(px(10.))
                            .text_color(t.placeholder)
                            .child(div().text_color(t.success).child("■ closed"))
                            .child(div().text_color(t.muted).child("■ added"))
                            .child(div().text_color(t.accent).child("■ focus")),
                    )
                    .into_any_element()
            }
        };

        if dailies.is_empty() {
            return div().flex_1().min_h_0().flex().child(chart);
        }

        let daily_rows: Vec<AnyElement> = dailies
            .iter()
            .enumerate()
            .map(|(ix, entry)| {
                use crate::state::today::{format_metric_number, short_unit};
                use takt_core::daily_progress::DailyLens;

                let snap = &entry.snapshot;
                let unit = short_unit(snap.metric_unit.as_deref());
                let (right, frac, fill) = match snap.lens {
                    DailyLens::Sustain => {
                        let now_pct = (snap.signal_now * 100.0).round() as i64;
                        let next_pct = (snap.signal_if_done * 100.0).round() as i64;
                        let text = if next_pct > now_pct {
                            format!(
                                "{now_pct}%→{next_pct}% · 7d {}/{}",
                                snap.this_week.sessions_done, snap.this_week.sessions_scheduled
                            )
                        } else {
                            format!(
                                "{now_pct}% · 7d {}/{}",
                                snap.this_week.sessions_done, snap.this_week.sessions_scheduled
                            )
                        };
                        let fill = if snap.signal_now < 0.50 {
                            t.warning
                        } else if snap.signal_now >= 0.75 {
                            t.success
                        } else {
                            t.accent
                        };
                        (text, snap.signal_now as f32, fill)
                    }
                    DailyLens::Build => {
                        if let (Some(val), Some(goal)) =
                            (snap.latest_metric_value, snap.metric_goal)
                            && goal > 0.0
                        {
                            let frac = (val / goal) as f32;
                            let fill = if frac >= 1.0 { t.success } else { t.accent };
                            let w_part = snap
                                .this_week
                                .metric_target
                                .map(|wt| {
                                    format!(
                                        " · W {}/{}{unit}",
                                        format_metric_number(
                                            snap.this_week.metric_done.unwrap_or(0.0)
                                        ),
                                        format_metric_number(wt)
                                    )
                                })
                                .unwrap_or_default();
                            (
                                format!(
                                    "{}/{}{unit}{w_part}",
                                    format_metric_number(val),
                                    format_metric_number(goal)
                                ),
                                frac,
                                fill,
                            )
                        } else {
                            let sched = snap.this_week.sessions_scheduled.max(1);
                            let frac = snap.this_week.sessions_done as f32 / sched as f32;
                            let fill = if frac >= 1.0 { t.success } else { t.accent };
                            let w_label = if snap.rolling_horizons { "7d" } else { "W" };
                            let m_label = if snap.rolling_horizons { "30d" } else { "M" };
                            (
                                format!(
                                    "{w_label} {}/{} · {m_label} {}/{}",
                                    snap.this_week.sessions_done,
                                    snap.this_week.sessions_scheduled,
                                    snap.this_month.sessions_done,
                                    snap.this_month.sessions_scheduled,
                                ),
                                frac,
                                fill,
                            )
                        }
                    }
                };
                let task_id = entry.task_id.clone();
                let list_id = entry.list_id.clone();
                div()
                    .id(("progress-daily", ix))
                    .px_2()
                    .py(px(4.))
                    .rounded(px(4.))
                    .hover(|d| d.bg(t.hover))
                    .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                        this.app.reveal_task(&task_id, &list_id);
                        this.app.prefs.right_dock_visible = true;
                        this.app.prefs.right_dock_tab = "inspector".into();
                        this.after_change(cx);
                        cx.notify();
                    }))
                    .child(progress_bar_row(&entry.title, right, frac, fill, t))
                    .into_any_element()
            })
            .collect();

        let dailies_col = div()
            .id("progress-dailies")
            .w(px(340.))
            .flex_none()
            .min_h_0()
            .overflow_y_scroll()
            .border_l_1()
            .border_color(t.border_variant)
            .p_2()
            .flex()
            .flex_col()
            .gap(px(4.))
            .child(
                div()
                    .px_2()
                    .text_size(px(11.))
                    .text_color(t.muted)
                    .child("Dailies · What you're working towards"),
            )
            .children(daily_rows);

        div()
            .flex_1()
            .min_h_0()
            .flex()
            .child(chart)
            .child(dailies_col)
    }
}

impl Takt {
    /// The task's links, each a chip of its kind's icon and its name (a
    /// click opens it), wrapping as they need; with none, the row's own
    /// "Add a link". Return on the row opens the link finder.
    fn links_row(
        &self,
        stop: &Stop,
        tone: gpui::Hsla,
        t: Tokens,
        cx: &mut Context<Self>,
    ) -> AnyElement {
        if stop.links.is_empty() {
            return div()
                .flex_1()
                .min_w_0()
                .px_1()
                .text_color(tone)
                .child(stop.value.clone())
                .into_any_element();
        }
        let vaults = self.app.obsidian_vaults();
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_wrap()
            .gap_1()
            .children(stop.links.iter().enumerate().map(|(ix, link)| {
                let (mut glyph, colour) = link_glyph(&link.icon, t);
                // A file kept in Drive shows Drive's mark, in its type's
                // colour; Docs, Sheets and Slides already say where they are.
                if link.kind == takt_core::links::LinkKind::Drive
                    && matches!(link.icon.as_str(), "image" | "pdf" | "file")
                {
                    glyph = "drive";
                }
                let url = link.url.clone();
                let preview = super::link_preview::tip(
                    link.clone(),
                    self.app.google_client_id(),
                    vaults.clone(),
                    t,
                );
                let menu_link = link.clone();
                div()
                    .id(("task-link", ix))
                    .max_w(px(220.))
                    .h(px(ROW_LINE))
                    .px(px(6.))
                    .flex()
                    .items_center()
                    .gap_1()
                    .rounded(px(4.))
                    .border_1()
                    .border_color(t.border_variant)
                    .hover(|d| d.bg(t.hover))
                    .tooltip(preview)
                    .on_click(cx.listener(move |_, _: &ClickEvent, _, cx| {
                        cx.stop_propagation();
                        crate::state::pickers::open_address(&url);
                    }))
                    .on_mouse_down(
                        gpui::MouseButton::Right,
                        cx.listener(move |this, e: &gpui::MouseDownEvent, _, cx| {
                            this.app.open_link_menu(
                                &menu_link,
                                crate::ui::zoom::unzoom(e.position.x),
                                crate::ui::zoom::unzoom(e.position.y),
                            );
                            cx.stop_propagation();
                            cx.notify();
                        }),
                    )
                    .child(icon(glyph, 13.).flex_none().text_color(colour))
                    .child(
                        div()
                            .min_w_0()
                            .truncate()
                            .text_size(px(12.))
                            .text_color(t.text)
                            .child(link.title.clone()),
                    )
            }))
            .into_any_element()
    }
}

/// Agent context, written for the agent rather than to be read here: a
/// chip saying how long it is, which copies it on a click. Return on the
/// row still opens it to edit.
fn context_chip(text: String, t: Tokens, cx: &mut Context<Takt>) -> AnyElement {
    let words = text.split_whitespace().count();
    let label = if words == 1 {
        "1 word".to_string()
    } else {
        format!("{words} words")
    };
    div()
        .flex_1()
        .min_w_0()
        .flex()
        .child(
            div()
                .id("agent-context-chip")
                .h(px(ROW_LINE))
                .px(px(6.))
                .flex()
                .items_center()
                .gap_1()
                .rounded(px(6.))
                .border_1()
                .border_color(t.border_variant)
                .hover(|d| d.bg(t.hover))
                .cursor_pointer()
                .on_click(cx.listener(move |this, _: &ClickEvent, _, cx| {
                    cx.stop_propagation();
                    cx.write_to_clipboard(gpui::ClipboardItem::new_string(text.clone()));
                    this.app.message = Some("Agent context copied.".into());
                    cx.notify();
                }))
                .child(icon("copy", 13.).flex_none().text_color(t.muted))
                .child(div().text_size(px(12.)).text_color(t.text).child(label)),
        )
        .into_any_element()
}

/// The icon for a link's kind (`TaskLink::icon`), and its colour.
fn link_glyph(kind: &str, t: Tokens) -> (&'static str, gpui::Hsla) {
    match kind {
        "doc" => ("file-text", t.accent),
        "sheet" => ("sheet", t.success),
        "slides" => ("presentation", t.warning),
        "form" => ("form", t.accent),
        "pdf" => ("file-text", t.error),
        "image" => ("image", t.muted),
        "folder" => ("folder", t.muted),
        "note" => ("gem", t.accent),
        "file" => ("file", t.muted),
        _ => ("globe", t.muted),
    }
}
