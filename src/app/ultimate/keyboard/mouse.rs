//! Relative 1351 input is opt-in on each visit. Never forward the capture click.
use super::*;
use crate::config::JoystickSource;
use egui::{CursorGrab, PointerButton, ViewportCommand};
use monkey_commander_infra::ultimate::keyboard::MouseReport;

#[derive(Default)]
pub(super) struct PointerCapture {
    last: Option<egui::Pos2>,
    remainder: egui::Vec2,
    speed: u8,
    grabbed: bool,
    warp: Option<egui::Pos2>,
}

impl PointerCapture {
    pub(super) fn stop(&mut self) {
        self.last = None;
        self.warp = None;
        self.remainder = egui::Vec2::ZERO;
    }

    fn motion(&mut self, delta: egui::Vec2, worker: &Keyboard) {
        self.remainder += delta * (self.speed as f32 / 10.);
        let x = self.remainder.x.trunc().clamp(-127., 127.);
        let y = self.remainder.y.trunc().clamp(-127., 127.);
        self.remainder -= egui::vec2(x, y);
        if x != 0. || y != 0. {
            worker.mouse(MouseReport::Move(x as i8, y as i8));
        }
    }

    pub(super) fn filter(&mut self, events: &mut Vec<Event>, worker: &Keyboard) {
        if self.last.is_none() {
            return;
        }
        // Native child windows may only receive absolute positions.
        let raw = events.iter().any(|e| matches!(e, Event::MouseMoved(_)));
        events.retain(|event| {
            match *event {
                Event::MouseMoved(delta) => self.motion(delta, worker),
                Event::PointerMoved(pos) => {
                    let last = self.last.replace(pos).unwrap();
                    let warped = self.warp.is_some_and(|target| target.distance(pos) < 2.);
                    if warped {
                        self.warp = None;
                    }
                    if !raw && !warped {
                        self.motion(pos - last, worker);
                    }
                }
                Event::PointerButton {
                    button, pressed, ..
                } => {
                    let index = match button {
                        PointerButton::Primary => 0,
                        PointerButton::Secondary => 1,
                        PointerButton::Middle => 2,
                        _ => return false,
                    };
                    worker.mouse(MouseReport::Button(index, pressed));
                }
                Event::MouseWheel { .. } => {}
                _ => return true,
            }
            false
        });
    }
}

impl KeyboardCapture {
    pub(in crate::app::ultimate) fn mouse_assigned(&self) -> bool {
        matches!(self.ports()[0], JoystickSource::Mouse(_))
    }

    pub(in crate::app::ultimate) fn mouse_active(&self) -> bool {
        self.pointer.last.is_some()
    }

    pub(in crate::app::ultimate) fn mouse_picture(
        &mut self,
        ui: &mut egui::Ui,
        picture: Option<egui::Rect>,
    ) {
        let ctx = ui.ctx();
        if let (Some(rect), JoystickSource::Mouse(speed)) = (picture, self.ports()[0])
            && self.streaming
            && self.focused
            && !self.mouse_active()
            && !egui::Popup::is_any_open(ctx)
        {
            let area = ui.interact(
                rect,
                ui.scope_id().with("1351-capture"),
                egui::Sense::click(),
            );
            if area.clicked()
                && let Some(pos) = area.interact_pointer_pos()
            {
                self.released_until_blur = false;
                self.update_focus(true);
                if self.host_captured() {
                    self.pointer.speed = speed;
                    self.pointer.last = Some(pos);
                }
            }
        }
        let active = self.mouse_active();
        if self.pointer.grabbed != active {
            self.pointer.grabbed = active;
            ctx.send_viewport_cmd(ViewportCommand::CursorGrab(if active {
                CursorGrab::Confined
            } else {
                CursorGrab::None
            }));
        }
        if let Some(pos) = self.pointer.last {
            ctx.set_cursor_icon(egui::CursorIcon::None);
            let window = ctx.content_rect();
            if !window.shrink(32.).contains(pos) && self.pointer.warp.is_none() {
                self.pointer.warp = Some(window.center());
                ctx.send_viewport_cmd(ViewportCommand::CursorPosition(window.center()));
            }
        }
    }
}
