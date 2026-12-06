//! Small UI building blocks, matching the old hub's look.

use crate::theme::Colors;
use gpui::{
    div, prelude::*, px, svg, ElementId, FontWeight, Hsla, IntoElement, SharedString, Stateful,
    Div,
};

pub fn icon(name: &'static str, size: f32, color: Hsla) -> impl IntoElement {
    svg()
        .path(SharedString::from(format!("icons/{name}.svg")))
        .size(px(size))
        .flex_none()
        .text_color(color)
}

/// An app logo on its dark tile.
pub fn logo_tile(logo: &str, tile: f32, c: &Colors) -> impl IntoElement {
    let img = tile * 0.55;
    div()
        .size(px(tile))
        .flex_none()
        .rounded(px(tile * 0.24))
        .bg(c.tile)
        .flex()
        .items_center()
        .justify_center()
        .child(
            svg()
                .path(SharedString::from(logo.to_string()))
                .size(px(img))
                .text_color(gpui::white()),
        )
}

#[derive(Clone, Copy, PartialEq)]
pub enum Variant {
    Primary,
    Secondary,
    Outline,
    Ghost,
    Destructive,
}

pub struct ButtonSpec {
    pub variant: Variant,
    pub icon: Option<&'static str>,
    pub label: Option<SharedString>,
    pub small: bool,
    pub disabled: bool,
}

pub fn button(id: impl Into<ElementId>, spec: ButtonSpec, c: &Colors) -> Stateful<Div> {
    let (bg, fg, border, hover) = match spec.variant {
        Variant::Primary => (c.primary, c.primary_foreground, None, c.primary.opacity(0.88)),
        Variant::Secondary => (
            c.secondary,
            c.secondary_foreground,
            Some(c.secondary_border),
            c.secondary_border,
        ),
        Variant::Outline => (gpui::transparent_black(), c.foreground, Some(c.border), c.accent),
        Variant::Ghost => (gpui::transparent_black(), c.foreground, None, c.accent),
        Variant::Destructive => (c.destructive, gpui::white(), None, c.destructive.opacity(0.88)),
    };
    let h = if spec.small { 30. } else { 36. };
    let icon_only = spec.label.is_none();
    let mut el = div()
        .id(id)
        .h(px(h))
        .when(icon_only, |d| d.w(px(h)).justify_center())
        .when(!icon_only, |d| d.px(px(if spec.small { 11. } else { 14. })))
        .flex()
        .flex_none()
        .items_center()
        .justify_center()
        .gap(px(7.))
        .rounded(px(9.))
        .bg(bg)
        .text_color(fg)
        .text_size(px(if spec.small { 12.5 } else { 13.5 }))
        .font_weight(FontWeight::MEDIUM)
        .when_some(border, |d, b| d.border_1().border_color(b));
    if spec.disabled {
        el = el.opacity(0.45);
    } else {
        el = el.cursor_pointer().hover(move |s| s.bg(hover));
    }
    if let Some(name) = spec.icon {
        el = el.child(icon(name, if spec.small { 14. } else { 16. }, fg));
    }
    if let Some(label) = spec.label {
        el = el.child(label);
    }
    el
}

pub fn btn(variant: Variant, label: impl Into<SharedString>) -> ButtonSpec {
    ButtonSpec { variant, icon: None, label: Some(label.into()), small: true, disabled: false }
}

impl ButtonSpec {
    pub fn icon(mut self, name: &'static str) -> Self {
        self.icon = Some(name);
        self
    }
    pub fn large(mut self) -> Self {
        self.small = false;
        self
    }
    pub fn disabled(mut self, disabled: bool) -> Self {
        self.disabled = disabled;
        self
    }
}

pub fn icon_btn(variant: Variant, icon: &'static str) -> ButtonSpec {
    ButtonSpec { variant, icon: Some(icon), label: None, small: true, disabled: false }
}

pub fn switch(id: impl Into<ElementId>, on: bool, c: &Colors) -> Stateful<Div> {
    div()
        .id(id)
        .w(px(38.))
        .h(px(22.))
        .flex_none()
        .rounded_full()
        .p(px(2.))
        .cursor_pointer()
        .bg(if on { c.primary } else { c.accent })
        .border_1()
        .border_color(if on { c.primary } else { c.border })
        .flex()
        .when(on, |d| d.justify_end())
        .child(div().size(px(16.)).rounded_full().bg(gpui::white()).shadow_sm())
}

pub fn badge(text: impl Into<SharedString>, amber: bool, c: &Colors) -> impl IntoElement {
    let (bg, fg, border) = if amber {
        (c.amber_bg, c.amber, c.amber_border)
    } else {
        (c.secondary, c.secondary_foreground, c.secondary_border)
    };
    div()
        .flex_none()
        .px(px(8.))
        .py(px(2.))
        .rounded(px(6.))
        .bg(bg)
        .border_1()
        .border_color(border)
        .text_color(fg)
        .text_size(px(11.5))
        .font_weight(FontWeight::MEDIUM)
        .child(text.into())
}

pub fn dot(color: Hsla) -> impl IntoElement {
    div().size(px(7.)).flex_none().rounded_full().bg(color)
}

/// A rounded, bordered panel whose children are separated by lines.
pub fn panel(c: &Colors) -> Div {
    div()
        .flex()
        .flex_col()
        .rounded(px(12.))
        .border_1()
        .border_color(c.border)
        .bg(c.card)
        .overflow_hidden()
}

pub fn panel_row(c: &Colors, first: bool) -> Div {
    div()
        .flex()
        .items_center()
        .gap(px(16.))
        .px(px(20.))
        .py(px(15.))
        .when(!first, |d| d.border_t_1().border_color(c.border))
}

pub fn section_title(title: &str) -> impl IntoElement {
    div()
        .text_size(px(15.))
        .font_weight(FontWeight::SEMIBOLD)
        .child(SharedString::from(title.to_string()))
}

pub fn progress_bar(fraction: f32, c: &Colors) -> impl IntoElement {
    div()
        .h(px(6.))
        .w_full()
        .rounded_full()
        .bg(c.accent)
        .overflow_hidden()
        .child(
            div()
                .h_full()
                .w(gpui::relative(fraction.clamp(0.02, 1.)))
                .rounded_full()
                .bg(c.primary),
        )
}
