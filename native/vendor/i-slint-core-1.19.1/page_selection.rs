// Copyright © SixtyFPS GmbH <info@slint.dev>
// SPDX-License-Identifier: GPL-3.0-only OR LicenseRef-Slint-Royalty-free-2.0 OR LicenseRef-Slint-Software-3.0

//! pzmm: the texts of a window are selected with the mouse and copied with Ctrl+C, as on a web page.
//!
//! A `Text` says so with a negative `stroke-width`, which draws nothing: -1px it can be selected, -2px it
//! is underlined, -3px both. A `StyledText` always can. What is inside something to press (its cursor is
//! the hand) is left out, as the text of a button.

use crate::Color;
use crate::item_rendering::{RenderText, TextSelection};
use crate::item_tree::{ItemRc, ItemVisitorResult, ItemWeak, TraversalOrder, visit_items};
use crate::items::{ComplexText, Flickable, ItemRef, StyledTextItem, TouchArea};
use crate::lengths::{LogicalPoint, LogicalRect, LogicalVector};
use crate::window::{WindowAdapter, WindowInner};
use alloc::rc::Rc;
use alloc::string::String;
use alloc::vec::Vec;
use core::cell::RefCell;
use core::pin::Pin;

/// A stretch of one text; `whole` is what the text said when it was selected.
struct Part {
    item: ItemWeak,
    range: core::ops::Range<usize>,
    whole: String,
    area: LogicalRect,
    line: usize,
}

#[derive(Default)]
struct Page {
    /// Where the button went down on a text, and how many clicks in a row.
    from: Option<(ItemWeak, usize, LogicalPoint, u8)>,
    dragging: bool,
    parts: Vec<Part>,
    colors: (Color, Color),
}

std::thread_local!(static PAGE: RefCell<Page> = RefCell::default());

/// The colours of what is selected: behind the letters, and theirs.
pub fn set_colors(background: Color, foreground: Color) {
    PAGE.with_borrow_mut(|p| p.colors = (background, foreground));
}

fn marks(text: Pin<&ComplexText>) -> i32 {
    -(text.stroke_width().get().min(0 as _)) as i32
}

pub fn underlined(text: Pin<&ComplexText>) -> bool {
    marks(text) & 2 != 0
}

/// What of a text is selected, for drawing it.
pub fn of(text: *const u8) -> Option<TextSelection> {
    PAGE.with_borrow(|p| {
        p.parts.iter().find_map(|part| {
            let item = part.item.upgrade()?;
            let (at, now) = with_text(&item, |t, raw| (t, raw))?;
            (at == text && now == part.whole).then(|| TextSelection {
                range: part.range.clone(),
                background: p.colors.0,
                foreground: p.colors.1,
            })
        })
    })
}

/// The address and the letters of a text that can be selected.
fn with_text<R>(item: &ItemRc, f: impl FnOnce(*const u8, String) -> R) -> Option<R> {
    let item = item.borrow();
    if let Some(t) = ItemRef::downcast_pin::<ComplexText>(item) {
        return (marks(t) & 1 != 0).then(|| f(t.get_ref() as *const _ as *const u8, t.text().into()));
    }
    let t = ItemRef::downcast_pin::<StyledTextItem>(item)?;
    Some(f(
        t.get_ref() as *const _ as *const u8,
        crate::styled_text::get_raw_text(&t.text()).into_owned(),
    ))
}

struct Found {
    item: ItemRc,
    area: LogicalRect,
    /// What is seen of it.
    seen: LogicalRect,
    /// The part of the page that moves on its own where it is.
    pane: usize,
}

/// The texts in view that can be selected.
fn texts(window: &WindowInner) -> Vec<Found> {
    let mut found = Vec::new();
    let Some(root) = window.try_component() else { return found };
    #[derive(Clone, Copy)]
    struct At {
        origin: LogicalVector,
        clip: LogicalRect,
        pane: usize,
    }
    let whole = LogicalRect::new(
        LogicalPoint::default(),
        crate::lengths::LogicalSize::new(100_000 as _, 100_000 as _),
    );
    let _ = visit_items(
        &root,
        TraversalOrder::BackToFront,
        |tree, item, index, at: &At| {
            let rc = ItemRc::new(tree.clone(), index);
            let area = rc.geometry().translate(at.origin);
            let mut here = At { origin: area.origin.to_vector(), ..*at };
            if item.as_ref().clips_children() {
                match here.clip.intersection(&area) {
                    Some(c) => here.clip = c,
                    None => return ItemVisitorResult::SkipChildren,
                }
            }
            if ItemRef::downcast_pin::<Flickable>(item).is_some() {
                here.pane = found.len() + 1 + index as usize * 100_000;
            }
            if ItemRef::downcast_pin::<TouchArea>(item).is_some_and(|t| {
                t.enabled()
                    && t.mouse_cursor()
                        == crate::cursor::MouseCursorInner::BuiltIn(
                            crate::items::BuiltInMouseCursor::Pointer,
                        )
            }) {
                return ItemVisitorResult::SkipChildren;
            }
            if let Some(seen) = here.clip.intersection(&area)
                && with_text(&rc, |_, text| !text.is_empty()) == Some(true)
            {
                found.push(Found { item: rc, area, seen, pane: here.pane });
            }
            ItemVisitorResult::Continue(here)
        },
        At { origin: LogicalVector::default(), clip: whole, pane: 0 },
    );
    found
}

fn offset(f: &Found, p: LogicalPoint, adapter: &Rc<dyn WindowAdapter>) -> usize {
    let p = LogicalPoint::from(p - f.area.origin.to_vector());
    let window = WindowInner::from_pub(adapter.window());
    let scale = window.scale_factor();
    let at = |text: Pin<&dyn RenderText>| {
        crate::textlayout::sharedparley::byte_offset_under_cursor(
            crate::lengths::ScaleFactor::new(scale),
            text,
            &f.item,
            f.area.size,
            p * crate::lengths::ScaleFactor::new(scale),
            adapter.window(),
            None,
        )
    };
    let item = f.item.borrow();
    let n = if let Some(t) = ItemRef::downcast_pin::<ComplexText>(item) {
        at(t)
    } else if let Some(t) = ItemRef::downcast_pin::<StyledTextItem>(item) {
        at(t)
    } else {
        None
    };
    let text = with_text(&f.item, |_, t| t).unwrap_or_default();
    let mut n = n.unwrap_or_default().min(text.len());
    while !text.is_char_boundary(n) {
        n -= 1;
    }
    n
}

fn repaint(adapter: &Rc<dyn WindowAdapter>, areas: impl Iterator<Item = LogicalRect>) {
    for a in areas {
        adapter.renderer().mark_dirty_region(a.inflate(2 as _, 2 as _).into());
    }
    adapter.request_redraw();
}

fn put(page: &mut Page, parts: Vec<Part>, adapter: &Rc<dyn WindowAdapter>) {
    let old = core::mem::replace(&mut page.parts, parts);
    if !old.is_empty() || !page.parts.is_empty() {
        repaint(adapter, old.iter().chain(&page.parts).map(|p| p.area));
    }
}

/// The button went down: what was selected no longer is, and a drag may start.
pub fn pressed(window: &WindowInner, adapter: &Rc<dyn WindowAdapter>, at: LogicalPoint, clicks: u8) {
    let hit = texts(window).into_iter().find(|f| f.seen.contains(at));
    let from = hit.map(|f| {
        let n = offset(&f, at, adapter);
        (f, n)
    });
    PAGE.with_borrow_mut(|page| {
        put(page, Vec::new(), adapter);
        page.dragging = false;
        page.from = from.as_ref().map(|(f, n)| (f.item.downgrade(), *n, at, clicks));
        // twice, the word; three times, all of it
        if let Some((f, n)) = from.filter(|_| clicks > 0) {
            let whole = with_text(&f.item, |_, t| t).unwrap_or_default();
            let range = if clicks % 3 == 1 { word(&whole, n) } else { 0..whole.len() };
            let part = Part { item: f.item.downgrade(), range, whole, area: f.area, line: 0 };
            put(page, alloc::vec![part], adapter);
        }
    });
}

/// The button went down where there is no text and nothing took it: a drag starts from the nearest one.
pub fn pressed_beside(window: &WindowInner, adapter: &Rc<dyn WindowAdapter>, at: LogicalPoint) {
    if PAGE.with_borrow(|p| p.from.is_some()) {
        return;
    }
    let all = texts(window);
    let near = all.iter().min_by(|a, b| far(&a.seen, at).total_cmp(&far(&b.seen, at)));
    let from = near.map(|f| (f.item.downgrade(), offset_near(f, at, adapter), at, 0));
    PAGE.with_borrow_mut(|p| p.from = from);
}

/// How far a text is, the lines above and below counting more.
fn far(r: &LogicalRect, at: LogicalPoint) -> f32 {
    let out = |v: f32, a: f32, b: f32| (a - v).max(v - b).max(0.);
    out(at.y, r.min_y(), r.max_y()) * 1000. + out(at.x, r.min_x(), r.max_x())
}

/// Its start or its end, from above or below it.
fn offset_near(f: &Found, at: LogicalPoint, adapter: &Rc<dyn WindowAdapter>) -> usize {
    if at.y < f.area.min_y() {
        0
    } else if at.y > f.area.max_y() {
        usize::MAX
    } else {
        offset(f, at, adapter)
    }
}

fn word(text: &str, at: usize) -> core::ops::Range<usize> {
    let letter = |c: &char| c.is_alphanumeric() || *c == '_';
    let start = text[..at].chars().rev().take_while(letter).map(char::len_utf8).sum::<usize>();
    let end = text[at..].chars().take_while(letter).map(char::len_utf8).sum::<usize>();
    at - start..at + end
}

/// The mouse moved: true while it is selecting.
pub fn moved(window: &WindowInner, adapter: &Rc<dyn WindowAdapter>, at: LogicalPoint) -> bool {
    let Some((item, n, start, clicks)) = PAGE.with_borrow(|p| {
        p.from.as_ref().and_then(|f| Some((f.0.upgrade()?, f.1, f.2, f.3)))
    }) else {
        return false;
    };
    let started = PAGE.with_borrow(|p| p.dragging);
    if clicks > 0 || (!started && (at - start).length() < 3 as _) {
        return started;
    }
    let all = texts(window);
    let Some(pane) = all.iter().find(|f| f.item == item).map(|f| f.pane) else { return started };
    let mut all: Vec<_> = all.into_iter().filter(|f| f.pane == pane).collect();
    // in lines, from the top; the ones of a line, from the left
    all.sort_by(|a, b| a.area.min_y().total_cmp(&b.area.min_y()));
    let mut lines: Vec<Vec<Found>> = Vec::new();
    for f in all {
        match lines.last_mut() {
            Some(l) if f.area.center().y < l.iter().map(|x| x.area.max_y()).fold(0 as _, f32::max) => {
                l.push(f)
            }
            _ => lines.push(alloc::vec![f]),
        }
    }
    let mut all = Vec::new();
    for (i, mut l) in lines.into_iter().enumerate() {
        l.sort_by(|a, b| a.area.min_x().total_cmp(&b.area.min_x()));
        all.extend(l.into_iter().map(|f| (i, f)));
    }
    let nearest = (0..all.len())
        .min_by(|a, b| far(&all[*a].1.seen, at).total_cmp(&far(&all[*b].1.seen, at)));
    let (Some(a), Some(b)) = (all.iter().position(|f| f.1.item == item), nearest) else {
        return started;
    };
    let m = offset_near(&all[b].1, at, adapter);
    let ((first, from), (last, to)) =
        if (a, n) <= (b, m) { ((a, n), (b, m)) } else { ((b, m), (a, n)) };
    let parts = (first..=last)
        .filter_map(|i| {
            let (line, f) = &all[i];
            let whole = with_text(&f.item, |_, t| t)?;
            let range = if i == first { from.min(whole.len()) } else { 0 }
                ..if i == last { to.min(whole.len()) } else { whole.len() };
            (!range.is_empty()).then(|| Part {
                item: f.item.downgrade(),
                range,
                whole,
                area: f.area,
                line: *line,
            })
        })
        .collect();
    PAGE.with_borrow_mut(|page| {
        page.dragging = true;
        put(page, parts, adapter);
    });
    true
}

pub fn released() {
    PAGE.with_borrow_mut(|p| {
        p.from = None;
        p.dragging = false;
    });
}

/// Whether the mouse is on a text that can be selected.
pub fn over(window: &WindowInner, at: LogicalPoint) -> bool {
    texts(window).iter().any(|f| f.seen.contains(at))
}

/// What is selected, to copy it.
pub fn copied() -> Option<String> {
    PAGE.with_borrow(|p| {
        let mut text = String::new();
        let mut line = None;
        for part in p.parts.iter().filter(|p| p.item.upgrade().is_some()) {
            match line {
                Some(l) if l == part.line => text.push(' '),
                Some(_) => text.push('\n'),
                None => {}
            }
            text.push_str(&part.whole[part.range.clone()]);
            line = Some(part.line);
        }
        // pzmm: the mark that `bbcode.rs` puts after a bar to keep a word whole
        text.retain(|c| c != '\u{2060}');
        (!text.is_empty()).then_some(text)
    })
}

#[cfg(test)]
mod tests {
    use super::word;

    #[test]
    fn the_word_under_the_mouse() {
        assert_eq!(word("pide Año_1 más", 7), 5..11);
        assert_eq!(word("a  b", 2), 2..2);
        assert_eq!(word("fin", 3), 0..3);
    }
}
