//! The *Enable voice models* dialog
//! (docs/design/20261207_02_VOICE_SETTING_AND_SHARED_MODELS_PLAN.md, 2.2):
//! on Android, with *Voice* on and All files access `Missing`, at start and
//! on leaving Settings, it offers to keep the voice models in the voicexn
//! folder on shared storage. It is the settings' confirming modal
//! ([`Confirm::offer`], libcontrols' `ModalDialog`) in its own router and
//! modal stack, as the ⋮ menu is, so it takes every touch while open; *Not
//! now*, a tap outside it and Back close it.

use std::sync::Arc;

use libcontrols::{
    DismissReason, ModalEvent, ModalStack, ModalState, ModalTransition, MouseButton, MouseEvent,
    NodeId, Rect, Router,
};
use libmorph::{AllFilesAccess, TouchPhase};
use libmsdf::drawlist::DrawList;

use crate::markdown_view::Faces;
use crate::settings::confirm::Confirm;
use crate::settings::copy;
use crate::ui::Layout;

/// The modal's id in its stack.
const ID: &str = "voice_models";

/// Whether the dialog is offered (2.2, item 1): *Voice* on and access
/// `Missing`. Never on the desktop (`NotRequired`) or while *Voice* is off.
pub fn offered(voice_enabled: bool, access: AllFilesAccess) -> bool {
    voice_enabled && access == AllFilesAccess::Missing
}

/// How the dialog was closed.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Choice {
    /// *Enable voice models*: open Android's All files access page.
    Enable,
    /// *Not now*, a tap outside it, or Back.
    NotNow,
}

/// What is open: the offer, or the notice that Android's page didn't open.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Open {
    Offer { action: NodeId },
    Notice,
}

/// The dialog: its router and modal stack, and what is open in it.
pub struct VoiceModelsDialog {
    router: Router,
    modals: Arc<ModalState>,
    open: Option<Open>,
    /// The open modal's action button (the notice's *OK*), on the screen.
    action_rect: Rect,
    touch: Option<(u64, [f32; 2])>,
    dirty: bool,
}

impl Default for VoiceModelsDialog {
    fn default() -> Self {
        Self::new()
    }
}

impl VoiceModelsDialog {
    pub fn new() -> Self {
        VoiceModelsDialog {
            router: Router::new(),
            modals: Arc::new(ModalState::new().with_transition(ModalTransition::Instant)),
            open: None,
            action_rect: Rect::new(0.0, 0.0, 0.0, 0.0),
            touch: None,
            dirty: false,
        }
    }

    pub fn is_open(&self) -> bool {
        self.open.is_some()
    }

    /// Shows the offer over `layout`, in place of anything open.
    pub fn offer(&mut self, layout: &Layout, faces: Option<Arc<Faces>>) {
        let s = scale(layout);
        let text = format!(
            "**{}**\n\n{}",
            copy::VOICE_MODELS.label(),
            copy::VOICE_MODELS.text
        );
        let c = Confirm::offer(
            viewport(layout),
            &text,
            (copy::NOT_NOW.text, copy::VOICE_MODELS_ACTION.text),
            s,
            faces,
        );
        let action = c.action;
        self.show(layout, c, Open::Offer { action });
    }

    /// Shows that Android's page didn't open, with *OK* (2.2, item 3).
    pub fn failed(&mut self, layout: &Layout, faces: Option<Arc<Faces>>) {
        let c = Confirm::notice(
            viewport(layout),
            copy::VOICE_MODELS_FAILED.text,
            Some(copy::OK.text),
            scale(layout),
            faces,
        );
        self.show(layout, c, Open::Notice);
    }

    fn show(&mut self, layout: &Layout, c: Confirm, open: Open) {
        self.modals.dismiss_all(DismissReason::App);
        let _ = self.modals.take_events();
        let mut router = Router::new();
        let screen = Rect::new(0.0, 0.0, layout.w.max(1.0), layout.h.max(1.0));
        if let Err(e) = ModalStack::install(&mut router, Arc::clone(&self.modals), screen) {
            log::warn!("voice models: the modal stack: {e:?}");
            return;
        }
        let action_rect = c.action_rect;
        match router.push_modal(ID, c.dialog) {
            Ok(()) => {
                self.action_rect = action_rect;
                let _ = self.modals.take_events();
                self.router = router;
                self.open = Some(open);
                self.touch = None;
                self.dirty = true;
            }
            Err(e) => log::warn!("voice models: the modal: {e:?}"),
        }
    }

    /// Closes it, if open, with no choice (the screen went away).
    pub fn close(&mut self) {
        if self.open.take().is_some() {
            self.modals.dismiss_all(DismissReason::App);
            let _ = self.modals.take_events();
            self.touch = None;
            self.dirty = true;
        }
    }

    /// Back while it is open is *Not now*. Whether it was open.
    pub fn back(&mut self) -> bool {
        if self.open.is_none() {
            return false;
        }
        self.modals.dismiss(DismissReason::Back);
        self.dirty = true;
        true
    }

    /// How it was closed since last asked: the offer's choice; the notice
    /// gives none.
    pub fn take_choice(&mut self) -> Option<Choice> {
        let open = self.open?;
        let by = self
            .modals
            .take_events()
            .into_iter()
            .find_map(|e| match e {
                ModalEvent::Dismissed { by, .. } if by != DismissReason::App => Some(by),
                _ => None,
            })?;
        self.open = None;
        self.touch = None;
        self.dirty = true;
        match open {
            Open::Offer { action } if by == DismissReason::Control(action) => Some(Choice::Enable),
            Open::Offer { .. } => Some(Choice::NotNow),
            Open::Notice => None,
        }
    }

    /// A touch while it is open: every phase goes to its router, as the ⋮
    /// menu's do.
    pub fn touch(&mut self, id: u64, phase: TouchPhase, x: f32, y: f32) {
        let pos = [x, y];
        let left = MouseButton::Left;
        match phase {
            TouchPhase::Started => {
                if self.touch.is_some() {
                    return;
                }
                self.touch = Some((id, pos));
                self.router
                    .deliver_mouse(MouseEvent::Down { pos, button: left });
            }
            TouchPhase::Moved => {
                let Some((held, start)) = self.touch else {
                    return;
                };
                if held == id {
                    self.router.deliver_mouse(MouseEvent::Drag {
                        start_pos: start,
                        current_pos: pos,
                        delta: [0.0, 0.0],
                        button: left,
                    });
                }
            }
            TouchPhase::Ended | TouchPhase::Cancelled => {
                let Some((held, _)) = self.touch else {
                    return;
                };
                if held != id {
                    return;
                }
                self.touch = None;
                self.router
                    .deliver_mouse(MouseEvent::Up { pos, button: left });
                if phase == TouchPhase::Ended {
                    self.router
                        .deliver_mouse(MouseEvent::Click { pos, button: left });
                }
            }
        }
        self.dirty = true;
    }

    /// The open modal's action button, on the screen.
    pub fn action_rect(&self) -> Option<Rect> {
        self.open.map(|_| self.action_rect)
    }

    /// It opened, closed or was touched since last asked.
    pub fn take_dirty(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    /// Draws it over what is in `list`, while open.
    pub fn draw(&mut self, list: &mut DrawList, ctx: &libcontrols::DrawContext) {
        if self.open.is_some() {
            self.router.render(list, ctx);
        }
    }
}

fn scale(layout: &Layout) -> f32 {
    if layout.scale > 0.0 {
        layout.scale
    } else {
        1.0
    }
}

/// The screen between its bars, as the settings' modals have.
fn viewport(layout: &Layout) -> Rect {
    Rect::new(
        0.0,
        layout.top,
        layout.w.max(1.0),
        (layout.h - layout.top - layout.bottom).max(1.0),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    fn phone() -> Layout {
        Layout {
            w: 400.0,
            h: 800.0,
            top: 40.0,
            bottom: 40.0,
            scale: 1.0,
        }
    }

    #[test]
    fn offered_only_with_voice_on_and_access_missing() {
        assert!(offered(true, AllFilesAccess::Missing));
        assert!(!offered(false, AllFilesAccess::Missing), "Voice off");
        assert!(!offered(true, AllFilesAccess::Granted));
        assert!(!offered(true, AllFilesAccess::NotRequired), "the desktop");
        assert!(!offered(false, AllFilesAccess::NotRequired));
    }

    #[test]
    fn back_is_not_now() {
        let mut d = VoiceModelsDialog::new();
        assert!(!d.back(), "nothing open");
        d.offer(&phone(), None);
        assert!(d.is_open());
        assert!(d.back());
        assert_eq!(d.take_choice(), Some(Choice::NotNow));
        assert!(!d.is_open());
        assert_eq!(d.take_choice(), None);
    }

    fn tap(d: &mut VoiceModelsDialog, [x, y]: [f32; 2]) {
        d.touch(1, TouchPhase::Started, x, y);
        d.touch(1, TouchPhase::Ended, x, y);
    }

    #[test]
    fn its_action_enables_and_its_other_button_is_not_now() {
        let mut d = VoiceModelsDialog::new();
        d.offer(&phone(), None);
        let action = d.action_rect().expect("open");
        tap(&mut d, action.center());
        assert_eq!(d.take_choice(), Some(Choice::Enable));
        assert!(!d.is_open());

        d.offer(&phone(), None);
        let [x, y] = action.center();
        tap(&mut d, [x, y + action.h + 12.0]);
        assert_eq!(d.take_choice(), Some(Choice::NotNow), "Not now");

        d.offer(&phone(), None);
        tap(&mut d, [5.0, 60.0]);
        assert_eq!(d.take_choice(), Some(Choice::NotNow), "a tap outside it");
    }

    #[test]
    fn closing_it_chooses_nothing() {
        let mut d = VoiceModelsDialog::new();
        d.offer(&phone(), None);
        d.close();
        assert!(!d.is_open());
        assert_eq!(d.take_choice(), None);
    }

    #[test]
    fn the_failure_notice_closes_with_no_choice() {
        let mut d = VoiceModelsDialog::new();
        d.failed(&phone(), None);
        assert!(d.is_open());
        assert!(d.back());
        assert_eq!(d.take_choice(), None);
        assert!(!d.is_open());
    }
}
