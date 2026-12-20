use super::*;
use std::fmt::Display;
use std::sync::LazyLock;

#[derive(Clone, Copy)]
pub(super) struct Palette {
    pub control: Hsla,
    pub control_hover: Hsla,
    pub well: Hsla,
    pub tile: Hsla,
    pub bg: Hsla,
    pub surface: Hsla,
    pub surface2: Hsla,
    pub edge: Hsla,
    pub strong: Hsla,
    pub ink: Hsla,
    pub muted: Hsla,
    pub faint: Hsla,
    pub hover: Hsla,
    pub press: Hsla,
    pub sunken: Hsla,
    pub open: Hsla,
    pub closed: Hsla,
    pub wait: Hsla,
    pub fault: Hsla,
    pub accent: Hsla,
    pub on_accent: Hsla,
    pub open_soft: Hsla,
    pub closed_soft: Hsla,
    pub wait_soft: Hsla,
    pub fault_soft: Hsla,
}
impl Palette {
    pub fn new(dark: bool) -> Self {
        let c = |l, d| Hsla::from(rgb(if dark { d } else { l }));
        let a = |l, d| Hsla::from(rgba(if dark { d } else { l }));
        Self {
            control: a(0x0000000f, 0xffffff14),
            control_hover: a(0x0000001a, 0xffffff21),
            well: c(0xefefef, 0x1c1c1c),
            tile: c(0xfcfcfc, 0x252525),
            bg: c(0xf7f7f7, 0x202020),
            surface: c(0xffffff, 0x2c2c2c),
            surface2: c(0xffffff, 0x363636),
            edge: c(0xe2e2e2, 0x353535),
            strong: c(0xc9c9c9, 0x4a4a4a),
            ink: c(0x1b1b1b, 0xffffff),
            muted: c(0x5f5f5f, 0xc0c0c0),
            faint: c(0x8a8a8a, 0x8f8f8f),
            hover: a(0x0000000c, 0xffffff0f),
            press: a(0x00000014, 0xffffff1a),
            sunken: a(0x0000000a, 0x00000040),
            open: c(0x0f7b0f, 0x6ccb5f),
            closed: c(0x9d5d00, 0xf2c94c),
            wait: c(0xa86d15, 0xdcbf5e),
            fault: c(0xc42b1c, 0xff99a4),
            accent: c(0x005fb8, 0x60cdff),
            on_accent: c(0xffffff, 0),
            open_soft: c(0xdff6dd, 0x2a3a27),
            closed_soft: c(0xfff4ce, 0x3d3517),
            wait_soft: c(0xfff4ce, 0x3a3320),
            fault_soft: c(0xfde7e9, 0x442726),
        }
    }
}

pub(super) fn row() -> Div {
    div().flex().flex_row().items_center()
}
pub(super) fn col() -> Div {
    div().flex().flex_col()
}
pub(super) use crate::flags::flag;
static ICONS: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/icons.json"))).unwrap()
});
pub(super) fn icon(name: &str, size: f32, color: Hsla) -> Div {
    let (side, path) = match name {
        "expand" => (24, "M6 9l6 6 6-6"),
        "minimize" => (50, "M8 22.5h34v5H8z"),
        "maximize" => (50, "M9 9h32v32H9zM14 14h22v22H14z"),
        "restore" => (50, "M8 17h25v25H8zM13 22h15v15H13zM17 8h25v25h-5V13H17z"),
        "cross" => (
            50,
            "M8 11L11 8L25 22L39 8L42 11L28 25L42 39L39 42L25 28L11 42L8 39L22 25Z",
        ),
        "gear" => (50, ICONS["gear"].as_str().unwrap()),
        "mark" => (100, ICONS["mark"].as_str().unwrap()),
        _ => (
            24,
            ICONS[name]
                .as_str()
                .unwrap_or_else(|| ICONS["help"].as_str().unwrap()),
        ),
    };
    let style = if side != 24 || name == "star" {
        r#"fill="black" fill-rule="evenodd""#
    } else {
        r#"stroke="black" stroke-width="1.75" stroke-linecap="round" stroke-linejoin="round" fill="none""#
    };
    let data = format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="{side}" height="{side}" viewBox="0 0 {side} {side}"><path {style} d="{path}"/></svg>"#
    );
    div()
        .size(px(size))
        .flex_none()
        .child(svg().data(data.as_bytes()).text_color(color).size_full())
}
struct Tip(SharedString);
impl Render for Tip {
    fn render(&mut self, _: &mut Window, _: &mut Context<Self>) -> impl IntoElement {
        div()
            .max_w(px(360.))
            .bg(rgb(0x303030))
            .text_color(white())
            .text_size(px(12.))
            .line_height(px(16.))
            .rounded(px(4.))
            .px(px(9.))
            .py(px(6.))
            .shadow_md()
            .child(self.0.clone())
    }
}
pub(super) fn tip(label: impl Into<SharedString>) -> impl Fn(&mut Window, &mut App) -> AnyView {
    let label = label.into();
    move |_, cx| cx.new(|_| Tip(label.clone())).into()
}

static TEXT: LazyLock<Value> = LazyLock::new(|| {
    serde_json::from_str(include_str!(concat!(env!("OUT_DIR"), "/translations.json"))).unwrap()
});
pub(super) fn translate(lang: Lang, key: &str, args: &[&dyn Display]) -> String {
    let parts = &TEXT[match lang {
        Lang::Ru => "RU",
        Lang::En => "EN",
        Lang::Fa => "FA",
        Lang::Zh => "ZH",
        Lang::Tr => "TR",
        Lang::Id => "ID",
    }][key];
    let num = |idx: usize| {
        args.get(idx)
            .and_then(|v| v.to_string().parse::<usize>().ok())
            .unwrap_or_default()
    };
    let short = key == "histSpan" && num(0) >= 90
        || matches!(key, "connsNote" | "connsFound") && num(0) >= num(1);
    let mut template = parts[usize::from(short)].as_str().unwrap_or(key).to_owned();
    if key == "imported" {
        for i in 1..=2 {
            if num(i) > 0 {
                template.push_str(parts[i].as_str().unwrap_or(""));
            }
        }
    }
    // Avoid interpreting braces in a profile name or a pasted URL as tokens.
    let mut result = String::new();
    for (i, piece) in template.split('{').enumerate() {
        if i == 0 {
            result.push_str(piece);
            continue;
        }
        if let Some((n, tail)) = piece.split_once('}')
            && let Some(arg) = n.parse::<usize>().ok().and_then(|n| args.get(n))
        {
            if key == "histSpan" && lang == Lang::Fa {
                result.extend(arg.to_string().chars().map(|ch| {
                    ch.to_digit(10)
                        .and_then(|d| char::from_u32(0x6f0 + d))
                        .unwrap_or(ch)
                }))
            } else {
                result.push_str(&arg.to_string());
            }
            result.push_str(tail);
        } else {
            result.push('{');
            result.push_str(piece)
        }
    }
    result
}
impl Shell {
    pub(super) fn t(&self, key: &str) -> String {
        self.tr(key, &[])
    }
    pub(super) fn tr(&self, key: &str, args: &[&dyn Display]) -> String {
        translate(
            self.status.as_ref().map(|s| s.lang).unwrap_or_default(),
            key,
            args,
        )
    }
    pub(super) fn btn(
        &self,
        id: impl Into<SharedString>,
        label: impl Into<SharedString>,
        primary: bool,
    ) -> Stateful<Div> {
        let p = self.p;
        let label = label.into();
        row()
            .id(id.into())
            .tab_index(0)
            .focus_visible(move |s| s.border_1().border_color(p.ink))
            .flex_none()
            .h(px(32.))
            .gap(px(6.))
            .justify_center()
            .text_size(px(13.))
            .line_height(px(18.))
            .whitespace_nowrap()
            .px(px(12.))
            .rounded(px(4.))
            .cursor_pointer()
            .when(primary, |d| {
                d.bg(p.accent)
                    .text_color(p.on_accent)
                    .hover(|s| s.opacity(0.9))
            })
            .when(!primary, |d| d.bg(p.control))
            .active(|s| s.opacity(0.75))
            .when(!label.is_empty(), |d| d.child(label))
    }
    pub(super) fn ib(
        &self,
        id: impl Into<SharedString>,
        name: &str,
        label: impl Into<SharedString>,
    ) -> Stateful<Div> {
        let p = self.p;
        row()
            .id(id.into())
            .tab_index(0)
            .focus_visible(move |s| s.border_1().border_color(p.accent))
            .size(px(32.))
            .flex_none()
            .justify_center()
            .rounded(px(4.))
            .cursor_pointer()
            .hover(move |s| s.bg(p.hover))
            .active(move |s| s.bg(p.press))
            .tooltip(tip(label.into()))
            .child(icon(name, 16., p.ink))
    }
    pub(super) fn panel(&self, title: impl Into<SharedString>, tools: impl IntoElement) -> Div {
        self.panel_note(title, "", tools)
    }
    pub(super) fn panel_note(
        &self,
        title: impl Into<SharedString>,
        note: impl Into<SharedString>,
        tools: impl IntoElement,
    ) -> Div {
        row()
            .flex_none()
            .h(px(40.))
            .pl(px(16.))
            .pr(px(8.))
            .gap(px(8.))
            .border_b_1()
            .border_color(self.p.edge)
            .child(
                div()
                    .flex_none()
                    .font_weight(FontWeight::SEMIBOLD)
                    .child(title.into()),
            )
            .child(
                div()
                    .flex_1()
                    .min_w_0()
                    .truncate()
                    .text_size(px(12.))
                    .text_color(self.p.muted)
                    .child(note.into()),
            )
            .child(tools)
    }
    pub(super) fn check(&self, on: bool) -> Div {
        row()
            .size(px(16.))
            .flex_none()
            .justify_center()
            .rounded(px(3.))
            .border_1()
            .border_color(if on { self.p.accent } else { self.p.faint })
            .when(on, |d| {
                d.bg(self.p.accent)
                    .child(icon("check", 13., self.p.on_accent))
            })
    }
    pub(super) fn dialog(
        &self,
        title: impl Into<SharedString>,
        width: f32,
        body: impl IntoElement,
        footer: impl IntoElement,
        cx: &mut Context<Self>,
        cancel: impl Fn(&mut Shell, &mut Window, &mut Context<Shell>) + 'static,
    ) -> AnyElement {
        let cancel = std::rc::Rc::new(cancel);
        let x = cancel.clone();
        let p = self.p;
        row()
            .id("modal-overlay")
            .absolute()
            .inset_0()
            .size_full()
            .justify_center()
            .bg(rgba(0x0000004d))
            .occlude()
            .on_click(cx.listener(move |s, _, w, cx| cancel(s, w, cx)))
            .child(
                col()
                    .id("modal")
                    .occlude()
                    .on_click(|_, _, cx| cx.stop_propagation())
                    .w(px(width.min(self.width - 32.)))
                    .max_h(px(self.height - 32.))
                    .rounded(px(8.))
                    .border_1()
                    .border_color(p.edge)
                    .bg(p.surface)
                    .shadow_lg()
                    .overflow_hidden()
                    .child(
                        row()
                            .flex_none()
                            .justify_between()
                            .pl(px(20.))
                            .pr(px(10.))
                            .py(px(10.))
                            .gap(px(6.))
                            .child(
                                div()
                                    .min_w_0()
                                    .text_size(px(20.))
                                    .line_height(px(26.))
                                    .font_weight(FontWeight::SEMIBOLD)
                                    .child(title.into()),
                            )
                            .child(
                                self.ib("modal-close", "close", self.t("closeWindow"))
                                    .on_click(cx.listener(move |s, _, w, cx| x(s, w, cx))),
                            ),
                    )
                    .child(
                        div()
                            .id("modal-body")
                            .min_h_0()
                            .overflow_y_scroll()
                            .px(px(20.))
                            .pb(px(16.))
                            .child(body),
                    )
                    .child(
                        div()
                            .flex_none()
                            .bg(p.bg)
                            .border_t_1()
                            .border_color(p.edge)
                            .p(px(16.))
                            .child(footer),
                    ),
            )
            .into_any_element()
    }
}
