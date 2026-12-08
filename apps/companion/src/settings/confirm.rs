//! The confirming modal of a remote's X (plan 20261028_01, decision 21)
//! and *Delete data* (decision 3): its question, in Markdown from `copy/SETTINGS_COPY.md`, and
//! *Cancel* and the action (in red) under it. It is libcontrols' `ModalDialog`, centred, over a dimmed
//! screen; both buttons are its close controls, so the modal stack says
//! which one closed it, and a tap outside it or Back is *Cancel*.
//! [`Confirm::offer`] is the same modal offering something, its action in
//! the accent colour (the *Enable voice models* dialog, plan 20261207_02,
//! 2.2).
//!
//! A remote's X keeps its modal open on *Remove* (`action_closes` false):
//! the screen finds that tap by [`Confirm::action_rect`] and shows the
//! removal's progress and result in the same place ([`Confirm::notice`];
//! plan 20261024_02, the 2026-10-28 17:48 EDT amendment).

use std::sync::Arc;

use libcontrols::{Button, ModalDialog, ModalOptions, NodeId, PanelFrame, Rect};

use super::copy;
use crate::agent::PAD;
use crate::markdown_view::{Faces, MarkdownView};
use crate::theme::theme;

/// The question's size, in points.
const TEXT_PT: f32 = 17.0;
/// The buttons' height and the space between them, in points.
const BUTTON_H: f32 = 48.0;
const GAP: f32 = 12.0;

/// The action button's colours, and whether the buttons are stacked.
struct Style {
    action_bg: [f32; 4],
    action_fg: [f32; 4],
    stacked: bool,
}

/// The modal, and its two buttons in its content router.
pub struct Confirm {
    pub dialog: ModalDialog,
    pub cancel: NodeId,
    pub action: NodeId,
    /// The action button, on the screen.
    pub action_rect: Rect,
    /// The question.
    pub text: NodeId,
}

impl Confirm {
    /// A modal asking `question` (Markdown) over `viewport`, at scale `s`,
    /// `action` on its red button, which closes it when `action_closes`.
    pub fn new(
        viewport: Rect,
        question: &str,
        action: &str,
        action_closes: bool,
        s: f32,
        faces: Option<Arc<Faces>>,
    ) -> Self {
        let style = Style {
            action_bg: theme().deny,
            action_fg: theme().fg,
            stacked: false,
        };
        Self::build(
            viewport,
            question,
            (copy::CANCEL.text, action),
            style,
            action_closes,
            s,
            faces,
        )
    }

    /// A modal offering `action` (not destroying anything): `text`
    /// (Markdown), then `action` in the accent colour and `decline` under
    /// it, each the modal's width, so a long action fits. Both close it.
    pub fn offer(
        viewport: Rect,
        text: &str,
        (decline, action): (&str, &str),
        s: f32,
        faces: Option<Arc<Faces>>,
    ) -> Self {
        let style = Style {
            action_bg: theme().accent,
            action_fg: theme().card,
            stacked: true,
        };
        Self::build(viewport, text, (decline, action), style, true, s, faces)
    }

    fn build(
        viewport: Rect,
        question: &str,
        (decline, action): (&str, &str),
        style: Style,
        action_closes: bool,
        s: f32,
        faces: Option<Arc<Faces>>,
    ) -> Self {
        let pad = 2.0 * PAD * s;
        let w = (viewport.w - 2.0 * PAD * s).min(560.0 * s);
        let inner_w = w - 2.0 * pad;
        let px = TEXT_PT * s;
        let mut body = MarkdownView::new(question, 0.0, 0.0, inner_w, px, theme().text, faces);
        let text_h = body.height();
        let rows = if style.stacked { 2.0 } else { 1.0 };
        let buttons_h = rows * BUTTON_H * s + (rows - 1.0) * GAP * s;
        let h = pad + text_h + GAP * 2.0 * s + buttons_h + pad;
        let options = ModalOptions::default();
        let mut dialog = ModalDialog::centered(viewport, [w, h], pad)
            .with_frame(PanelFrame {
                bg_color: Some(theme().card),
                border_color: None,
                border_thickness: 0.0,
                corner_radius: Some(14.0 * s),
            })
            .with_options(options);
        let content = dialog.content_mut();
        let frame_x = viewport.center()[0] - w * 0.5;
        let frame_y = viewport.center()[1] - h * 0.5;
        let x = frame_x + pad;
        body.move_to(x, frame_y + pad);
        let text = content.add(None, body);
        // Side by side, *Cancel* first; or stacked, the action first.
        let by = frame_y + h - pad - BUTTON_H * s;
        let (cancel_rect, action_rect) = if style.stacked {
            let top = by - BUTTON_H * s - GAP * s;
            (
                Rect::new(x, by, inner_w, BUTTON_H * s),
                Rect::new(x, top, inner_w, BUTTON_H * s),
            )
        } else {
            let bw = (inner_w - GAP * s) / 2.0;
            (
                Rect::new(x, by, bw, BUTTON_H * s),
                Rect::new(x + bw + GAP * s, by, bw, BUTTON_H * s),
            )
        };
        let button = |label: &str, rect: Rect, bg, fg| {
            Button::new(label, rect)
                .with_bg(bg)
                .with_text_color(fg)
                .with_font_size(px)
                .with_corner_radius(10.0 * s)
        };
        let cancel = content.add(None, button(decline, cancel_rect, theme().back, theme().fg));
        let action = content.add(
            None,
            button(action, action_rect, style.action_bg, style.action_fg),
        );
        let mut dialog = dialog.with_close_control(cancel);
        if action_closes {
            dialog = dialog.with_close_control(action);
        }
        Confirm {
            dialog,
            cancel,
            action,
            action_rect,
            text,
        }
    }

    /// A modal showing `text` (Markdown) over `viewport`, with one button,
    /// `button`, that closes it; with none, only a tap outside it or Back
    /// does. `cancel` and `action` are both that button (or the text).
    pub fn notice(
        viewport: Rect,
        text: &str,
        button: Option<&str>,
        s: f32,
        faces: Option<Arc<Faces>>,
    ) -> Self {
        let pad = 2.0 * PAD * s;
        let w = (viewport.w - 2.0 * PAD * s).min(560.0 * s);
        let inner_w = w - 2.0 * pad;
        let px = TEXT_PT * s;
        let mut body = MarkdownView::new(text, 0.0, 0.0, inner_w, px, theme().text, faces);
        let buttons = if button.is_some() {
            GAP * 2.0 * s + BUTTON_H * s
        } else {
            0.0
        };
        let h = pad + body.height() + buttons + pad;
        let mut dialog = ModalDialog::centered(viewport, [w, h], pad).with_frame(PanelFrame {
            bg_color: Some(theme().card),
            border_color: None,
            border_thickness: 0.0,
            corner_radius: Some(14.0 * s),
        });
        let frame_x = viewport.center()[0] - w * 0.5;
        let frame_y = viewport.center()[1] - h * 0.5;
        let x = frame_x + pad;
        body.move_to(x, frame_y + pad);
        let content = dialog.content_mut();
        let text = content.add(None, body);
        let rect = Rect::new(x, frame_y + h - pad - BUTTON_H * s, inner_w, BUTTON_H * s);
        let ok = button.map(|label| {
            content.add(
                None,
                Button::new(label, rect)
                    .with_bg(theme().back)
                    .with_text_color(theme().fg)
                    .with_font_size(px)
                    .with_corner_radius(10.0 * s),
            )
        });
        if let Some(ok) = ok {
            dialog = dialog.with_close_control(ok);
        }
        let ok = ok.unwrap_or(text);
        Confirm {
            dialog,
            cancel: ok,
            action: ok,
            action_rect: rect,
            text,
        }
    }
}
