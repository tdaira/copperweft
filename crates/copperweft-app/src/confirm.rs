//! The questions asked before work is lost: closing the window with unsaved changes, and going back
//! to before the AI was asked.
//!
//! The dialogs stand in front of everything else (a modal), and the editing keys do nothing meanwhile.
//! Esc, or a press outside, is always the answer that loses nothing.

use copperweft_i18n::tr;
use eframe::egui;

use crate::{App, theme};

/// How wide the text of a question may get.
const WIDTH: f32 = 400.0;

impl App {
    /// Whether one of the questions is on screen.
    pub(crate) fn asking(&self) -> bool {
        self.confirm_close || self.confirm_revert || self.ai.prompt_save
    }

    /// The window is about to close, or the application to quit ([`crate::quit`]). **With
    /// unsaved changes it stays open, and asks.**
    pub(crate) fn guard_close(&mut self, ctx: &egui::Context) {
        let closing = ctx.input(|input| input.viewport().close_requested());
        let quitting = self.quit.take_asked();
        if !(closing || quitting) || self.close_allowed {
            return;
        }
        if self.is_modified() {
            if closing {
                ctx.send_viewport_cmd(egui::ViewportCommand::CancelClose);
            }
            self.confirm_close = true;
        } else if quitting {
            // Nothing is left to lose since the system was told to wait
            self.close_window(ctx);
        }
    }

    pub(crate) fn confirm_dialogs(&mut self, ctx: &egui::Context) {
        if self.confirm_close {
            self.close_question(ctx);
        } else if self.confirm_revert {
            self.revert_question(ctx);
        } else if self.ai.prompt_save {
            self.ai_save_question(ctx);
        }
    }

    fn ai_save_question(&mut self, ctx: &egui::Context) {
        let (mut save, mut cancel) = (false, false);
        let shown = egui::Modal::new("save-before-ai".into()).show(ctx, |ui| {
            ui.set_max_width(WIDTH);
            ui.label(tr!(
                "Save under a name first (the AI rewrites the saved project)"
            ));
            ui.horizontal_wrapped(|ui| {
                save = ui.add(theme::primary(tr!("Save as"))).clicked();
                cancel = ui.button(tr!("Cancel")).clicked();
            });
        });
        if save || cancel || shown.should_close() {
            self.ai.prompt_save = false;
        }
        if save {
            self.ask_save_as();
        }
    }

    fn close_question(&mut self, ctx: &egui::Context) {
        let (mut save, mut discard, mut stay) = (false, false, false);
        let shown = egui::Modal::new("confirm-close".into()).show(ctx, |ui| {
            ui.set_max_width(WIDTH);
            ui.label(tr!("There are unsaved changes. Save them before closing?"));
            ui.horizontal_wrapped(|ui| {
                save = ui.add(theme::primary(tr!("Save and close"))).clicked();
                discard = ui.button(tr!("Discard and close")).clicked();
                stay = ui.button(tr!("Cancel")).clicked();
            });
        });
        if save {
            self.confirm_close = false;
            self.save();
            // Not saved (cancelled, or the disk refused): the window stays, and the status says why
            if !self.save_failed && !self.is_modified() {
                self.close_window(ctx);
            }
        } else if discard {
            self.confirm_close = false;
            self.close_window(ctx);
        } else if stay || shown.should_close() {
            self.confirm_close = false;
        }
    }

    fn close_window(&mut self, ctx: &egui::Context) {
        self.close_allowed = true;
        ctx.send_viewport_cmd(egui::ViewportCommand::Close);
    }

    fn revert_question(&mut self, ctx: &egui::Context) {
        let (mut go, mut stay) = (false, false);
        let shown = egui::Modal::new("confirm-revert".into()).show(ctx, |ui| {
            ui.set_max_width(WIDTH);
            ui.label(tr!(
                "Revert to the state just before the AI was last asked. Changes you \
                 made by hand after that are reverted too"
            ));
            ui.colored_label(theme::WARN, tr!("This cannot be undone."));
            ui.horizontal_wrapped(|ui| {
                go = ui.button(tr!("Discard and revert")).clicked();
                stay = ui.add(theme::primary(tr!("Cancel"))).clicked();
            });
        });
        if go {
            self.confirm_revert = false;
            self.ai_revert();
        } else if stay || shown.should_close() {
            self.confirm_revert = false;
        }
    }
}
