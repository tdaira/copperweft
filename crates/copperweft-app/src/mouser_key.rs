use copperweft_i18n::tr;
use eframe::egui;
use std::sync::mpsc;

pub(crate) fn valid(key: &str) -> bool {
    !key.is_empty()
        && key.len() <= 128
        && key.bytes().all(|b| b.is_ascii_alphanumeric() || b == b'-')
}
pub(crate) fn valid_credentials(id: &str, account: &str, secret: &str) -> bool {
    [id, account].iter().all(|id| {
        !id.is_empty()
            && id.len() <= 256
            && id
                .bytes()
                .all(|b| b.is_ascii_alphanumeric() || b"-_.".contains(&b))
    }) && !secret.is_empty()
        && secret.len() <= 512
        && secret.bytes().all(|b| b.is_ascii_graphic())
}
#[derive(Clone, Copy, Default, PartialEq)]
pub(crate) enum Supplier {
    #[default]
    Mouser,
    DigiKey,
}
impl Supplier {
    pub(crate) fn name(self) -> &'static str {
        match self {
            Self::Mouser => "Mouser",
            Self::DigiKey => "DigiKey",
        }
    }
    pub(crate) fn settings(self) -> &'static str {
        match self {
            Self::Mouser => tr!("Mouser API settings"),
            Self::DigiKey => tr!("DigiKey API settings"),
        }
    }
}
#[derive(Default)]
pub(crate) struct Input {
    id: String,
    account: String,
    secret: String,
}
impl Input {
    pub(crate) fn field(&mut self, ui: &mut egui::Ui, supplier: Supplier, settings: bool) -> bool {
        let width = if settings {
            360.
        } else if supplier == Supplier::Mouser {
            165.
        } else {
            98.
        };
        let mut field = |value: &mut String, label: &str| {
            if settings {
                ui.label(format!("{label} *"));
            }
            ui.add(
                egui::TextEdit::singleline(value)
                    .id_salt((settings, label))
                    .password(true)
                    .hint_text(label)
                    .desired_width(width),
            )
            .on_hover_text(label)
            .changed()
        };
        if supplier == Supplier::Mouser {
            return field(&mut self.secret, "Mouser Search API key");
        }
        let mut changed = field(&mut self.id, "Client ID");
        changed |= field(&mut self.secret, "Client Secret");
        changed |= field(&mut self.account, "Account ID");
        changed
    }
    pub(crate) fn empty(&self) -> bool {
        self.account.trim().is_empty() && self.id.trim().is_empty() && self.secret.trim().is_empty()
    }
    pub(crate) fn value(&self, supplier: Supplier) -> Option<String> {
        let secret = self.secret.trim();
        let id = self.id.trim();
        let account = self.account.trim();
        match supplier {
            Supplier::Mouser => valid(secret).then(|| secret.into()),
            Supplier::DigiKey => {
                valid_credentials(id, account, secret).then(|| format!("{id}:{account}:{secret}"))
            }
        }
    }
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
    supplier: Supplier,
    draft: Input,
    confirm: bool,
    pending: Option<mpsc::Receiver<Outcome>>,
    notice: Option<&'static str>,
    #[cfg(test)]
    store: Option<std::sync::Arc<keyring::Entry>>,
}
impl Vault {
    pub(crate) fn new(supplier: Supplier) -> Self {
        Self {
            supplier,
            ..Default::default()
        }
    }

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
        #[cfg(not(test))]
        let service = match self.supplier {
            Supplier::Mouser => "com.github.tdaira.copperweft.mouser",
            Supplier::DigiKey => "com.github.tdaira.copperweft.digikey",
        };
        std::thread::spawn(move || {
            #[cfg(test)]
            let result = perform(&entry, action);
            #[cfg(all(
                not(test),
                any(target_os = "linux", target_os = "macos", target_os = "windows")
            ))]
            let result = keyring::Entry::new(service, "search-api")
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
    /// CLI callers have no UI event loop. Never print OS diagnostics or secrets.
    pub(crate) fn saved_key(&mut self) -> Result<String, &'static str> {
        self.load();
        let Some(rx) = self.pending.take() else {
            return Err("store_unavailable");
        };
        match rx.recv_timeout(std::time::Duration::from_secs(90)) {
            Ok(Outcome::Key(key)) => Ok(key),
            Ok(Outcome::Missing) => Err("missing_credentials"),
            Err(mpsc::RecvTimeoutError::Timeout) => Err("store_timeout"),
            _ => Err("store_unavailable"),
        }
    }
    pub(crate) fn open(&mut self) {
        self.settings = true;
        self.clear_notice();
    }
    pub(crate) fn clear_notice(&mut self) {
        self.notice = None;
    }
    pub(crate) fn poll(&mut self, ui: &egui::Ui, temporary: &mut Input) -> Option<String> {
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
            *temporary = Input::default();
            self.draft = Input::default();
        }
        self.notice = Some(match outcome {
            Outcome::Key(key) => return Some(key),
            Outcome::Saved => tr!("API key saved"),
            Outcome::Deleted => tr!("API key deleted"),
            Outcome::Missing => tr!("No saved key. Enter API credentials."),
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
        ui.heading(self.supplier.settings());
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
                if self.draft.field(ui, self.supplier, true) {
                    self.clear_notice();
                }
                ui.horizontal_wrapped(|ui| {
                    let value = self.draft.value(self.supplier);
                    if ui
                        .add_enabled(value.is_some(), crate::theme::primary(tr!("Save API key")))
                        .clicked()
                        && let Some(key) = value
                    {
                        self.run(Action::Save(key));
                    }
                    if ui.button(tr!("Delete saved key")).clicked() {
                        self.confirm = true;
                        self.clear_notice();
                    }
                    if ui.button(tr!("Back to estimate")).clicked() {
                        self.draft = Input::default();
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
