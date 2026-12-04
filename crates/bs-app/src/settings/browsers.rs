//! Browsers tab and the browser / icon dialogs.

use super::{Shared, State, bind0, bind1, bind2, pick_file, with};
use crate::picker::load_icon;
use crate::ui::{BrowserDialog, BrowserRow, BrowsersData, IconDialog, SettingsWindow};
use bs_core::model::Browser;
use bs_core::settings_edit;
use slint::{ComponentHandle, ModelRc, VecModel};
use std::path::Path;

/// Most icons the picker dialog extracts (big dlls have thousands).
const MAX_ICONS: u32 = 256;

/// File the icons come from: the icon path, else the executable.
fn icon_file(icon_path: &str, exe: &str) -> String {
    let icon_path = icon_path.trim();
    if icon_path.is_empty() { exe } else { icon_path }
        .trim()
        .to_owned()
}

pub fn refresh(ui: &SettingsWindow, st: &State) {
    let rows: Vec<BrowserRow> = st
        .browsers
        .iter()
        .map(|b| BrowserRow {
            name: b.name.as_str().into(),
            path: b.executable_path.as_str().into(),
            icon: load_icon(&icon_file(&b.icon_path, &b.executable_path), b.icon_index),
            enabled: b.is_enabled,
            is_default: b.is_default,
        })
        .collect();
    ui.global::<BrowsersData>()
        .set_rows(ModelRc::new(VecModel::from(rows)));
}

pub fn hook(ui: &SettingsWindow, shared: &Shared) {
    let weak = ui.as_weak();
    let b = ui.global::<BrowsersData>();
    b.on_add(bind0(shared, &weak, |st, ui| {
        st.open_browser_dialog(ui, None)
    }));
    b.on_edit(bind1(shared, &weak, |st, ui, i: i32| {
        st.open_browser_dialog(ui, Some(i as usize));
    }));
    b.on_duplicate(bind1(shared, &weak, |st, ui, i: i32| {
        if let Some(src) = st.browsers.get(i as usize) {
            let copy = settings_edit::duplicate(src);
            st.browsers.insert(i as usize + 1, copy);
            settings_edit::renumber(&mut st.browsers);
            refresh(ui, st);
            ui.global::<BrowsersData>().set_selected(i + 1);
        }
    }));
    b.on_remove(bind1(shared, &weak, |st, ui, i: i32| {
        if (i as usize) < st.browsers.len() {
            st.browsers.remove(i as usize);
            settings_edit::renumber(&mut st.browsers);
            refresh(ui, st);
            let last = st.browsers.len() as i32 - 1;
            ui.global::<BrowsersData>().set_selected(i.min(last));
        }
    }));
    b.on_move(bind2(shared, &weak, |st, ui, i: i32, delta: i32| {
        if let Some(to) = settings_edit::move_item(&mut st.browsers, i as usize, delta as isize) {
            settings_edit::renumber(&mut st.browsers);
            refresh(ui, st);
            ui.global::<BrowsersData>().set_selected(to as i32);
        }
    }));
    b.on_set_default(bind1(shared, &weak, |st, ui, i: i32| {
        settings_edit::set_default(&mut st.browsers, i as usize);
        refresh(ui, st);
    }));
    b.on_set_enabled(bind2(shared, &weak, |st, ui, i: i32, on: bool| {
        if let Some(b) = st.browsers.get_mut(i as usize) {
            b.is_enabled = on;
            refresh(ui, st);
        }
    }));
    b.on_redetect(bind0(shared, &weak, |st, ui| {
        let added =
            settings_edit::merge_detected(&mut st.browsers, bs_win::registry::detect_browsers());
        let message = st.i18n.format("Settings.Browser.RedetectResult", &[&added]);
        refresh(ui, st);
        ui.global::<BrowsersData>().set_status(message.into());
    }));

    let d = ui.global::<BrowserDialog>();
    d.on_accept(bind0(shared, &weak, |st, ui| st.accept_browser(ui)));
    d.on_cancel(bind0(shared, &weak, |st, ui| {
        st.editing_browser = None;
        ui.global::<BrowserDialog>().set_open(false);
    }));
    d.on_preview_changed(bind0(shared, &weak, |_, ui| update_preview(ui)));
    d.on_pick_icon(bind0(shared, &weak, |st, ui| {
        let d = ui.global::<BrowserDialog>();
        let file = icon_file(&d.get_icon_path(), &d.get_path());
        st.load_icons(ui, &file);
    }));
    {
        let (s, w) = (shared.clone(), weak.clone());
        d.on_browse(move || {
            let Some(ui) = w.upgrade() else { return };
            let title = s
                .borrow()
                .i18n
                .get("Dialog.BrowserEdit.SelectExecutableFile")
                .to_owned();
            let Some(path) = pick_file(
                &ui,
                &title,
                &[("Executables", "*.exe"), ("All files", "*.*")],
            ) else {
                return;
            };
            let d = ui.global::<BrowserDialog>();
            if d.get_name().trim().is_empty() {
                let stem = Path::new(&path)
                    .file_stem()
                    .map(|s| s.to_string_lossy().into_owned());
                d.set_name(stem.unwrap_or_default().into());
            }
            d.set_path(path.into());
            update_preview(&ui);
        });
    }

    let i = ui.global::<IconDialog>();
    i.on_accept(bind0(shared, &weak, |st, ui| st.accept_icon(ui)));
    i.on_cancel(bind0(shared, &weak, |_, ui| {
        ui.global::<IconDialog>().set_open(false)
    }));
    {
        let (s, w) = (shared.clone(), weak.clone());
        i.on_browse(move || {
            let Some(ui) = w.upgrade() else { return };
            let title = s.borrow().i18n.get("Dialog.IconSelection.Title").to_owned();
            let filters = [("Icons", "*.exe;*.dll;*.ico"), ("All files", "*.*")];
            if let Some(file) = pick_file(&ui, &title, &filters) {
                with(&s, &w, |st, ui| st.load_icons(ui, &file));
            }
        });
    }
}

/// Redraws the small icon in the dialog from the current fields.
fn update_preview(ui: &SettingsWindow) {
    let d = ui.global::<BrowserDialog>();
    let file = icon_file(&d.get_icon_path(), &d.get_path());
    d.set_preview(load_icon(&file, d.get_icon_index()));
}

impl State {
    /// Opens the dialog to add (`None`) or edit a browser.
    fn open_browser_dialog(&mut self, ui: &SettingsWindow, index: Option<usize>) {
        let b = match index {
            Some(i) => match self.browsers.get(i) {
                Some(b) => b.clone(),
                None => return,
            },
            None => Browser::default(),
        };
        self.editing_browser = Some(index);
        let d = ui.global::<BrowserDialog>();
        let title = if index.is_some() {
            "Dialog.BrowserEdit.EditTitle"
        } else {
            "Dialog.BrowserEdit.AddTitle"
        };
        d.set_title(self.i18n.get(title).into());
        d.set_name(b.name.as_str().into());
        d.set_path(b.executable_path.as_str().into());
        d.set_arguments(b.arguments.as_str().into());
        d.set_icon_path(b.icon_path.as_str().into());
        d.set_icon_index(b.icon_index);
        d.set_hotkey(b.hotkey.as_str().into());
        d.set_enabled(b.is_enabled);
        d.set_error("".into());
        update_preview(ui);
        d.set_open(true);
    }

    fn accept_browser(&mut self, ui: &SettingsWindow) {
        let Some(editing) = self.editing_browser else {
            return;
        };
        let d = ui.global::<BrowserDialog>();
        let mut b = editing
            .and_then(|i| self.browsers.get(i).cloned())
            .unwrap_or_default();
        b.name = d.get_name().trim().to_owned();
        b.executable_path = d.get_path().trim().to_owned();
        b.arguments = d.get_arguments().trim().to_owned();
        b.icon_path = d.get_icon_path().trim().to_owned();
        b.icon_index = d.get_icon_index();
        b.hotkey = d.get_hotkey().trim().to_owned();
        b.is_enabled = d.get_enabled();

        let problem = settings_edit::validate_browser(&b, |p| Path::new(p).is_file())
            .err()
            .or_else(|| {
                settings_edit::is_duplicate(&self.browsers, &b, editing)
                    .then_some(settings_edit::Invalid::DuplicateBrowser)
            });
        if let Some(p) = problem {
            d.set_error(self.i18n.get(p.key()).into());
            return;
        }

        let selected = match editing {
            Some(i) => {
                self.browsers[i] = b;
                i
            }
            None => {
                self.browsers.push(b);
                self.browsers.len() - 1
            }
        };
        settings_edit::renumber(&mut self.browsers);
        self.editing_browser = None;
        d.set_open(false);
        refresh(ui, self);
        ui.global::<BrowsersData>().set_selected(selected as i32);
        // Rules refer to browsers by name; keep the rule dialog's choices current.
        super::rules::refresh(ui, self);
    }

    /// Fills and opens the icon dialog with the icons of `file`.
    fn load_icons(&mut self, ui: &SettingsWindow, file: &str) {
        let count = bs_win::icon::count(file).min(MAX_ICONS);
        let icons: Vec<slint::Image> = (0..count as i32).map(|i| load_icon(file, i)).collect();
        let d = ui.global::<IconDialog>();
        let current = ui.global::<BrowserDialog>().get_icon_index();
        d.set_selected(
            if (current as u32) < count
                && file
                    == icon_file(
                        &ui.global::<BrowserDialog>().get_icon_path(),
                        &ui.global::<BrowserDialog>().get_path(),
                    )
            {
                current
            } else {
                -1
            },
        );
        d.set_icons(ModelRc::new(VecModel::from(icons)));
        d.set_source(file.into());
        self.icon_source = file.to_owned();
        d.set_open(true);
    }

    fn accept_icon(&mut self, ui: &SettingsWindow) {
        let icons = ui.global::<IconDialog>();
        let selected = icons.get_selected();
        if selected >= 0 {
            let d = ui.global::<BrowserDialog>();
            d.set_icon_index(selected);
            let is_exe = self.icon_source.eq_ignore_ascii_case(d.get_path().trim());
            d.set_icon_path(if is_exe {
                "".into()
            } else {
                self.icon_source.as_str().into()
            });
            update_preview(ui);
        }
        icons.set_open(false);
    }
}
