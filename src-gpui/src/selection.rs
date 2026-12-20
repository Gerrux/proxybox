//! Mouse selection for wrapped labels. GPUI lays out the text, including
//! clamping, so hit testing and the selection use the same byte offsets.
use super::*;

pub(super) struct Selection {
    id: ElementId,
    value: SharedString,
    focus: FocusHandle,
    anchor: usize,
    head: usize,
}

impl Selection {
    fn range(&self) -> std::ops::Range<usize> {
        self.anchor.min(self.head)..self.anchor.max(self.head)
    }
}

fn hit(layout: &TextLayout, text: &str, position: Point<Pixels>) -> usize {
    let index = layout
        .index_for_position(position)
        .unwrap_or_else(|index| index);
    text.floor_char_boundary(index.min(text.len()))
}

impl Shell {
    pub(super) fn clear_blurred_selection(&mut self, win: &Window) {
        if self
            .selection
            .as_ref()
            .is_some_and(|s| !s.focus.is_focused(win))
        {
            self.selection = None;
        }
    }

    pub(super) fn has_selection(&self, id: &ElementId) -> bool {
        self.selection
            .as_ref()
            .is_some_and(|s| s.id == *id && !s.range().is_empty())
    }

    #[cfg(debug_assertions)]
    pub(super) fn demo_selection(&self) -> bool {
        self.selection
            .as_ref()
            .is_some_and(|s| !s.range().is_empty())
    }

    pub(super) fn selectable_block(
        &self,
        id: impl Into<ElementId>,
        value: impl Into<SharedString>,
        tab_focus: Option<FocusHandle>,
        cx: &mut Context<Self>,
    ) -> Stateful<Div> {
        let id = id.into();
        let value = value.into();
        let active = self
            .selection
            .as_ref()
            .filter(|s| s.id == id && s.value == value);
        let focus = tab_focus
            .or_else(|| active.map(|s| s.focus.clone()))
            .unwrap_or_else(|| cx.focus_handle().tab_stop(false));
        let highlight = active
            .map(Selection::range)
            .filter(|r| !r.is_empty())
            .map(|range| {
                (
                    range,
                    HighlightStyle {
                        background_color: Some(self.p.accent.opacity(0.3)),
                        ..Default::default()
                    },
                )
            });
        let styled = StyledText::new(value.clone()).with_highlights(highlight);
        let layout = styled.layout().clone();
        let start_layout = layout.clone();
        let start_id = id.clone();
        let current = value.clone();
        let move_id = id.clone();
        div()
            .id(id.clone())
            .child(styled)
            .track_focus(&focus)
            .cursor(CursorStyle::IBeam)
            .on_mouse_down(
                MouseButton::Left,
                cx.listener(move |me, e: &MouseDownEvent, win, cx| {
                    focus.focus(win, cx);
                    let at = hit(&start_layout, &value, e.position);
                    let range = match e.click_count {
                        1 => at..at,
                        2 => input::word_at(&value, at),
                        _ => 0..value.len(),
                    };
                    me.selection = Some(Selection {
                        id: start_id.clone(),
                        value: value.clone(),
                        focus: focus.clone(),
                        anchor: range.start,
                        head: range.end,
                    });
                    cx.notify();
                }),
            )
            .on_mouse_move(cx.listener(move |me, e: &MouseMoveEvent, win, cx| {
                if e.dragging()
                    && let Some(s) = &mut me.selection
                    && s.id == move_id
                    && s.focus.is_focused(win)
                {
                    s.head = hit(&layout, &s.value, e.position);
                    cx.notify();
                }
            }))
            .on_key_down(cx.listener(move |me, e: &KeyDownEvent, _, cx| {
                let k = &e.keystroke;
                if (k.modifiers.control || k.modifiers.platform)
                    && matches!(k.key.as_str(), "c" | "с")
                    && let Some(s) = &me.selection
                    && s.id == id
                    && s.value == current
                    && !s.range().is_empty()
                {
                    if !me.demo {
                        cx.write_to_clipboard(ClipboardItem::new_string(
                            s.value[s.range()].to_owned(),
                        ));
                    }
                    cx.stop_propagation();
                }
            }))
    }
}
