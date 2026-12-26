use super::*;
use monkey_commander_infra::ultimate::configuration::Values;
use std::collections::BTreeMap;

#[derive(Default, Clone, Serialize, Deserialize)]
pub(in crate::app) struct Presets {
    pub names: BTreeMap<String, Values>,
    pub(super) titles: HashMap<String, String>,
}

impl Presets {
    pub(super) fn selected(&self, key: &str) -> Option<Values> {
        self.names.get(self.titles.get(key)?).cloned()
    }

    pub(super) fn menu(&self, ui: &mut Ui, key: &str) -> Option<Option<String>> {
        let active = self.titles.get(key);
        ui.menu_button(
            format!("Lighting · {}", active.map_or("Unchanged", String::as_str)),
            |ui| {
                egui::ScrollArea::vertical()
                    .max_height(280.)
                    .show(ui, |ui| self.choices(ui, key))
                    .inner
            },
        )
        .inner
        .flatten()
    }

    pub(super) fn choices(&self, ui: &mut Ui, key: &str) -> Option<Option<String>> {
        let active = self.titles.get(key);
        if ui
            .selectable_label(active.is_none(), "Leave unchanged")
            .clicked()
        {
            ui.close();
            return Some(None);
        }
        if self.names.is_empty() {
            ui.weak("Save a preset in C64 → Lighting first.");
        }
        for name in self.names.keys() {
            if ui.selectable_label(active == Some(name), name).clicked() {
                ui.close();
                return Some(Some(name.clone()));
            }
        }
        None
    }
}

impl Library {
    pub(super) fn set_title_lighting(&mut self, key: String, choice: Option<String>) {
        if let Err(error) = self.edit_lighting(|presets| {
            if let Some(name) = choice {
                presets.titles.insert(key, name);
            } else {
                presets.titles.remove(&key);
            }
        }) {
            self.status = error;
        }
    }

    pub(in crate::app) fn lighting_presets(&mut self) -> &Presets {
        self.init();
        &self.db.lighting
    }

    pub(in crate::app) fn edit_lighting(
        &mut self,
        change: impl FnOnce(&mut Presets),
    ) -> Result<(), String> {
        let path = self.path.as_ref().ok_or_else(|| self.error.clone())?;
        let old = self.db.lighting.clone();
        change(&mut self.db.lighting);
        if let Err(e) = self.db.save(path) {
            self.db.lighting = old;
            return Err(e);
        }
        Ok(())
    }

    pub(in crate::app) fn delete_lighting(&mut self, name: &str) -> Result<(), String> {
        self.edit_lighting(|p| {
            p.names.remove(name);
            p.titles.retain(|_, v| v != name);
        })
    }
}

pub(super) fn apply(target: &UltimateTarget, preset: Option<Values>) -> Option<String> {
    target.client.apply_lighting(&preset?).err()
}

#[test]
fn lighting_presets_follow_titles_and_unlink_on_delete() {
    let path = std::env::temp_dir().join(format!("mc-lighting-{}.json", std::process::id()));
    let mut lib = Library {
        path: Some(path.clone()),
        ..Default::default()
    };
    lib.db.schema = 2;
    let settings: Values =
        serde_json::from_str(r#"{"Keyboard Lighting":{"Strip Intensity":12}}"#).unwrap();
    lib.edit_lighting(|p| {
        p.names.insert("Night".into(), settings.clone());
        p.titles.insert("game".into(), "Night".into());
    })
    .unwrap();
    let db = Collection::load(&path).unwrap();
    assert_eq!(db.lighting.selected("game"), Some(settings));
    assert!(db.lighting.selected("other").is_none());
    lib.delete_lighting("Night").unwrap();
    let db = Collection::load(&path).unwrap();
    assert!(db.lighting.titles.is_empty() && db.lighting.names.is_empty());
    std::fs::remove_file(path).unwrap();
}
