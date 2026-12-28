use super::*;

/// What a drawn field needs to take the input method's text: the window's
/// view and its focus.
pub(super) type InputHook<V = Takt> = (gpui::WeakEntity<V>, gpui::FocusHandle);

/// The field's text with its caret, selection and what is being composed,
/// or the placeholder. With a hook, the field registers itself with the
/// input method while it is drawn.
pub(super) fn field_text<V: EntityInputHandler>(
    field: &TextField,
    placeholder: &str,
    t: Tokens,
    hook: Option<InputHook<V>>,
) -> AnyElement {
    let caret = || div().w(px(1.5)).h(px(15.)).flex_none().bg(t.accent);
    let body = if field.text.is_empty() {
        div().flex().items_center().child(caret()).child(
            div()
                .text_color(t.placeholder)
                .child(placeholder.to_string()),
        )
    } else {
        let selection = field.selection();
        let marked = field.marked.clone().unwrap_or(0..0);
        let mut lines = Vec::new();
        let mut line_start = 0;
        for line in field.text.split('\n') {
            let line_end = line_start + line.len();
            let mut cuts = vec![
                line_start,
                line_end,
                selection.start,
                selection.end,
                marked.start,
                marked.end,
                field.cursor,
            ];
            cuts.retain(|cut| (line_start..=line_end).contains(cut));
            cuts.sort_unstable();
            cuts.dedup();
            let mut pieces: Vec<AnyElement> = Vec::new();
            for pair in cuts.windows(2) {
                let (from, to) = (pair[0], pair[1]);
                if from == field.cursor && selection.is_empty() {
                    pieces.push(caret().into_any_element());
                }
                let selected = from >= selection.start && to <= selection.end && from < to;
                let composing = from >= marked.start && to <= marked.end && from < to;
                pieces.push(
                    div()
                        .when(selected, |d| d.bg(t.accent.opacity(0.3)))
                        .when(composing, |d| d.underline())
                        .child(SharedString::from(field.text[from..to].to_string()))
                        .into_any_element(),
                );
            }
            if field.cursor == line_end && selection.is_empty() {
                pieces.push(caret().into_any_element());
            }
            if pieces.is_empty() {
                pieces.push(div().h(px(18.)).into_any_element());
            }
            lines.push(
                div()
                    .flex()
                    .items_center()
                    .whitespace_nowrap()
                    .min_h(px(18.))
                    .children(pieces)
                    .into_any_element(),
            );
            line_start = line_end + 1;
        }
        div().flex().flex_col().children(lines)
    };
    let Some((view, focus)) = hook else {
        return body.into_any_element();
    };
    div()
        .relative()
        .child(body)
        .child(
            gpui::canvas(
                |bounds, _, _| bounds,
                move |bounds, _, window, cx| {
                    if let Some(view) = view.upgrade() {
                        window.handle_input(
                            &focus,
                            gpui::ElementInputHandler::new(bounds, view),
                            cx,
                        );
                    }
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
        .into_any_element()
}

/// [`field_text`] for a one-line box: text longer than the box is clipped
/// rather than spilling over its neighbours, and while the caret is at the
/// end the end is shown, so you see what you type. The text is at least the
/// box's width, so short text stays left-aligned.
pub(super) fn field_line<V: EntityInputHandler>(
    field: &TextField,
    placeholder: &str,
    t: Tokens,
    hook: Option<InputHook<V>>,
) -> AnyElement {
    let at_end = field.cursor == field.text.len();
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
                .child(field_text(field, placeholder, t, hook)),
        )
        .into_any_element()
}

/// A run with no spaces longer than this is cut into pieces, or a pasted
/// address would be one piece wider than its box.
const LONG_WORD: usize = 24;
/// The longest piece such a run is cut into.
const LONG_WORD_PIECE: usize = 12;

/// Where a line may wrap, as byte offsets into it: before each word, and
/// inside a word too long to fit (after its punctuation where it has some).
fn wrap_cuts(line: &str) -> Vec<usize> {
    let mut cuts = Vec::new();
    let mut start = 0;
    for word in line.split_inclusive(char::is_whitespace) {
        if start > 0 && !word.starts_with(char::is_whitespace) {
            cuts.push(start);
        }
        let bare = word.trim_end();
        if bare.chars().count() > LONG_WORD {
            let mut length = 0;
            for (ix, c) in bare.char_indices() {
                length += 1;
                let next = ix + c.len_utf8();
                let punctuated = length >= LONG_WORD_PIECE / 2 && "/?&=#-_.,:;".contains(c);
                if next < bare.len() && (length == LONG_WORD_PIECE || punctuated) {
                    cuts.push(start + next);
                    length = 0;
                }
            }
        }
        start += word.len();
    }
    cuts
}

/// The field being typed into: wrapped when it holds several lines, else
/// one clipped line.
pub(super) fn editing_field<V: EntityInputHandler>(
    field: &TextField,
    placeholder: &str,
    t: Tokens,
    hook: Option<InputHook<V>>,
) -> AnyElement {
    if field.multiline {
        div()
            .flex_1()
            .min_w_0()
            .flex()
            .flex_col()
            .child(wrapped_field(field, placeholder, t, hook))
            .into_any_element()
    } else {
        field_line(field, placeholder, t, hook)
    }
}

/// The field as lines that wrap at words, for a box narrower than its
/// text: the notes editor, the inspector's notes, the agent's message. Each line is a child of the
/// element that scrolls them, so the caret's line can be scrolled to.
pub(super) fn wrapped_field<V: EntityInputHandler>(
    field: &TextField,
    placeholder: &str,
    t: Tokens,
    hook: Option<InputHook<V>>,
) -> AnyElement {
    let caret = || div().w(px(1.5)).h(px(16.)).flex_none().bg(t.accent);
    let body = if field.text.is_empty() {
        div().flex().items_center().child(caret()).child(
            div()
                .text_color(t.placeholder)
                .child(placeholder.to_string()),
        )
    } else {
        let selection = field.selection();
        let marked = field.marked.clone().unwrap_or(0..0);
        let text = &field.text;
        let mut lines = Vec::new();
        let mut line_start = 0;
        for line in text.split('\n') {
            let line_end = line_start + line.len();
            let mut cuts = vec![
                line_start,
                line_end,
                selection.start,
                selection.end,
                marked.start,
                marked.end,
                field.cursor,
            ];
            cuts.extend(wrap_cuts(line).into_iter().map(|ix| line_start + ix));
            cuts.retain(|cut| (line_start..=line_end).contains(cut));
            cuts.sort_unstable();
            cuts.dedup();
            let mut pieces: Vec<AnyElement> = Vec::new();
            for pair in cuts.windows(2) {
                let (from, to) = (pair[0], pair[1]);
                if from == field.cursor && selection.is_empty() {
                    pieces.push(caret().into_any_element());
                }
                let selected = from >= selection.start && to <= selection.end && from < to;
                let composing = from >= marked.start && to <= marked.end && from < to;
                pieces.push(
                    div()
                        .debug_selector(|| format!("field-piece-{from}"))
                        .whitespace_nowrap()
                        .when(selected, |d| d.bg(t.accent.opacity(0.3)))
                        .when(composing, |d| d.underline())
                        .child(SharedString::from(text[from..to].to_string()))
                        .into_any_element(),
                );
            }
            if field.cursor == line_end && selection.is_empty() {
                pieces.push(caret().into_any_element());
            }
            lines.push(
                div()
                    .flex()
                    .flex_wrap()
                    .items_center()
                    .min_h(px(19.))
                    .children(pieces)
                    .into_any_element(),
            );
            line_start = line_end + 1;
        }
        div().flex().flex_col().children(lines)
    };
    let Some((view, focus)) = hook else {
        return body.into_any_element();
    };
    div()
        .relative()
        .child(body)
        .child(
            gpui::canvas(
                |bounds, _, _| bounds,
                move |bounds, _, window, cx| {
                    if let Some(view) = view.upgrade() {
                        window.handle_input(
                            &focus,
                            gpui::ElementInputHandler::new(bounds, view),
                            cx,
                        );
                    }
                },
            )
            .absolute()
            .top_0()
            .left_0()
            .size_full(),
        )
        .into_any_element()
}

pub(super) fn check(task: &TaskRow, t: Tokens) -> impl IntoElement {
    let (glyph, colour): (&str, Hsla) = match task.status.as_str() {
        // The struck-through title says it is done; no mark beside it.
        "completed" => ("", t.success),
        "cancelled" => ("✕", t.placeholder),
        _ if task.item_kind.as_deref() == Some("list") => ("≡", t.muted),
        _ => ("", t.muted),
    };
    div()
        .w(px(12.))
        .flex_none()
        .text_size(px(11.))
        .text_color(colour)
        .child(glyph)
}

pub(super) fn title(task: &TaskRow, t: Tokens) -> impl IntoElement {
    title_greyed(task, false, t)
}

/// Primary single-line label that keeps its full natural width over secondary
/// siblings when space is tight, and fades smoothly on the right edge if it
/// still overflows.
pub(super) fn primary_fading(text: impl Into<SharedString>) -> gpui::Div {
    div()
        .flex_auto()
        .min_w_0()
        .overflow_hidden()
        .child(super::fading_text::FadingText::primary(text))
}

/// Secondary inline label (parent trail, list, reason, folder) that yields
/// space to the primary task title first and fades smoothly to invisible as
/// space runs out.
pub(super) fn secondary_fading(text: impl Into<SharedString>, t: Tokens) -> gpui::Div {
    div()
        .min_w_0()
        .overflow_hidden()
        .map(|mut d| {
            d.style().flex_grow = Some(0.);
            d.style().flex_shrink = Some(10_000.);
            d.style().flex_basis = Some(gpui::Length::Auto);
            d
        })
        .text_size(px(11.))
        .text_color(t.placeholder)
        .child(super::fading_text::FadingText::secondary(text))
}

/// The title, stepped back when the task is blocked or buried.
pub(super) fn title_greyed(task: &TaskRow, greyed: bool, t: Tokens) -> impl IntoElement {
    let done = task.status != "open";
    primary_fading(task.title.clone())
        .when(done, |d| d.text_color(t.placeholder).line_through())
        .when(greyed && !done, |d| d.text_color(t.placeholder))
}

/// What the details say about a task: priority, waiting on, tags, a link,
/// blocked or buried.
pub(super) fn detail_chips(app: &crate::state::App, task: &TaskRow, t: Tokens) -> Vec<AnyElement> {
    detail_chips_showing(app, task, true, t)
}

/// [`detail_chips`], leaving out "later" where the row already says when
/// it starts.
pub(super) fn detail_chips_showing(
    app: &crate::state::App,
    task: &TaskRow,
    later_chip: bool,
    t: Tokens,
) -> Vec<AnyElement> {
    let mut chips: Vec<AnyElement> = Vec::new();
    let small = |text: String, colour: Hsla| {
        div()
            .text_size(px(11.))
            .text_color(colour)
            .flex_none()
            .child(text)
            .into_any_element()
    };
    let running = app.focus_session.as_ref().is_some_and(|s| {
        s.active_task_id.as_deref() == Some(task.id.as_str()) && s.phase != "onBreak"
    });
    if running && let Some((_, clock, over)) = app.focus_status() {
        chips.push(
            div()
                .text_size(px(11.))
                .font_family(MONO_FONT)
                .text_color(if over { t.warning } else { t.accent })
                .flex_none()
                .child(format!("\u{25b6} {clock}"))
                .into_any_element(),
        );
    }
    if app.details.blocked.contains(&task.id) && task.status == "open" {
        chips.push(small("blocked".into(), t.warning));
    } else if later_chip && app.details.buried.contains(&task.id) && task.status == "open" {
        chips.push(small("later".into(), t.placeholder));
    }
    if let Some(meta) = app.meta(&task.id) {
        // "2/3" once begun, "×3" before; a daily counts today's ticks.
        if let Some(target) = meta.times_target {
            let done = app
                .today
                .daily_by_task
                .get(&task.id)
                .map_or(meta.times_done, |daily| daily.times_done);
            chips.push(if done > 0 {
                small(format!("{done}/{target}"), t.accent)
            } else {
                small(format!("\u{d7}{target}"), t.muted)
            });
        }
        if let Some(who) = &meta.waiting_on {
            chips.push(small(format!("⌛ {who}"), t.muted));
        }
        for tag in meta.tags.iter().take(3) {
            chips.push(small(format!("#{tag}"), t.accent));
        }
        if let Some(rule) = &meta.recurrence {
            chips.push(small(format!("↻ {rule}"), t.muted));
        }
        if meta.linked {
            chips.push(small("↗".into(), t.placeholder));
        }
        if let Some(priority) = meta.priority {
            let colour = match priority {
                1 => t.error,
                2 => t.warning,
                p if p < 0 => t.placeholder,
                _ => t.muted,
            };
            let label = if priority < 0 {
                format!("↓{}", -priority)
            } else {
                format!("P{priority}")
            };
            chips.push(small(label, colour));
        }
    }
    if let Some(daily) = app.today.daily_by_task.get(&task.id)
        && let Some(snap) = &daily.progress
    {
        chips.extend(daily_progress_chips(snap, t));
    }
    chips
}

/// Compact inline Build / Sustain + horizon progress chips for a daily row.
fn daily_progress_chips(
    snap: &takt_core::daily_progress::DailyProgressSnapshot,
    t: Tokens,
) -> Vec<AnyElement> {
    use crate::state::today::{format_metric_number, short_unit};
    use takt_core::daily_progress::DailyLens;

    let mono = |text: String, colour: Hsla| {
        div()
            .text_size(px(11.))
            .font_family(MONO_FONT)
            .text_color(colour)
            .flex_none()
            .child(text)
            .into_any_element()
    };

    let mut chips = Vec::new();
    match snap.lens {
        DailyLens::Build => {
            let unit = short_unit(snap.metric_unit.as_deref());
            let has_metric = snap.today.metric_done.is_some()
                || snap.latest_metric_value.is_some()
                || snap.today.metric_target.is_some()
                || snap.metric_goal.is_some();
            if has_metric {
                let done = snap.today.metric_done.unwrap_or(0.0);
                if let Some(target) = snap.today.metric_target {
                    let prefix = if snap.ready_to_bank { "✓ " } else { "" };
                    let label = format!(
                        "{prefix}+{}/{}{unit}",
                        format_metric_number(done),
                        format_metric_number(target)
                    );
                    let colour = if snap.ready_to_bank {
                        t.accent
                    } else if done > 0.0 {
                        t.text
                    } else {
                        t.muted
                    };
                    chips.push(mono(label, colour));
                } else if done > 0.0 {
                    chips.push(mono(
                        format!("+{}{unit}", format_metric_number(done)),
                        t.accent,
                    ));
                }
                if let Some(w_target) = snap.this_week.metric_target {
                    let w_done = snap.this_week.metric_done.unwrap_or(0.0);
                    chips.push(mono(
                        format!(
                            "W {}/{}{unit}",
                            format_metric_number(w_done),
                            format_metric_number(w_target)
                        ),
                        t.placeholder,
                    ));
                }
                if let (Some(val), Some(goal)) = (snap.latest_metric_value, snap.metric_goal) {
                    chips.push(mono(
                        format!(
                            "{}/{}{unit}",
                            format_metric_number(val),
                            format_metric_number(goal)
                        ),
                        t.muted,
                    ));
                } else if let Some(val) = snap.latest_metric_value {
                    chips.push(mono(
                        format!("{}{unit}", format_metric_number(val)),
                        t.placeholder,
                    ));
                }
            } else {
                // 7-day inline brick strip (oldest -> today): single pre-attentive
                // visual cue without repeating the same weekly count in text.
                let start = snap.recent_bricks.len().saturating_sub(7);
                let strip: String = snap.recent_bricks[start..]
                    .iter()
                    .map(|b| match b {
                        1 => '▪',
                        2 => '·',
                        _ => '▫',
                    })
                    .collect();
                chips.push(mono(strip, t.muted));
            }
        }
        DailyLens::Sustain => {
            let now_pct = (snap.signal_now * 100.0).round() as i64;
            let next_pct = (snap.signal_if_done * 100.0).round() as i64;
            let text = if next_pct > now_pct {
                format!("{now_pct}%→{next_pct}%")
            } else {
                format!("{now_pct}%")
            };
            let colour = if snap.signal_now < 0.50 || snap.days_since_last.is_some_and(|d| d >= 2) {
                t.warning
            } else if snap.signal_now >= 0.75 {
                t.accent
            } else {
                t.muted
            };
            chips.push(mono(text, colour));
            if let (Some(done), Some(target)) = (snap.block_done, snap.block_target) {
                chips.push(mono(format!("B {done}/{target}"), t.placeholder));
            } else {
                let start = snap.recent_bricks.len().saturating_sub(7);
                let strip: String = snap.recent_bricks[start..]
                    .iter()
                    .map(|b| match b {
                        1 => '▪',
                        2 => '·',
                        _ => '▫',
                    })
                    .collect();
                chips.push(mono(strip, t.muted));
            }
        }
    }
    chips
}

pub(super) fn task_chips(
    task: &TaskRow,
    counted: Option<(usize, usize)>,
    t: Tokens,
) -> Vec<AnyElement> {
    let mut chips: Vec<AnyElement> = due_chip(task, t).into_iter().collect();
    if let Some((done, total)) = counted.filter(|(_, total)| *total > 0) {
        chips.push(
            div()
                .flex_none()
                .text_size(px(11.))
                .text_color(t.placeholder)
                .font_family(MONO_FONT)
                .child(format!("{done}/{total}"))
                .into_any_element(),
        );
    }
    if !task.notes.trim().is_empty() {
        chips.push(
            div()
                .flex_none()
                .text_size(px(11.))
                .text_color(t.placeholder)
                .child("¶")
                .into_any_element(),
        );
    }
    chips
}

pub(super) fn due_chip(task: &TaskRow, t: Tokens) -> Option<AnyElement> {
    let due = task.due_at_ms?;
    let overdue = task.status == "open" && due < start_of_today_ms();
    Some(
        div()
            .flex_none()
            .text_size(px(11.))
            .text_color(if overdue { t.error } else { t.placeholder })
            .child(format_day(due))
            .into_any_element(),
    )
}

pub(super) fn start_of_today_ms() -> i64 {
    use chrono::{Local, TimeZone};
    let midnight = Local::now()
        .date_naive()
        .and_hms_opt(0, 0, 0)
        .unwrap_or_default();
    Local
        .from_local_datetime(&midnight)
        .earliest()
        .map_or(0, |time| time.timestamp_millis())
}

/// "Today", "Tomorrow", "Mon 3 Nov".
pub(super) fn format_day(ms: i64) -> String {
    use chrono::{Local, TimeZone};
    let Some(time) = Local.timestamp_millis_opt(ms).single() else {
        return String::new();
    };
    let today = Local::now().date_naive();
    let day = time.date_naive();
    match (day - today).num_days() {
        0 => "Today".into(),
        1 => "Tomorrow".into(),
        -1 => "Yesterday".into(),
        _ => day.format("%a %-d %b").to_string(),
    }
}

pub(super) fn reason_title(reason: &str) -> &'static str {
    match reason {
        "running" => "running",
        "planned" => "planned",
        "overdue" => "overdue",
        "dueToday" => "due today",
        "startsToday" => "starts today",
        "daily" => "daily",
        "dueSoon" => "due soon",
        "today" => "today",
        "importance" => "important",
        "priority" => "priority",
        "order" => "next in order",
        "condition" => "fits now",
        "started" => "started",
        "deadlineRisk" => "deadline at risk",
        _ => "",
    }
}

/// A task being dragged, and what is drawn under the pointer.
#[derive(Clone)]
pub(super) struct DraggedTask {
    pub id: String,
    pub title: String,
    pub tokens: Tokens,
}

impl gpui::Render for DraggedTask {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        let t = self.tokens;
        div()
            .px_2()
            .py_1()
            .max_w(px(320.))
            .truncate()
            .rounded(px(4.))
            .bg(t.surface)
            .border_1()
            .border_color(t.accent)
            .text_color(t.text)
            .font_family(UI_FONT)
            .text_size(px(13.))
            .child(self.title.clone())
    }
}

/// The drag a task row starts.
pub(super) fn drag_task(task: &TaskRow, t: Tokens) -> DraggedTask {
    DraggedTask {
        id: task.id.clone(),
        title: task.title.clone(),
        tokens: t,
    }
}

/// A tooltip: a word or two in a bordered box, as Zed draws them.
pub(super) struct Tip {
    text: SharedString,
    t: Tokens,
}

impl gpui::Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut gpui::Context<Self>) -> impl IntoElement {
        let t = self.t;
        div()
            .font_family(UI_FONT)
            .text_size(px(12.))
            .px_2()
            .py_1()
            .rounded(px(6.))
            .bg(t.surface)
            .border_1()
            .border_color(t.border)
            .text_color(t.text)
            .child(self.text.clone())
    }
}

/// What `.tooltip(…)` takes, saying `text`.
pub(super) fn tip(
    text: impl Into<SharedString>,
    t: Tokens,
) -> impl Fn(&mut Window, &mut GpuiApp) -> gpui::AnyView + 'static {
    let text = text.into();
    move |_, cx| {
        cx.new(|_| Tip {
            text: text.clone(),
            t,
        })
        .into()
    }
}

/// A key, small and dim, beside the control it works: the reference
/// marking the settings can hide.
pub(super) fn key_hint(keys: String, t: Tokens) -> AnyElement {
    // A fixed box with its letters centred in it, so a hint lines up the
    // same beside a button, at the end of a row or in a menu.
    div()
        .flex_none()
        .h(px(16.))
        .px(px(4.))
        .flex()
        .items_center()
        .justify_center()
        .rounded(px(4.))
        .border_1()
        .border_color(t.border_variant)
        .font_family(MONO_FONT)
        .text_size(px(10.))
        .line_height(px(14.))
        .text_color(t.placeholder)
        .child(keys)
        .into_any_element()
}

/// "How did it go?"'s ways out, as keys: each a button with its key, the
/// selected one lit, and under them what the selected one does.
pub(super) fn prompt_choices(
    prompt: &crate::state::focus_prompt::FocusPrompt,
    t: Tokens,
) -> gpui::Div {
    let selected = prompt.selected();
    div()
        .flex()
        .flex_col()
        .gap(px(6.))
        .child(
            div()
                .flex()
                .flex_wrap()
                .gap(px(6.))
                .children(prompt.choices().into_iter().map(|choice| {
                    let on = choice == selected;
                    div()
                        .h(px(26.))
                        .px(px(6.))
                        .flex()
                        .items_center()
                        .gap(px(6.))
                        .rounded(px(6.))
                        .border_1()
                        .border_color(if on { t.focus } else { t.border_variant })
                        .when(on, |d| d.bg(t.selected))
                        .text_size(px(12.))
                        .child(key_hint(choice.key().to_string(), t))
                        .child(choice.title(prompt))
                })),
        )
        .child(
            div()
                .text_size(px(11.))
                .text_color(t.muted)
                .child(selected.summary(prompt)),
        )
}

/// A spinning loader: something is under way. With reduced motion it
/// stands still, and the words beside it carry the meaning.
pub(super) fn spinner(id: &'static str, size: f32, colour: Hsla) -> AnyElement {
    let glyph = super::icons::icon("loader", size).text_color(colour);
    if crate::platform::reduce_motion() {
        return glyph.into_any_element();
    }
    use gpui::AnimationExt;
    glyph
        .with_animation(
            id,
            gpui::Animation::new(std::time::Duration::from_millis(900)).repeat(),
            |svg, delta| {
                svg.with_transformation(gpui::Transformation::rotate(gpui::percentage(delta)))
            },
        )
        .into_any_element()
}

#[cfg(test)]
mod field_tests {
    use super::*;
    use gpui::{TestAppContext, WindowAppearance};
    use takt_core::theme::model::CoreThemePlatform;

    const WIDTH: f32 = 240.;

    struct Box240(TextField);

    impl Render for Box240 {
        fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
            let theme = crate::state::library::Theme(Box::new(
                takt_core::theme::builtins::default_theme(CoreThemePlatform::Macos).clone(),
            ));
            let t = Tokens::of(&theme, WindowAppearance::Light, "light");
            div()
                .w(px(WIDTH))
                .flex()
                .child(editing_field::<Takt>(&self.0, "", t, None))
        }
    }

    /// Pasting into notes used to run off the side of the inspector.
    #[gpui::test]
    fn pasted_text_stays_inside_the_notes_box(cx: &mut TestAppContext) {
        let paste = format!(
            "short line\n{}\nhttps://example.com/{}?q={}",
            "a long sentence that has to wrap ".repeat(8),
            "segment/".repeat(12),
            "x".repeat(200),
        );
        let mut field = TextField::multiline("");
        field.insert(&paste);
        let (_, cx) = cx.add_window_view(|_, _| Box240(field.clone()));
        cx.run_until_parked();
        let mut drawn = 0;
        for from in 0..paste.len() {
            let selector: &'static str = Box::leak(format!("field-piece-{from}").into_boxed_str());
            if let Some(bounds) = cx.debug_bounds(selector) {
                drawn += 1;
                assert!(
                    bounds.left() >= px(0.) && bounds.right() <= px(WIDTH),
                    "the piece at byte {from} is drawn outside the box: {bounds:?}"
                );
            }
        }
        assert!(drawn > 40, "only {drawn} pieces were drawn");
    }

    #[test]
    fn a_line_wraps_before_words_and_inside_very_long_ones() {
        assert_eq!(wrap_cuts("one two  three"), vec![4, 9]);
        assert_eq!(wrap_cuts("internationalisation"), Vec::<usize>::new());
        for line in [
            "https://example.com/a/very/long/path?with=a&query=string",
            "éééééééééééééééééééééééééééééééééééééééé",
            "see abcdefghijklmnopqrstuvwxyzabcdefghij now",
        ] {
            let mut ends = wrap_cuts(line);
            ends.push(line.len());
            let mut from = 0;
            for to in ends {
                // Slicing panics off a character boundary.
                let piece = &line[from..to];
                assert!(piece.trim_end().chars().count() <= LONG_WORD, "{piece:?}");
                from = to;
            }
        }
    }
}
