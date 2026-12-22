//! Quitting the whole application: Cmd+Q, "Quit" in the Dock, logging out.
//!
//! **On macOS none of these closes the window.** The system asks the application's delegate
//! (`applicationShouldTerminate:`), and the one winit installs does not answer, so the process
//! ended there and then with the unsaved changes. The answer is added here: with something to
//! lose, no, and the window asks the same question as when it is closed ([`crate::confirm`]).
//!
//! Elsewhere quitting is closing the window, and nothing has to be added.

use std::sync::atomic::{AtomicBool, Ordering};

/// What the window and the system's question share. The system asks between two frames, when
/// nobody holds the [`crate::App`].
#[derive(Debug, Default)]
pub(crate) struct Quit {
    unsaved: AtomicBool,
    asked: AtomicBool,
}

impl Quit {
    /// The window tells, at the end of every frame, whether quitting now would lose something.
    pub(crate) fn note_unsaved(&self, unsaved: bool) {
        self.unsaved.store(unsaved, Ordering::Relaxed);
    }

    /// The system wants to quit. Returns whether it may. If not, the window is to ask.
    #[cfg_attr(
        not(any(test, target_os = "macos")),
        expect(dead_code, reason = "Only macOS asks the application")
    )]
    pub(crate) fn may_quit(&self) -> bool {
        let unsaved = self.unsaved.load(Ordering::Relaxed);
        if unsaved {
            self.asked.store(true, Ordering::Relaxed);
        }
        !unsaved
    }

    /// Whether the system wanted to quit since this was last looked at.
    pub(crate) fn take_asked(&self) -> bool {
        self.asked.swap(false, Ordering::Relaxed)
    }
}

/// Answers the system's question from now on. Called once the window exists.
#[cfg(target_os = "macos")]
pub(crate) fn install(quit: std::sync::Arc<Quit>, ctx: eframe::egui::Context) {
    macos::install(quit, ctx);
}

#[cfg(target_os = "macos")]
mod macos {
    use std::sync::{Arc, OnceLock};

    use eframe::egui;
    use objc2::runtime::{AnyClass, AnyObject, Imp, Sel};
    use objc2::{MainThreadMarker, ffi, sel};
    use objc2_app_kit::{NSApplication, NSApplicationTerminateReply};

    use super::Quit;

    static WINDOW: OnceLock<(Arc<Quit>, egui::Context)> = OnceLock::new();

    /// `applicationShouldTerminate:`
    extern "C-unwind" fn should_terminate(
        _delegate: &AnyObject,
        _command: Sel,
        _application: &AnyObject,
    ) -> NSApplicationTerminateReply {
        let Some((quit, ctx)) = WINDOW.get() else {
            return NSApplicationTerminateReply::TerminateNow;
        };
        if quit.may_quit() {
            return NSApplicationTerminateReply::TerminateNow;
        }
        // The question has to be seen, also when the window is in the Dock or hidden
        if let Some(main) = MainThreadMarker::new() {
            let app = NSApplication::sharedApplication(main);
            app.unhide(None);
            for window in app.windows().to_vec() {
                if window.isMiniaturized() {
                    window.deminiaturize(None);
                }
            }
            #[allow(deprecated, reason = "its replacement needs macOS 14")]
            app.activateIgnoringOtherApps(true);
        }
        ctx.request_repaint();
        NSApplicationTerminateReply::TerminateCancel
    }

    pub(super) fn install(quit: Arc<Quit>, ctx: egui::Context) {
        let Some(main) = MainThreadMarker::new() else {
            return;
        };
        let app = NSApplication::sharedApplication(main);
        let Some(delegate) = app.delegate() else {
            return;
        };
        if WINDOW.set((quit, ctx)).is_err() {
            return;
        }
        let object: &AnyObject = (*delegate).as_ref();
        let class: *const AnyClass = object.class();
        // SAFETY: the class is the live delegate's own. The function has the signature of
        // `applicationShouldTerminate:`, which the type string repeats: an `NSUInteger` returned
        // (Q), then the receiver (@), the selector (:) and the application (@). A class that
        // already answers is left as it is (`class_addMethod` then does nothing).
        unsafe {
            let answer = std::mem::transmute::<
                extern "C-unwind" fn(&AnyObject, Sel, &AnyObject) -> NSApplicationTerminateReply,
                Imp,
            >(should_terminate);
            ffi::class_addMethod(
                class.cast_mut(),
                sel!(applicationShouldTerminate:),
                answer,
                c"Q@:@".as_ptr(),
            );
        }
        // Set anew, in case the application remembers what its delegate answers
        app.setDelegate(None);
        app.setDelegate(Some(&delegate));
    }
}
