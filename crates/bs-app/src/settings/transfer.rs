//! Export and import of the settings as one file (`bs_core::bundle` does the checking).

use super::{Shared, State, browsers, forms, load_or_default, rules};
use crate::picker;
use crate::ui::{ImportDialog, ImportRow, SettingsWindow};
use bs_core::bundle::{self, Bundle, BundleError};
use bs_core::i18n::I18n;
use bs_core::model::AppSettings;
use slint::{ComponentHandle, ModelRc, VecModel};
use std::io::Read;
use std::path::Path;

const FILE_NAME: &str = "BrowserSelector-settings.json";
const FILTERS: [(&str, &str); 2] = [("JSON", "*.json"), ("All files", "*.*")];

pub fn hook(ui: &SettingsWindow, shared: &Shared) {
    // The native dialogs run their own message loop: the state is not borrowed around them.
    let (s, w) = (shared.clone(), ui.as_weak());
    ui.on_export_settings(move || {
        let Some(ui) = w.upgrade() else { return };
        let title = s
            .borrow()
            .i18n
            .get("Settings.Transfer.ExportTitle")
            .to_owned();
        let owner = picker::native_hwnd(ui.window()).unwrap_or(0);
        if let Some(path) = bs_win::file_dialog::save_file(owner, &title, &FILTERS, FILE_NAME) {
            s.borrow().export(&ui, &path);
        }
    });

    let (s, w) = (shared.clone(), ui.as_weak());
    ui.on_import_settings(move || {
        let Some(ui) = w.upgrade() else { return };
        let title = s
            .borrow()
            .i18n
            .get("Settings.Transfer.ImportTitle")
            .to_owned();
        if let Some(path) = super::pick_file(&ui, &title, &FILTERS) {
            s.borrow_mut().review_import(&ui, Path::new(&path));
        }
    });

    let d = ui.global::<ImportDialog>();
    d.on_accept(super::bind0(shared, &ui.as_weak(), |st, ui| {
        st.apply_import(ui)
    }));
    d.on_cancel(super::bind0(shared, &ui.as_weak(), |st, ui| {
        st.importing = None;
        ui.global::<ImportDialog>().set_open(false);
    }));
}

/// Reads at most one byte more than the limit, so a huge file is not loaded.
fn read_bundle(path: &Path) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    std::fs::File::open(path)?
        .take(bundle::MAX_BYTES + 1)
        .read_to_end(&mut bytes)?;
    Ok(bytes)
}

fn describe(i18n: &I18n, e: &BundleError) -> String {
    match e {
        BundleError::TooLarge => i18n.get("Settings.Transfer.TooLarge").to_owned(),
        BundleError::NotSettings => i18n.get("Settings.Transfer.NotSettings").to_owned(),
        BundleError::Newer(v) => i18n.format("Settings.Transfer.Newer", &[v]),
        BundleError::MissingBrowser { pattern, browser } => {
            i18n.format("Settings.Transfer.MissingBrowser", &[pattern, browser])
        }
        BundleError::Invalid(what) => i18n.format("Settings.Transfer.Invalid", &[what]),
    }
}

/// Footer message: an error, or a note.
fn report(ui: &SettingsWindow, result: Result<String, String>) {
    let (error, notice) = match result {
        Ok(notice) => (String::new(), notice),
        Err(error) => (error, String::new()),
    };
    ui.set_error(error.into());
    ui.set_notice(notice.into());
}

/// Every program the imported settings can start, with its arguments and icon source.
fn review_rows(i18n: &I18n, b: &Bundle) -> Vec<ImportRow> {
    let row = |label: &str, value: String| ImportRow {
        label: label.into(),
        value: value.into(),
    };
    let mut rows = Vec::new();
    for (i, browser) in b.browsers.iter().enumerate() {
        let mut name = browser.name.clone();
        if !browser.is_enabled {
            name = format!("{name} {}", i18n.get("Dialog.Import.Disabled"));
        }
        rows.push(row(&format!("#{}", i + 1), String::new()));
        rows.push(row(i18n.get("Dialog.Import.Name"), name));
        rows.push(row(
            i18n.get("Dialog.Import.Program"),
            browser.executable_path.clone(),
        ));
        for (key, value) in [
            ("Dialog.Import.Arguments", &browser.arguments),
            ("Dialog.Import.Icon", &browser.icon_path),
        ] {
            if !value.is_empty() {
                rows.push(row(i18n.get(key), value.clone()));
            }
        }
    }
    rows
}

impl State {
    fn export(&self, ui: &SettingsWindow, path: &Path) {
        let result = bundle::export(&self.store)
            .map_err(|e| describe(&self.i18n, &e))
            .and_then(|text| std::fs::write(path, text).map_err(|e| e.to_string()));
        match &result {
            Ok(()) => log::info!("settings exported"),
            Err(_) => log::warn!("settings export failed"),
        }
        report(
            ui,
            result
                .map(|()| self.i18n.get("Settings.Transfer.Exported").to_owned())
                .map_err(|e| self.i18n.format("Settings.Transfer.ExportFailed", &[&e])),
        );
    }

    /// Validates the whole file, then asks. Nothing is written here.
    fn review_import(&mut self, ui: &SettingsWindow, path: &Path) {
        let parsed = read_bundle(path)
            .map_err(|e| e.to_string())
            .and_then(|bytes| Bundle::parse(&bytes).map_err(|e| describe(&self.i18n, &e)));
        let parsed = match parsed {
            Ok(bundle) => bundle,
            Err(e) => {
                // Not the reason: it can quote a rule pattern.
                log::warn!("settings import refused");
                let message = self.i18n.format("Settings.Transfer.ImportFailed", &[&e]);
                return report(ui, Err(message));
            }
        };
        report(ui, Ok(String::new()));
        let d = ui.global::<ImportDialog>();
        d.set_source(path.to_string_lossy().as_ref().into());
        d.set_rows(ModelRc::new(VecModel::from(review_rows(
            &self.i18n, &parsed,
        ))));
        d.set_summary(
            self.i18n
                .format(
                    "Dialog.Import.Summary",
                    &[
                        &parsed.browsers.len(),
                        &parsed.rules.len(),
                        &parsed.app.default_delay.max(0),
                    ],
                )
                .into(),
        );
        d.set_scroll(0.0);
        // The bundle that was shown is the one applied, even if the file changes meanwhile.
        self.importing = Some(parsed);
        d.set_open(true);
    }

    fn apply_import(&mut self, ui: &SettingsWindow) {
        ui.global::<ImportDialog>().set_open(false);
        let Some(parsed) = self.importing.take() else {
            return;
        };
        match bundle::apply(&self.store, &parsed) {
            Ok(()) => {
                log::info!("settings imported");
                let restart = self.reload(ui);
                let backup = self.store.dir().join(bundle::BACKUP_DIR);
                let mut note = self
                    .i18n
                    .format("Settings.Transfer.Imported", &[&backup.display()]);
                if restart {
                    note = format!(
                        "{note} {}",
                        self.i18n.get("Settings.RestartRequiredMessage")
                    );
                }
                report(ui, Ok(note));
            }
            Err(e) => {
                log::warn!(
                    "settings import failed (restored: {}): {}",
                    e.restored,
                    e.cause
                );
                self.reload(ui);
                let state = if e.restored {
                    self.i18n.get("Settings.Transfer.Restored").to_owned()
                } else {
                    self.i18n
                        .format("Settings.Transfer.NotRestored", &[&e.backup.display()])
                };
                let message = self
                    .i18n
                    .format("Settings.Transfer.ImportFailed", &[&e.cause]);
                report(ui, Err(format!("{message} {state}")));
            }
        }
    }

    /// Shows what is now on disk, so that a later Save does not put the old values back.
    /// True if a changed setting needs a restart.
    fn reload(&mut self, ui: &SettingsWindow) -> bool {
        let app: AppSettings = load_or_default(&self.store);
        let restart = app.always_resident_in_tray != self.app.always_resident_in_tray
            || app.language != self.app.language;
        self.app = app;
        self.visual = load_or_default(&self.store);
        self.log = load_or_default(&self.store);
        self.rules = load_or_default(&self.store);
        self.browsers = self.store.load_browsers().unwrap_or_default();
        forms::load(ui, self);
        browsers::refresh(ui, self);
        rules::refresh(ui, self);
        restart
    }
}
