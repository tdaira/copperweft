use copperweft_i18n::tr;
use eframe::egui;
use std::sync::mpsc;

pub(crate) fn valid(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 128
        && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}
enum Action {
    Save(String),
    Load,
    Delete,
}
enum Outcome {
    Saved,
    Key(String),
    Deleted,
    Missing,
    Unavailable,
}
fn perform(entry: &keyring::Entry, action: Action) -> Outcome {
    let result = match action {
        Action::Save(key) => entry.set_password(&key).map(|()| Outcome::Saved),
        Action::Load => entry.get_password().map(Outcome::Key),
        Action::Delete => entry.delete_credential().map(|()| Outcome::Deleted),
    };
    match result {
        Ok(value) => value,
        Err(keyring::Error::NoEntry) => Outcome::Missing,
        Err(_) => Outcome::Unavailable,
    }
}

#[derive(Default)]
pub(crate) struct Vault {
    pub(crate) settings: bool,
    draft: String,
    confirm: bool,
    pending: Option<mpsc::Receiver<Outcome>>,
    notice: Option<&'static str>,
    #[cfg(test)]
    store: Option<std::sync::Arc<keyring::Entry>>,
}
impl Vault {
    fn run(&mut self, action: Action) {
        self.clear_notice();
        self.confirm = false;
        let (tx, rx) = mpsc::channel();
        self.pending = Some(rx);
        #[cfg(test)]
        let entry = self
            .store
            .get_or_insert_with(|| {
                std::sync::Arc::new(keyring::Entry::new_with_credential(
                    keyring::mock::default_credential_builder()
                        .build(None, "test", "user")
                        .unwrap(),
                ))
            })
            .clone();
        std::thread::spawn(move || {
            #[cfg(test)]
            let result = perform(&entry, action);
            #[cfg(all(
                not(test),
                any(target_os = "linux", target_os = "macos", target_os = "windows")
            ))]
            let result = keyring::Entry::new("com.github.tdaira.copperweft.mouser", "search-api")
                .map_or(Outcome::Unavailable, |entry| perform(&entry, action));
            #[cfg(not(any(
                test,
                target_os = "linux",
                target_os = "macos",
                target_os = "windows"
            )))]
            let result = Outcome::Unavailable;
            let _ = tx.send(result);
        });
    }
    pub(crate) fn busy(&self) -> bool {
        self.pending.is_some()
    }
    pub(crate) fn load(&mut self) {
        self.run(Action::Load);
    }
    pub(crate) fn open(&mut self) {
        self.settings = true;
        self.clear_notice();
    }
    pub(crate) fn clear_notice(&mut self) {
        self.notice = None;
    }
    pub(crate) fn poll(&mut self, ui: &egui::Ui, temporary: &mut String) -> Option<String> {
        let outcome = match self.pending.as_ref()?.try_recv() {
            Ok(v) => v,
            Err(mpsc::TryRecvError::Empty) => {
                ui.ctx()
                    .request_repaint_after(std::time::Duration::from_millis(80));
                return None;
            }
            Err(mpsc::TryRecvError::Disconnected) => Outcome::Unavailable,
        };
        self.pending = None;
        if matches!(outcome, Outcome::Saved | Outcome::Deleted) {
            temporary.clear();
            self.draft.clear();
        }
        self.notice = Some(match outcome {
            Outcome::Key(key) => return Some(key),
            Outcome::Saved => tr!("API key saved"),
            Outcome::Deleted => tr!("API key deleted"),
            Outcome::Missing => tr!("No saved key. Enter a Mouser Search API key."),
            Outcome::Unavailable => {
                tr!("Credential store unavailable. Enter a temporary key in the estimate.")
            }
        });
        None
    }
    pub(crate) fn status(&self, ui: &mut egui::Ui) {
        if self.busy() {
            ui.spinner();
        }
        if let Some(msg) = self.notice {
            ui.label(msg);
        }
    }
    pub(crate) fn show(&mut self, ui: &mut egui::Ui) {
        ui.heading(tr!("Mouser API settings"));
        crate::theme::hint(
            ui,
            tr!("Save or replace the key in your OS credential store for all projects."),
        );
        ui.add_enabled_ui(!self.busy(), |ui| {
            if self.confirm {
                ui.label(tr!("Delete the key for all projects?"));
                ui.horizontal(|ui| {
                    if ui.button(tr!("Delete")).clicked() {
                        self.run(Action::Delete);
                    }
                    if ui.button(tr!("Cancel")).clicked() {
                        self.confirm = false;
                    }
                });
            } else {
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut self.draft)
                            .password(true)
                            .hint_text("Mouser Search API key")
                            .desired_width(360.),
                    )
                    .changed()
                {
                    self.clear_notice();
                }
                ui.horizontal_wrapped(|ui| {
                    if ui
                        .add_enabled(
                            valid(self.draft.trim()),
                            crate::theme::primary(tr!("Save API key")),
                        )
                        .clicked()
                    {
                        self.run(Action::Save(self.draft.trim().to_owned()));
                    }
                    if ui.button(tr!("Delete saved key")).clicked() {
                        self.confirm = true;
                        self.clear_notice();
                    }
                    if ui.button(tr!("Back to estimate")).clicked() {
                        self.draft.clear();
                        self.settings = false;
                        self.clear_notice();
                    }
                });
            }
        });
        self.status(ui);
    }
}

#[test]
fn mouser_store_roundtrip() {
    let entry = keyring::Entry::new_with_credential(
        keyring::mock::default_credential_builder()
            .build(None, "test", "user")
            .unwrap(),
    );
    for token in ["first", "replacement"] {
        assert!(matches!(
            perform(&entry, Action::Save(token.into())),
            Outcome::Saved
        ));
        assert!(matches!(perform(&entry,Action::Load),Outcome::Key(v) if v==token));
    }
    assert!(matches!(perform(&entry, Action::Delete), Outcome::Deleted));
    assert!(matches!(perform(&entry, Action::Load), Outcome::Missing));
}
