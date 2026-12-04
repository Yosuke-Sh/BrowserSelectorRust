//! URL rules tab, the rule dialog and the "test URL" box.

use super::{Shared, State, bind0, bind1, bind2};
use crate::ui::{RuleDialog, RuleRow, RulesData, SettingsWindow};
use bs_core::model::{UrlRule, now_utc};
use bs_core::{rules, settings_edit, url};
use slint::{ComponentHandle, ModelRc, SharedString, VecModel};

/// Rows, then the test result (the rules or browsers may just have changed).
pub fn refresh(ui: &SettingsWindow, st: &State) {
    let rows: Vec<RuleRow> = st
        .rules
        .iter()
        .map(|r| RuleRow {
            pattern: r.pattern.as_str().into(),
            browser: r.browser_name.as_str().into(),
            priority: r.priority,
            enabled: r.is_enabled,
        })
        .collect();
    let data = ui.global::<RulesData>();
    data.set_rows(ModelRc::new(VecModel::from(rows)));
    data.set_test_result(st.test_result(&data.get_test_url()).into());
}

pub fn hook(ui: &SettingsWindow, shared: &Shared) {
    let weak = ui.as_weak();
    let r = ui.global::<RulesData>();
    r.on_add(bind0(shared, &weak, |st, ui| st.open_rule_dialog(ui, None)));
    r.on_edit(bind1(shared, &weak, |st, ui, i: i32| {
        st.open_rule_dialog(ui, Some(i as usize));
    }));
    r.on_remove(bind1(shared, &weak, |st, ui, i: i32| {
        if (i as usize) < st.rules.len() {
            st.rules.remove(i as usize);
            refresh(ui, st);
            let last = st.rules.len() as i32 - 1;
            ui.global::<RulesData>().set_selected(i.min(last));
        }
    }));
    r.on_set_enabled(bind2(shared, &weak, |st, ui, i: i32, on: bool| {
        if let Some(rule) = st.rules.get_mut(i as usize) {
            rule.is_enabled = on;
            refresh(ui, st);
        }
    }));
    r.on_test_changed(bind1(shared, &weak, |st, ui, text: SharedString| {
        ui.global::<RulesData>()
            .set_test_result(st.test_result(&text).into());
    }));

    let d = ui.global::<RuleDialog>();
    d.on_accept(bind0(shared, &weak, |st, ui| st.accept_rule(ui)));
    d.on_cancel(bind0(shared, &weak, |st, ui| {
        st.editing_rule = None;
        ui.global::<RuleDialog>().set_open(false);
    }));
}

impl State {
    /// Which rule/browser would handle `text` (empty text: no message).
    fn test_result(&self, text: &str) -> String {
        let text = text.trim();
        if text.is_empty() {
            return String::new();
        }
        let url = url::add_protocol_if_needed(text);
        match rules::find_matching(&url, &self.rules, &self.browsers) {
            Some((rule, browser)) => self.i18n.format(
                "Settings.UrlRules.MatchFound",
                &[&format!("{} ({})", browser.name, rule.pattern)],
            ),
            None => self.i18n.get("Settings.UrlRules.NoMatchFound").to_owned(),
        }
    }

    fn open_rule_dialog(&mut self, ui: &SettingsWindow, index: Option<usize>) {
        let rule = match index {
            Some(i) => match self.rules.get(i) {
                Some(r) => r.clone(),
                None => return,
            },
            None => UrlRule::default(),
        };
        self.editing_rule = Some(index);
        let names: Vec<SharedString> = settings_edit::rule_targets(&self.browsers)
            .into_iter()
            .map(Into::into)
            .collect();
        let selected = self
            .browsers
            .iter()
            .position(|b| b.name.eq_ignore_ascii_case(&rule.browser_name))
            .map_or(i32::from(!names.is_empty()) - 1, |i| i as i32); // new rule: first browser

        let d = ui.global::<RuleDialog>();
        let title = self.i18n.get("Dialog.UrlRuleEdit.Title");
        d.set_title(title.into());
        d.set_pattern(rule.pattern.as_str().into());
        d.set_browsers(ModelRc::new(VecModel::from(names)));
        d.set_browser_index(selected);
        d.set_priority(rule.priority);
        d.set_enabled(rule.is_enabled);
        d.set_description(rule.description.as_str().into());
        d.set_error("".into());
        d.set_open(true);
    }

    fn accept_rule(&mut self, ui: &SettingsWindow) {
        let Some(editing) = self.editing_rule else {
            return;
        };
        let d = ui.global::<RuleDialog>();
        let mut rule = editing
            .and_then(|i| self.rules.get(i).cloned())
            .unwrap_or_default();
        rule.pattern = d.get_pattern().trim().to_owned();
        rule.browser_name = usize::try_from(d.get_browser_index())
            .ok()
            .and_then(|i| self.browsers.get(i))
            .map(|b| b.name.clone())
            .unwrap_or_default();
        rule.priority = d.get_priority();
        rule.is_enabled = d.get_enabled();
        rule.description = d.get_description().trim().to_owned();
        rule.updated_at = now_utc();

        if let Err(problem) = settings_edit::validate_rule(&rule) {
            d.set_error(self.i18n.get(problem.key()).into());
            return;
        }
        let selected = match editing {
            Some(i) => {
                self.rules[i] = rule;
                i
            }
            None => {
                self.rules.push(rule);
                self.rules.len() - 1
            }
        };
        self.editing_rule = None;
        d.set_open(false);
        refresh(ui, self);
        ui.global::<RulesData>().set_selected(selected as i32);
    }
}
