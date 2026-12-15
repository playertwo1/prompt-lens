use super::*;
use gpui::Context;
use promptlens_core::rules::{Rule, Structure, project_scope};
use promptlens_core::storage::new_id;

impl AppState {
    // ------------------------------------------------------------------------------------
    // Regras e estruturas
    // ------------------------------------------------------------------------------------

    /// Grava uma regra (nova ou existente). `project_only` vale só para o projeto atual.
    pub fn save_rule(
        &mut self,
        id: Option<String>,
        text: String,
        project_only: bool,
        cx: &mut Context<Self>,
    ) {
        let scope = if project_only {
            self.project_key()
                .map(|k| project_scope(&k))
                .unwrap_or_default()
        } else {
            String::new()
        };
        let mut rules = self.rules.clone();
        match id
            .as_ref()
            .and_then(|id| rules.iter_mut().find(|r| &r.id == id))
        {
            Some(rule) => {
                rule.text = text;
                rule.scope = scope;
            }
            None => rules.push(Rule {
                id: new_id(),
                text,
                scope,
                enabled: true,
            }),
        }
        self.persist_rules(rules, cx);
    }

    pub fn delete_rule(&mut self, id: &str, cx: &mut Context<Self>) {
        let rules: Vec<Rule> = self.rules.iter().filter(|r| r.id != id).cloned().collect();
        self.persist_rules(rules, cx);
    }

    pub fn toggle_rule(&mut self, id: &str, cx: &mut Context<Self>) {
        let mut rules = self.rules.clone();
        if let Some(r) = rules.iter_mut().find(|r| r.id == id) {
            r.enabled = !r.enabled;
        }
        self.persist_rules(rules, cx);
    }

    pub(super) fn persist_rules(&mut self, rules: Vec<Rule>, cx: &mut Context<Self>) {
        self.rules = rules.clone();
        self.persist_and_sync(SyncDomain::Rules, cx, move |b| b.storage.save_rules(rules));
    }

    pub fn save_structure(
        &mut self,
        id: Option<String>,
        label: String,
        sections: Vec<String>,
        cx: &mut Context<Self>,
    ) {
        let mut list = self.structures.clone();
        match id
            .as_ref()
            .and_then(|id| list.iter_mut().find(|s| &s.id == id))
        {
            Some(s) => {
                s.label = label;
                s.sections = sections;
            }
            None => list.push(Structure {
                id: format!("custom-{}", new_id()),
                label,
                sections,
            }),
        }
        self.persist_structures(list, cx);
    }

    pub fn delete_structure(&mut self, id: &str, cx: &mut Context<Self>) {
        let list: Vec<Structure> = self
            .structures
            .iter()
            .filter(|s| s.id != id)
            .cloned()
            .collect();
        if self.settings.structure_id.as_deref() == Some(id) {
            self.settings.structure_id = None;
            self.quick = QuickSel::Auto;
            self.save_settings(cx);
        }
        self.persist_structures(list, cx);
    }

    pub(super) fn persist_structures(&mut self, list: Vec<Structure>, cx: &mut Context<Self>) {
        self.structures = list.clone();
        self.persist_and_sync(SyncDomain::Structures, cx, move |b| {
            b.storage.save_structures(list)
        });
    }

    pub fn set_default_structure(&mut self, id: Option<String>, cx: &mut Context<Self>) {
        self.quick = id.clone().map_or(QuickSel::Auto, QuickSel::Structure);
        self.settings.structure_id = id;
        self.save_settings(cx);
        cx.notify();
    }
}
