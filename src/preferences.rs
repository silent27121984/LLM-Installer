//! Small, independent settings that do not touch the model/engine profile.
use crate::{library, state_dir};
use serde::{Deserialize, Serialize};

#[derive(Serialize, Deserialize, Debug, Default, PartialEq)]
#[serde(rename_all = "lowercase")]
enum Language {
    #[default]
    Ru,
    En,
    Zh,
    Es,
    Pt,
    Fr,
    De,
    Ja,
    Ko,
    It,
}

#[derive(Serialize, Deserialize)]
#[serde(default, rename_all = "camelCase")]
pub struct Preferences {
    language: Language,
    auto_refresh: bool,
}
impl Default for Preferences {
    fn default() -> Self {
        Self {
            language: Language::Ru,
            auto_refresh: true,
        }
    }
}

pub fn load() -> Preferences {
    library::read(&state_dir().join("ui-preferences.json")).unwrap_or_default()
}
pub fn save(value: &serde_json::Value) -> anyhow::Result<()> {
    let prefs: Preferences = serde_json::from_value(value.clone())?;
    library::write(&state_dir().join("ui-preferences.json"), &prefs)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn dictionaries_match_all_languages() {
        let mut keys = std::collections::HashSet::new();
        for dict in [
            include_str!("ui/app.lang.js"),
            include_str!("ui/projects.lang.js"),
            include_str!("ui/skills.lang.js"),
            include_str!("ui/help.lang.js"),
        ] {
            for block in dict.split('`').skip(1).step_by(2) {
                for row in block.trim().lines().filter(|s| !s.trim().is_empty()) {
                    let cells: Vec<_> = row.split('|').map(str::trim).collect();
                    assert_eq!(cells.len(), 10, "{}", cells[0]);
                    assert!(cells.iter().all(|s| !s.is_empty()), "{}", cells[0]);
                    keys.insert(cells[0]);
                }
            }
        }
        let literal = regex::Regex::new(r"(?:tr|\bt)\('([^']+)'").unwrap();
        for script in [
            include_str!("ui/preferences.js"),
            include_str!("ui/app.js"),
            include_str!("ui/common.js"),
            include_str!("ui/harness.js"),
            include_str!("ui/versions.js"),
            include_str!("ui/projects.js"),
            include_str!("ui/skills.js"),
            include_str!("ui/i18n.js"),
        ] {
            for cap in literal.captures_iter(script) {
                let key = &cap[1];
                if key.chars().any(|c| ('А'..='я').contains(&c)) {
                    assert!(keys.contains(key), "Missing {key}");
                }
            }
        }
    }

    #[test]
    fn switch_language_and_restore_offline_preference() {
        let path = std::env::temp_dir().join(format!("llm-ui-test-{}", std::process::id()));
        std::fs::create_dir_all(&path).unwrap();
        let original = crate::TEST_STATE.with(|x| x.replace(Some(path.clone())));
        assert!(load().auto_refresh);
        assert_eq!(load().language, Language::Ru);
        for id in ["ru", "en", "zh", "es", "pt", "fr", "de", "ja", "ko", "it"] {
            let value = json!({"language":id,"autoRefresh":false});
            save(&value).unwrap();
            assert_eq!(serde_json::to_value(load()).unwrap(), value);
        }
        assert!(save(&json!({"language":"</script>"})).is_err());
        assert_eq!(load().language, Language::It);
        std::fs::remove_file(path.join("ui-preferences.json")).unwrap();
        std::fs::remove_dir(path).unwrap();
        crate::TEST_STATE.with(|x| x.replace(original));
    }
}
