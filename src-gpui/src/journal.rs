//! Service log, newest first. The clipboard lists events chronologically.
use super::*;
use chrono::{DateTime, Datelike, Local, NaiveDate, TimeZone};

type LogKey = (u64, String);

#[derive(Default)]
pub(super) struct State {
    copied: Option<(&'static str, Instant)>,
    only_bad: bool,
    expanded: std::collections::HashSet<LogKey>,
    focus: std::collections::HashMap<LogKey, FocusHandle>,
    scroll: ScrollHandle,
}

impl State {
    #[cfg(debug_assertions)]
    pub(super) fn trace(&self, selected: bool) -> serde_json::Value {
        serde_json::json!({
            "only_bad":self.only_bad,
            "expanded":self.expanded.len(),
            "selected":selected,
            "copied":self.copied.is_some()
        })
    }
}

fn timestamp(at: u64) -> DateTime<Local> {
    Local
        .timestamp_opt(at as i64, 0)
        .single()
        .unwrap_or_else(|| DateTime::UNIX_EPOCH.into())
}

pub(super) fn short_date(lang: Lang, day: NaiveDate) -> String {
    day.format(match lang {
        Lang::Ru | Lang::Tr => "%d.%m.%Y",
        Lang::Zh | Lang::Fa => "%Y/%-m/%-d",
        Lang::En => "%-m/%-d/%Y",
        Lang::Id => "%-d/%-m/%Y",
    })
    .to_string()
}

fn date_label(lang: Lang, day: NaiveDate, today: NaiveDate, yesterday: String) -> Option<String> {
    match (today - day).num_days() {
        ..=0 => return None,
        1 => return Some(yesterday),
        _ => {}
    }
    let months = match lang {
        Lang::Ru => {
            "января февраля марта апреля мая июня июля августа сентября октября ноября декабря"
        }
        Lang::En => {
            "January February March April May June July August September October November December"
        }
        Lang::Tr => "Ocak Şubat Mart Nisan Mayıs Haziran Temmuz Ağustos Eylül Ekim Kasım Aralık",
        Lang::Id => {
            "Januari Februari Maret April Mei Juni Juli Agustus September Oktober November Desember"
        }
        Lang::Fa => "ژانویه فوریه مارس آوریل مه ژوئن ژوئیه اوت سپتامبر اکتبر نوامبر دسامبر",
        Lang::Zh => {
            return Some(
                day.format(if day.year() == today.year() {
                    "%-m月%-d日"
                } else {
                    "%Y年%-m月%-d日"
                })
                .to_string(),
            );
        }
    };
    let month = months
        .split_whitespace()
        .nth(day.month0() as usize)
        .unwrap();
    let mut label = if lang == Lang::En {
        format!("{month} {}", day.day())
    } else {
        format!("{} {month}", day.day())
    };
    if day.year() != today.year() {
        if lang == Lang::En {
            label.push(',');
        }
        label.push_str(&format!(" {}", day.year()));
    }
    Some(label)
}

impl Shell {
    pub(super) fn copy_log_button(
        &self,
        id: &'static str,
        text: String,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let copied = self.journal.copied.is_some_and(|(key, _)| key == id);
        self.btn(id, self.t(if copied { "copied" } else { "copyLog" }), false)
            .bg(transparent_black())
            .border_0()
            .on_click(cx.listener(move |me, _, _, cx| {
                if !me.demo {
                    cx.write_to_clipboard(ClipboardItem::new_string(text.clone()));
                }
                let mark = Some((id, Instant::now()));
                me.journal.copied = mark;
                cx.notify();
                cx.spawn(async move |me, cx| {
                    cx.background_executor().timer(Duration::from_secs(2)).await;
                    let _ = me.update(cx, |me, cx| {
                        if me.journal.copied == mark {
                            me.journal.copied = None;
                            cx.notify();
                        }
                    });
                })
                .detach();
            }))
    }

    fn logged_ago(&self, sec: i64) -> String {
        let when = match sec {
            ..90 => self.t("agoNow"),
            90..3600 => self.tr("agoMin", &[&((sec + 30) / 60)]),
            3600..86400 => self.tr("agoHour", &[&((sec + 1800) / 3600)]),
            _ => self.tr("agoDay", &[&((sec + 43200) / 86400)]),
        };
        self.tr("logged", &[&when])
    }

    fn journal_toggle(&mut self, key: &(u64, String), cx: &mut Context<Self>) {
        if !self.journal.expanded.remove(key) {
            self.journal.expanded.insert(key.clone());
        }
        cx.notify();
    }

    fn journal_day_label(&self, label: String) -> Div {
        row()
            .gap(px(8.))
            .h(px(28.))
            .px(px(16.))
            .flex_shrink_0()
            .bg(self.p.bg)
            .text_size(px(12.))
            .text_color(self.p.muted)
            .font_weight(FontWeight::SEMIBOLD)
            .child(label)
            .child(div().h(px(1.)).bg(self.p.edge).flex_1())
    }

    pub(super) fn journal(&mut self, _win: &mut Window, cx: &mut Context<Self>) -> Div {
        let p = self.p;
        let lang = self.status.as_ref().map(|s| s.lang).unwrap_or_default();
        let rtl = lang == Lang::Fa;
        let lines = self
            .status
            .as_ref()
            .map(|s| s.log.as_slice())
            .unwrap_or_default();
        let keys = lines
            .iter()
            .filter(|line| line.bad)
            .map(|line| (line.at, line.text.clone()))
            .collect::<std::collections::HashSet<_>>();
        self.journal.focus.retain(|key, _| keys.contains(key));
        self.journal.expanded.retain(|key| keys.contains(key));
        for key in keys {
            self.journal
                .focus
                .entry(key)
                .or_insert_with(|| cx.focus_handle().tab_index(0).tab_stop(true));
        }
        let has_bad = lines.iter().any(|line| line.bad);
        let only_bad = has_bad && self.journal.only_bad;
        let shown = lines
            .iter()
            .enumerate()
            .filter(|(_, l)| !only_bad || l.bad)
            .collect::<Vec<_>>();
        let now = Local::now();
        let mut tools = row().gap(px(8.));
        if has_bad {
            let tabs = [(false, "journalAll"), (true, "journalBad")];
            tools = tools.child(
                row()
                    .gap(px(2.))
                    .p(px(2.))
                    .rounded(px(5.))
                    .children(tabs.map(|(bad, label)| {
                        self.btn(label, self.t(label), false)
                            .h(px(24.))
                            .px(px(10.))
                            .border_0()
                            .bg(if self.journal.only_bad == bad {
                                p.control_hover
                            } else {
                                transparent_black()
                            })
                            .on_click(cx.listener(move |me, _, _, cx| {
                                me.journal.only_bad = bad;
                                me.journal.scroll.set_offset(Point::default());
                                cx.notify();
                            }))
                    })),
            );
        }
        let mut scroll = col()
            .id("journal-scroll")
            .flex_1()
            .min_h_0()
            .overflow_y_scroll()
            .track_scroll(&self.journal.scroll)
            .pb(px(12.))
            .text_size(px(14.))
            .line_height(px(18.))
            .text_color(p.muted)
            .on_scroll(cx.listener(|_, _, win, _| win.refresh()));
        let mut sticky = None;
        if shown.is_empty() {
            scroll = scroll.child(
                div()
                    .px(px(16.))
                    .py(px(24.))
                    .text_center()
                    .child(self.t("emptyJournal")),
            );
        } else {
            let text = shown
                .iter()
                .rev()
                .map(|(_, l)| {
                    let t = timestamp(l.at);
                    format!(
                        "{} {}  {}",
                        short_date(lang, t.date_naive()),
                        t.format("%T"),
                        l.text
                    )
                })
                .collect::<Vec<_>>()
                .join("\n");
            tools = tools.child(self.copy_log_button("copy-journal", text, cx));
        }
        let mut current_day = None;
        let mut current_clock = String::new();
        let mut row_idx = 0;
        let mut running_day = None;
        let scroll_offset = self.journal.scroll.offset().y;
        let viewport_top = self.journal.scroll.bounds().top();
        for (i, line) in shown {
            let at = timestamp(line.at);
            let day = at.date_naive();
            let clock = at.format("%H:%M").to_string();
            let new_day = current_day != Some(day);
            let same_time = !new_day && current_clock == clock;
            current_day = Some(day);
            current_clock.clone_from(&clock);
            if new_day
                && line.at > 0
                && let Some(label) = date_label(lang, day, now.date_naive(), self.t("yesterday"))
            {
                if let Some(bounds) = self.journal.scroll.bounds_for_item(row_idx) {
                    let top = bounds.top() + scroll_offset - viewport_top;
                    if top < px(0.) {
                        running_day = Some(label.clone());
                        sticky = Some((label.clone(), px(0.)));
                    } else if top < px(28.)
                        && let Some(prior) = running_day.as_ref()
                    {
                        sticky = Some((prior.clone(), top - px(28.)));
                    }
                }
                scroll = scroll.child(self.journal_day_label(label));
                row_idx += 1;
            }
            let color = if line.bad {
                p.fault
            } else if i == 0 {
                p.ink
            } else {
                p.muted
            };
            let key = (line.at, line.text.clone());
            let expanded = self.journal.expanded.contains(&key);
            let id = ElementId::from(("journal-text", i));
            let text = self
                .selectable_block(
                    id.clone(),
                    line.text.clone(),
                    self.journal.focus.get(&key).cloned(),
                    cx,
                )
                .flex_1()
                .min_w_0()
                .py(px(4.))
                .line_height(px(18.))
                .text_color(color)
                .border_color(p.edge)
                .when(rtl, |d| d.pr(px(12.)).border_r_1().text_right())
                .when(!rtl, |d| d.pl(px(12.)).border_l_1())
                .when(line.bad && !expanded, |d| {
                    d.line_clamp(2).max_h(px(44.)).overflow_hidden()
                })
                .when(line.bad, |text| {
                    text.tooltip(tip(self.t("journalMore")))
                        .focus_visible(|d| d.bg(p.hover))
                        .on_click(cx.listener(move |me, event: &ClickEvent, _, cx| {
                            // GPUI also dispatches this click for Enter and Space.
                            if matches!(event, ClickEvent::Keyboard(_)) || !me.has_selection(&id) {
                                me.journal_toggle(&key, cx);
                            }
                        }))
                });

            scroll = scroll.child(
                row()
                    .id(("journal-line", i))
                    .relative()
                    .items_start()
                    .px(px(16.))
                    .flex_shrink_0()
                    .when(rtl, |d| d.flex_row_reverse())
                    .when(!line.bad && line.at > 0, |d| {
                        d.tooltip(tip(self.logged_ago(now.timestamp() - at.timestamp())))
                    })
                    .child(
                        div()
                            .w(px(48.))
                            .flex_shrink_0()
                            .py(px(4.))
                            .text_size(px(12.))
                            .line_height(px(16.))
                            .when(rtl, |d| d.pl(px(10.)))
                            .when(!rtl, |d| d.pr(px(10.)).text_right())
                            .when(same_time, |d| d.opacity(0.4))
                            .child(if same_time { "·".to_string() } else { clock }),
                    )
                    .child(text)
                    .when(i == 0, |d| {
                        d.child(
                            div()
                                .absolute()
                                .top(px(11.))
                                .size(px(7.))
                                .bg(p.accent)
                                .rounded_full()
                                .when(rtl, |d| d.right(px(61.)))
                                .when(!rtl, |d| d.left(px(61.))),
                        )
                    }),
            );
            row_idx += 1;
        }
        col()
            .flex_1()
            .min_w_0()
            .min_h_0()
            .overflow_hidden()
            .child(self.panel(self.t("journal"), tools))
            .child(
                col()
                    .relative()
                    .flex_1()
                    .min_h_0()
                    .overflow_hidden()
                    .child(scroll)
                    .when_some(sticky, |d, (label, top)| {
                        d.child(
                            self.journal_day_label(label)
                                .absolute()
                                .top(top)
                                .left_0()
                                .right_0(),
                        )
                    }),
            )
    }
}

#[cfg(test)]
mod tests {
    use super::{Lang, NaiveDate, date_label};
    #[test]
    fn year_rollover_does_not_break_yesterday() {
        let day = NaiveDate::from_ymd_opt(2026, 1, 1).unwrap();
        let label = |date| date_label(Lang::Ru, date, day, "вчера".into());
        assert_eq!(label(day), None);
        assert_eq!(label(day.pred_opt().unwrap()).as_deref(), Some("вчера"));
        assert_eq!(
            label(NaiveDate::from_ymd_opt(2025, 12, 30).unwrap()).as_deref(),
            Some("30 декабря 2025")
        );
    }
}
