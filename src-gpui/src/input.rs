//! Editing and UTF-16 IME handling adapted from Zed Industries' GPUI 0.3.0
//! examples/input.rs (Apache-2.0, see LICENSE-GPUI). Custom wrapped layout,
//! selection painting, horizontal and vertical caret tracking for ProxyBox.
use super::*;
use std::ops::Range;
use unicode_segmentation::UnicodeSegmentation;

actions!(
    text_input,
    [
        Backspace,
        Delete,
        Left,
        Right,
        SelectLeft,
        SelectRight,
        SelectAll,
        Home,
        End,
        ShowCharacterPalette,
        Paste,
        Cut,
        Copy,
        NewLine,
        UndoEdit,
        RedoEdit,
    ]
);

#[derive(Clone, Debug, PartialEq)]
struct Edit {
    content: SharedString,
    selection: Range<usize>,
    reversed: bool,
}

#[derive(Default)]
struct History {
    undo: Vec<Edit>,
    redo: Vec<Edit>,
}

impl History {
    fn push(stack: &mut Vec<Edit>, edit: Edit) {
        // Bound both the number of edits and the memory held by pasted configs.
        if stack.len() >= 80 {
            stack.remove(0);
        }
        let mut bytes = edit.content.len();
        let keep = stack
            .iter()
            .rev()
            .take_while(|old| {
                bytes += old.content.len();
                bytes <= 1024 * 1024
            })
            .count();
        stack.drain(..stack.len() - keep);
        stack.push(edit);
    }

    fn record(&mut self, edit: Edit) {
        self.redo.clear();
        Self::push(&mut self.undo, edit);
    }

    fn step(&mut self, current: Edit, redo: bool) -> Option<Edit> {
        let (source, destination) = if redo {
            (&mut self.redo, &mut self.undo)
        } else {
            (&mut self.undo, &mut self.redo)
        };
        let next = source.pop()?;
        Self::push(destination, current);
        Some(next)
    }
}

pub(super) fn word_at(text: &str, offset: usize) -> Range<usize> {
    text.split_word_bound_indices()
        .find(|(start, word)| offset < start + word.len() || start + word.len() == text.len())
        .map_or(0..0, |(start, word)| start..start + word.len())
}

pub(super) struct TextInput {
    history: History,
    focus_handle: FocusHandle,
    content: SharedString,
    placeholder: SharedString,
    selected_range: Range<usize>,
    selection_reversed: bool,
    marked_range: Option<Range<usize>>,
    lines: Vec<WrappedLine>,
    scroll: Point<Pixels>,
    multiline: bool,
    flush: bool,
    read_only: Option<Hsla>,
    palette: Palette,
    last_bounds: Option<Bounds<Pixels>>,
    is_selecting: bool,
}

impl TextInput {
    fn snapshot(&self) -> Edit {
        Edit {
            content: self.content.clone(),
            selection: self.selected_range.clone(),
            reversed: self.selection_reversed,
        }
    }
    fn restore(&mut self, redo: bool, window: &mut Window, cx: &mut Context<Self>) {
        if self.read_only.is_some() || self.marked_range.is_some() {
            return;
        }
        let current = self.snapshot();
        if let Some(edit) = self.history.step(current, redo) {
            self.content = edit.content;
            self.selected_range = edit.selection;
            self.selection_reversed = edit.reversed;
            window.notify_text_input_changed(&self.focus_handle);
            window.notify_text_selection_changed(&self.focus_handle);
            cx.notify();
        }
    }
    fn navigate(&mut self, e: &KeyDownEvent, win: &mut Window, cx: &mut Context<Self>) {
        if self.marked_range.is_some() {
            return;
        }
        let input = &e.keystroke;
        let mods = &input.modifiers;
        let ctrl = mods.control || mods.platform;
        let cursor = self.cursor_offset();
        let next = match input.key.as_str() {
            "up" | "down" if self.multiline && !ctrl => {
                let mut pos = self.caret(cursor);
                pos.y += self.line_height() * if input.key == "up" { -0.5 } else { 1.5 };
                let Some(bounds) = self.last_bounds else {
                    return;
                };
                self.index_for_mouse_position(bounds.origin + pos - self.scroll)
            }
            "left" if ctrl => self.content[..cursor]
                .unicode_word_indices()
                .next_back()
                .map_or(0, |(i, _)| i),
            "right" if ctrl => self
                .content
                .unicode_word_indices()
                .find(|(i, _)| *i > cursor)
                .map_or(self.content.len(), |(i, _)| i),
            "home" if mods.shift || ctrl => {
                if ctrl {
                    0
                } else {
                    self.line_start()
                }
            }
            "end" if mods.shift || ctrl => {
                if ctrl {
                    self.content.len()
                } else {
                    self.line_end()
                }
            }
            _ => return,
        };
        if mods.shift {
            self.select_to(next, win, cx)
        } else {
            self.move_to(next, win, cx)
        }
        cx.stop_propagation();
        win.prevent_default();
    }

    fn line_start(&self) -> usize {
        self.content[..self.cursor_offset()]
            .rfind('\n')
            .map_or(0, |i| i + 1)
    }
    fn line_end(&self) -> usize {
        let at = self.cursor_offset();
        self.content[at..]
            .find('\n')
            .map_or(self.content.len(), |i| at + i)
    }
    fn left(&mut self, _: &Left, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.previous_boundary(self.cursor_offset()), window, cx);
        } else {
            self.move_to(self.selected_range.start, window, cx)
        }
    }

    fn right(&mut self, _: &Right, window: &mut Window, cx: &mut Context<Self>) {
        if self.selected_range.is_empty() {
            self.move_to(self.next_boundary(self.selected_range.end), window, cx);
        } else {
            self.move_to(self.selected_range.end, window, cx)
        }
    }

    fn select_left(&mut self, _: &SelectLeft, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.previous_boundary(self.cursor_offset()), window, cx);
    }

    fn select_right(&mut self, _: &SelectRight, window: &mut Window, cx: &mut Context<Self>) {
        self.select_to(self.next_boundary(self.cursor_offset()), window, cx);
    }

    fn select_all(&mut self, _: &SelectAll, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(0, window, cx);
        self.select_to(self.content.len(), window, cx)
    }

    fn home(&mut self, _: &Home, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.line_start(), window, cx);
    }

    fn end(&mut self, _: &End, window: &mut Window, cx: &mut Context<Self>) {
        self.move_to(self.line_end(), window, cx);
    }

    fn backspace(&mut self, _: &Backspace, window: &mut Window, cx: &mut Context<Self>) {
        if self.read_only.is_some() {
            return;
        }

        if self.selected_range.is_empty() {
            let prev = self.previous_boundary(self.cursor_offset());
            if self.cursor_offset() == prev {
                window.play_system_bell();
                return;
            }
            self.select_to(prev, window, cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn delete(&mut self, _: &Delete, window: &mut Window, cx: &mut Context<Self>) {
        if self.read_only.is_some() {
            return;
        }

        if self.selected_range.is_empty() {
            let next = self.next_boundary(self.cursor_offset());
            if self.cursor_offset() == next {
                window.play_system_bell();
                return;
            }
            self.select_to(next, window, cx)
        }
        self.replace_text_in_range(None, "", window, cx)
    }

    fn on_mouse_down(
        &mut self,
        event: &MouseDownEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.focus_handle.focus(window, cx);
        self.is_selecting = true;
        if self.read_only.is_none() {
            window.request_virtual_keyboard();
        }
        if event.click_count >= 3 {
            self.move_to(0, window, cx);
            self.select_to(self.content.len(), window, cx);
        } else if event.click_count == 2 {
            let word = word_at(&self.content, self.index_for_mouse_position(event.position));
            self.move_to(word.start, window, cx);
            self.select_to(word.end, window, cx);
        } else if event.modifiers.shift {
            self.select_to(self.index_for_mouse_position(event.position), window, cx);
        } else {
            self.move_to(self.index_for_mouse_position(event.position), window, cx)
        }
    }

    fn on_mouse_up(&mut self, _: &MouseUpEvent, _window: &mut Window, _: &mut Context<Self>) {
        self.is_selecting = false;
    }

    fn on_mouse_move(
        &mut self,
        event: &MouseMoveEvent,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.is_selecting {
            self.select_to(self.index_for_mouse_position(event.position), window, cx);
        }
    }

    fn show_character_palette(
        &mut self,
        _: &ShowCharacterPalette,
        window: &mut Window,
        _: &mut Context<Self>,
    ) {
        window.show_character_palette();
    }

    fn paste(&mut self, _: &Paste, window: &mut Window, cx: &mut Context<Self>) {
        if let Some(text) = cx.read_from_clipboard().and_then(|item| item.text()) {
            self.replace_text_in_range(None, &text, window, cx);
        }
    }

    fn copy(&mut self, _: &Copy, _: &mut Window, cx: &mut Context<Self>) {
        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
        }
    }
    fn cut(&mut self, _: &Cut, window: &mut Window, cx: &mut Context<Self>) {
        if self.read_only.is_some() {
            return;
        }

        if !self.selected_range.is_empty() {
            cx.write_to_clipboard(ClipboardItem::new_string(
                self.content[self.selected_range.clone()].to_string(),
            ));
            self.replace_text_in_range(None, "", window, cx)
        }
    }

    fn move_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        self.selected_range = offset..offset;
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify()
    }

    fn cursor_offset(&self) -> usize {
        if self.selection_reversed {
            self.selected_range.start
        } else {
            self.selected_range.end
        }
    }

    fn index_for_mouse_position(&self, position: Point<Pixels>) -> usize {
        if self.content.is_empty() {
            return 0;
        }

        let Some(bounds) = self.last_bounds else {
            return 0;
        };
        let mut local = position - bounds.origin + self.scroll;
        if local.y < px(0.) {
            return 0;
        }
        let mut offset = 0;
        for line in &self.lines {
            let line_height = self.line_height();
            let h = line.size(line_height).height;
            if local.y < h {
                let idx = offset
                    + line
                        .closest_index_for_position(local, line_height)
                        .unwrap_or_else(|i| i);
                return self
                    .content
                    .floor_char_boundary(idx.min(self.content.len()));
            }
            offset += line.len() + 1;
            local.y -= h;
        }
        self.content.len()
    }
    fn line_height(&self) -> Pixels {
        px(if self.read_only.is_some() { 16. } else { 20. })
    }
    fn caret(&self, mut offset: usize) -> Point<Pixels> {
        let mut y = px(0.);
        for line in &self.lines {
            if offset <= line.len() {
                return point(px(0.), y)
                    + line
                        .position_for_index(offset, self.line_height())
                        .unwrap_or_default();
            }
            y += line.size(self.line_height()).height;
            offset -= line.len() + 1;
        }
        point(px(0.), y)
    }

    fn select_to(&mut self, offset: usize, window: &Window, cx: &mut Context<Self>) {
        if self.selection_reversed {
            self.selected_range.start = offset
        } else {
            self.selected_range.end = offset
        };
        if self.selected_range.end < self.selected_range.start {
            self.selection_reversed = !self.selection_reversed;
            self.selected_range = self.selected_range.end..self.selected_range.start;
        }
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify()
    }

    fn offset_from_utf16(&self, offset: usize) -> usize {
        let mut utf8_offset = 0;
        let mut utf16_count = 0;

        for ch in self.content.chars() {
            if utf16_count >= offset {
                break;
            }
            utf16_count += ch.len_utf16();
            utf8_offset += ch.len_utf8();
        }

        utf8_offset
    }

    fn offset_to_utf16(&self, offset: usize) -> usize {
        let mut utf16_offset = 0;
        let mut utf8_count = 0;

        for ch in self.content.chars() {
            if utf8_count >= offset {
                break;
            }
            utf8_count += ch.len_utf8();
            utf16_offset += ch.len_utf16();
        }

        utf16_offset
    }

    fn range_to_utf16(&self, range: &Range<usize>) -> Range<usize> {
        self.offset_to_utf16(range.start)..self.offset_to_utf16(range.end)
    }

    fn range_from_utf16(&self, range_utf16: &Range<usize>) -> Range<usize> {
        self.offset_from_utf16(range_utf16.start)..self.offset_from_utf16(range_utf16.end)
    }

    fn previous_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .rev()
            .find_map(|(idx, _)| (idx < offset).then_some(idx))
            .unwrap_or(0)
    }

    fn next_boundary(&self, offset: usize) -> usize {
        self.content
            .grapheme_indices(true)
            .find_map(|(idx, _)| (idx > offset).then_some(idx))
            .unwrap_or(self.content.len())
    }
}

impl EntityInputHandler for TextInput {
    fn text_for_range(
        &mut self,
        range_utf16: Range<usize>,
        actual_range: &mut Option<Range<usize>>,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<String> {
        let range = self.range_from_utf16(&range_utf16);
        actual_range.replace(self.range_to_utf16(&range));
        Some(self.content[range].to_string())
    }

    fn selected_text_range(
        &mut self,
        _ignore_disabled_input: bool,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<UTF16Selection> {
        Some(UTF16Selection {
            range: self.range_to_utf16(&self.selected_range),
            reversed: self.selection_reversed,
        })
    }

    fn set_selected_text_range(
        &mut self,
        range_utf16: Range<usize>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        self.selected_range = self.range_from_utf16(&range_utf16);
        self.selection_reversed = false;
        window.notify_text_selection_changed(&self.focus_handle);
        cx.notify();
    }

    fn text_length_utf16(
        &mut self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.content.encode_utf16().count())
    }

    fn marked_text_range(
        &self,
        _window: &mut Window,
        _cx: &mut Context<Self>,
    ) -> Option<Range<usize>> {
        self.marked_range
            .as_ref()
            .map(|range| self.range_to_utf16(range))
    }

    fn unmark_text(&mut self, window: &mut Window, cx: &mut Context<Self>) {
        self.marked_range = None;
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.read_only.is_some() {
            return;
        }

        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());

        let normalized = new_text.replace("\r\n", "\n").replace('\r', "\n");
        let normalized = if self.multiline {
            normalized
        } else {
            normalized.replace('\n', " ")
        };
        let new_text = &normalized;
        if self.marked_range.is_none() && self.content[range.clone()] != *new_text {
            self.history.record(self.snapshot());
        }
        self.content =
            (self.content[0..range.start].to_owned() + new_text + &self.content[range.end..])
                .into();
        self.selected_range = range.start + new_text.len()..range.start + new_text.len();
        self.selection_reversed = false;
        self.marked_range.take();
        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn replace_and_mark_text_in_range(
        &mut self,
        range_utf16: Option<Range<usize>>,
        new_text: &str,
        new_selected_range_utf16: Option<Range<usize>>,
        window: &mut Window,
        cx: &mut Context<Self>,
    ) {
        if self.read_only.is_some() {
            return;
        }

        let range = range_utf16
            .as_ref()
            .map(|range_utf16| self.range_from_utf16(range_utf16))
            .or(self.marked_range.clone())
            .unwrap_or(self.selected_range.clone());

        if self.marked_range.is_none() && self.content[range.clone()] != *new_text {
            self.history.record(self.snapshot());
        }
        self.content =
            (self.content[0..range.start].to_owned() + new_text + &self.content[range.end..])
                .into();
        if !new_text.is_empty() {
            self.marked_range = Some(range.start..range.start + new_text.len());
        } else {
            self.marked_range = None;
        }
        let insertion_start_utf16 = self.offset_to_utf16(range.start);
        let inserted_length_utf16 = new_text.encode_utf16().count();
        self.selected_range = new_selected_range_utf16
            .map(|selected| {
                self.range_from_utf16(
                    &(insertion_start_utf16 + selected.start.min(inserted_length_utf16)
                        ..insertion_start_utf16 + selected.end.min(inserted_length_utf16)),
                )
            })
            .unwrap_or_else(|| range.start + new_text.len()..range.start + new_text.len());
        self.selection_reversed = false;

        window.notify_text_input_changed(&self.focus_handle);
        cx.notify();
    }

    fn bounds_for_range(
        &mut self,
        range: Range<usize>,
        bounds: Bounds<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<Bounds<Pixels>> {
        let r = self.range_from_utf16(&range);
        let a = self.caret(r.start);
        let b = self.caret(r.end);
        Some(Bounds::new(
            bounds.origin + a - self.scroll,
            size((b.x - a.x).max(px(1.)), b.y - a.y + px(20.)),
        ))
    }
    fn character_index_for_point(
        &mut self,
        pt: Point<Pixels>,
        _: &mut Window,
        _: &mut Context<Self>,
    ) -> Option<usize> {
        Some(self.offset_to_utf16(self.index_for_mouse_position(pt)))
    }
}
impl TextInput {
    fn new_line(&mut self, _: &NewLine, win: &mut Window, cx: &mut Context<Self>) {
        if self.multiline {
            self.replace_text_in_range(None, "\n", win, cx)
        }
    }
    fn paint_field(&mut self, bounds: Bounds<Pixels>, win: &mut Window, cx: &mut Context<Self>) {
        if self.read_only.is_none() {
            win.handle_input(
                &self.focus_handle,
                ElementInputHandler::new(bounds, cx.entity()),
                cx,
            );
        }
        let focus = self.focus_handle.is_focused(win);
        let empty = self.content.is_empty();
        let text = if empty {
            self.placeholder.clone()
        } else {
            self.content.clone()
        };
        let style = win.text_style();
        let run = |len, selected| TextRun {
            len,
            font: style.font(),
            color: if empty {
                self.palette.faint
            } else {
                self.read_only.unwrap_or(self.palette.ink)
            },
            background_color: if selected && focus {
                Some(self.palette.accent.opacity(0.25))
            } else {
                None
            },
            underline: None,
            strikethrough: None,
        };
        let r = self.selected_range.clone();
        let runs = [
            run(r.start, false),
            run(r.len(), true),
            run(text.len() - r.end, false),
        ];
        let line_height = self.line_height();
        self.lines = win
            .text_system()
            .shape_text(
                text,
                px(if self.read_only.is_some() { 12. } else { 13. }),
                &runs,
                self.multiline.then_some(bounds.size.width.max(px(1.))),
                None,
            )
            .unwrap_or_default()
            .into_vec();
        self.last_bounds = Some(bounds);
        let caret = self.caret(self.cursor_offset());
        let delta = caret - self.scroll;
        self.scroll.x = (self.scroll.x
            + delta.x.min(px(0.))
            + (delta.x + px(2.) - bounds.size.width).max(px(0.)))
        .max(px(0.));
        self.scroll.y = (self.scroll.y
            + delta.y.min(px(0.))
            + (delta.y + line_height - bounds.size.height).max(px(0.)))
        .max(px(0.));
        if empty || (self.read_only.is_some() && !focus) {
            self.scroll = Point::default()
        }
        let mut origin = bounds.origin - self.scroll;
        win.with_content_mask(Some(ContentMask { bounds }), |win| {
            for line in &self.lines {
                let h = line.size(line_height).height;
                if origin.y + h >= bounds.top() && origin.y < bounds.bottom() {
                    let _ =
                        line.paint_background(origin, line_height, TextAlign::Left, None, win, cx);
                    let _ = line.paint(origin, line_height, TextAlign::Left, None, win, cx);
                }
                origin.y += h;
            }
            if focus && r.is_empty() && self.read_only.is_none() {
                win.paint_quad(fill(
                    Bounds::new(
                        bounds.origin + caret - self.scroll,
                        size(px(1.5), line_height),
                    ),
                    self.palette.ink,
                ));
            }
        });
    }
}
impl Render for TextInput {
    fn render(&mut self, _window: &mut Window, cx: &mut Context<Self>) -> impl IntoElement {
        let field = cx.entity();
        let p = self.palette;
        div()
            .flex()
            .key_context("TextInput")
            .track_focus(&self.focus_handle(cx).tab_stop(self.read_only.is_none()))
            .cursor(CursorStyle::IBeam)
            .on_key_down(cx.listener(Self::navigate))
            .on_action(cx.listener(|s, _: &UndoEdit, w, cx| s.restore(false, w, cx)))
            .on_action(cx.listener(|s, _: &RedoEdit, w, cx| s.restore(true, w, cx)))
            .on_action(cx.listener(Self::backspace))
            .on_action(cx.listener(Self::delete))
            .on_action(cx.listener(Self::left))
            .on_action(cx.listener(Self::right))
            .on_action(cx.listener(Self::select_left))
            .on_action(cx.listener(Self::select_right))
            .on_action(cx.listener(Self::select_all))
            .on_action(cx.listener(Self::home))
            .on_action(cx.listener(Self::end))
            .on_action(cx.listener(Self::show_character_palette))
            .on_action(cx.listener(Self::paste))
            .on_action(cx.listener(Self::cut))
            .on_action(cx.listener(Self::copy))
            .on_mouse_down(MouseButton::Left, cx.listener(Self::on_mouse_down))
            .on_mouse_up(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_up_out(MouseButton::Left, cx.listener(Self::on_mouse_up))
            .on_mouse_move(cx.listener(Self::on_mouse_move))
            .on_action(cx.listener(Self::new_line))
            .size_full()
            .overflow_hidden()
            .when(self.flush, |d| {
                d.px(px(16.)).py(px(10.)).hover(move |d| d.bg(p.hover))
            })
            .when(!self.flush && self.read_only.is_none(), |d| {
                d.bg(p.control).rounded(px(6.)).px(px(11.)).py(px(5.))
            })
            .when(
                self.read_only.is_none() && self.focus_handle.is_focused(_window),
                |d| d.border_b_2().border_color(p.accent),
            )
            .child(
                canvas(
                    |_, _, _| (),
                    move |bounds, _, w, cx| {
                        field.update(cx, |field, cx| field.paint_field(bounds, w, cx))
                    },
                )
                .size_full(),
            )
    }
}
impl Focusable for TextInput {
    fn focus_handle(&self, _: &App) -> FocusHandle {
        self.focus_handle.clone()
    }
}

pub(super) fn init(cx: &mut App) {
    cx.bind_keys([
        KeyBinding::new("backspace", Backspace, Some("TextInput")),
        KeyBinding::new("delete", Delete, Some("TextInput")),
        KeyBinding::new("left", Left, Some("TextInput")),
        KeyBinding::new("right", Right, Some("TextInput")),
        KeyBinding::new("shift-left", SelectLeft, Some("TextInput")),
        KeyBinding::new("shift-right", SelectRight, Some("TextInput")),
        KeyBinding::new("ctrl-a", SelectAll, Some("TextInput")),
        KeyBinding::new("ctrl-z", UndoEdit, Some("TextInput")),
        KeyBinding::new("ctrl-y", RedoEdit, Some("TextInput")),
        KeyBinding::new("ctrl-shift-z", RedoEdit, Some("TextInput")),
        KeyBinding::new("ctrl-v", Paste, Some("TextInput")),
        KeyBinding::new("ctrl-c", Copy, Some("TextInput")),
        KeyBinding::new("ctrl-x", Cut, Some("TextInput")),
        KeyBinding::new("home", Home, Some("TextInput")),
        KeyBinding::new("end", End, Some("TextInput")),
        KeyBinding::new("ctrl-cmd-space", ShowCharacterPalette, Some("TextInput")),
        KeyBinding::new("shift-enter", NewLine, Some("TextInput")),
    ]);
}
impl Shell {
    fn field(&mut self, id: &str, cx: &mut Context<Self>) -> Entity<TextInput> {
        if let Some(input) = self.inputs.get(id) {
            return input.clone();
        }
        let input = cx.new(|cx| TextInput {
            history: History::default(),
            focus_handle: cx.focus_handle(),
            content: "".into(),
            placeholder: "".into(),
            selected_range: 0..0,
            selection_reversed: false,
            marked_range: None,
            lines: Vec::new(),
            scroll: Point::default(),
            multiline: false,
            flush: false,
            read_only: None,
            palette: self.p,
            last_bounds: None,
            is_selecting: false,
        });
        cx.observe(&input, |_, _, cx| cx.notify()).detach();
        self.inputs.insert(id.into(), input.clone());
        input
    }
    fn text_box(
        &mut self,
        id: &str,
        placeholder: String,
        multi: bool,
        cx: &mut Context<Self>,
    ) -> Div {
        let field = self.field(id, cx);
        field.update(cx, |v, _| {
            v.placeholder = placeholder.into();
            v.palette = self.p;
            v.multiline = multi;
            v.flush = false;
            v.read_only = None;
        });
        div()
            .min_w_0()
            .w_full()
            .h(px(if multi { 100. } else { 32. }))
            .child(field)
    }
    pub(super) fn input(
        &mut self,
        id: &str,
        placeholder: impl Into<String>,
        cx: &mut Context<Self>,
    ) -> Div {
        self.text_box(id, placeholder.into(), false, cx)
    }
    pub(super) fn selectable_line(
        &mut self,
        id: &str,
        text: &str,
        color: Hsla,
        cx: &mut Context<Self>,
    ) -> Div {
        self.set_value(id, text, cx);
        let field = self.field(id, cx);
        field.update(cx, |v, _| {
            v.placeholder = "".into();
            v.palette = self.p;
            v.multiline = false;
            v.flush = false;
            v.read_only = Some(color);
        });
        div()
            .min_w_0()
            .h(px(16.))
            .font_family("Geist Mono")
            .child(field)
    }
    pub(super) fn input_flush(
        &mut self,
        id: &str,
        placeholder: impl Into<String>,
        cx: &mut Context<Self>,
    ) -> Div {
        let field = self.field(id, cx);
        let placeholder = placeholder.into();
        field.update(cx, |v, _| {
            v.placeholder = placeholder.into();
            v.palette = self.p;
            v.multiline = false;
            v.flush = true;
            v.read_only = None;
        });
        div().min_w_0().w_full().h(px(40.)).child(field)
    }
    pub(super) fn multiline(
        &mut self,
        id: &str,
        placeholder: impl Into<String>,
        cx: &mut Context<Self>,
    ) -> Div {
        self.text_box(id, placeholder.into(), true, cx)
    }
    pub(super) fn value(&self, id: &str, cx: &App) -> String {
        self.inputs
            .get(id)
            .map(|v| v.read(cx).content.to_string())
            .unwrap_or_default()
    }
    pub(super) fn set_value(&mut self, id: &str, value: impl Into<String>, cx: &mut Context<Self>) {
        let value = value.into();
        let field = self.field(id, cx);
        if field.read(cx).content.as_str() == value {
            return;
        }
        field.update(cx, |v, cx| {
            let end = value.len();
            v.history = History::default();
            v.content = value.into();
            v.selected_range = end..end;
            v.marked_range = None;
            v.selection_reversed = false;
            v.scroll = Point::default();
            cx.notify()
        })
    }
    pub(super) fn focus_input(&mut self, id: &str, win: &mut Window, cx: &mut Context<Self>) {
        self.field(id, cx)
            .read(cx)
            .focus_handle
            .clone()
            .focus(win, cx);
    }
    pub(super) fn input_focused(&self, id: &str, win: &Window, cx: &App) -> bool {
        self.inputs
            .get(id)
            .is_some_and(|v| v.read(cx).focus_handle.is_focused(win))
    }
    pub(super) fn focused_input(&self, win: &Window, cx: &App) -> Option<String> {
        self.inputs
            .iter()
            .find(|(_, v)| v.read(cx).focus_handle.is_focused(win))
            .map(|(k, _)| k.clone())
    }
}

#[cfg(test)]
mod tests {
    use super::{Edit, History, word_at};
    fn edit(text: &str) -> Edit {
        Edit {
            content: text.to_string().into(),
            selection: 0..text.len(),
            reversed: true,
        }
    }
    #[test]
    fn undo_redo_restore_selection_and_drop_old_branch() {
        let mut h = History::default();
        h.record(edit("узел"));
        assert_eq!(h.step(edit("другой"), false), Some(edit("узел")));
        assert_eq!(h.step(edit("узел"), true), Some(edit("другой")));
        h.step(edit("другой"), false);
        h.record(edit("новый"));
        assert_eq!(h.step(edit("узел"), true), None);
    }
    #[test]
    fn double_click_selects_whole_unicode_words() {
        let line = "Amsterdam · Москва 🛰️";
        for word in ["Amsterdam", "Москва", "🛰️"] {
            let at = line.find(word).unwrap();
            assert_eq!(&line[word_at(line, at)], word);
        }
        assert_eq!(word_at("", 0), 0..0);
    }
}
