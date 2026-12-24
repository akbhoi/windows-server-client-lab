//! What the lab PCs show while no practical or exam runs (`class-mode.json`): the window
//! writes it, the Lab Manager service reads it and tells every Lab Client.

use crate::client_link::Screen;
use crate::config::{self, app_data_dir};
use serde::{Deserialize, Serialize};
use std::path::PathBuf;

/// The file's content. Without the file it is the school screen.
#[derive(Serialize, Deserialize, Clone, Copy, Debug, PartialEq, Eq, Default)]
#[serde(rename_all = "PascalCase", default)]
pub struct ClassMode {
    pub screen: Screen,
}

pub fn path() -> PathBuf {
    app_data_dir().join("class-mode.json")
}

pub fn load() -> Result<Screen, String> {
    let path = path();
    if path.exists() {
        config::load_json::<ClassMode>(&path).map(|mode| mode.screen)
    } else {
        Ok(Screen::default())
    }
}

pub fn save(screen: Screen) -> Result<(), String> {
    config::save_json(&path(), &ClassMode { screen })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_file_names_the_screen_and_the_school_screen_is_the_default() {
        assert_eq!(ClassMode::default().screen, Screen::School);
        let mode = ClassMode {
            screen: Screen::Desktop,
        };
        let text = serde_json::to_string(&mode).unwrap();
        assert_eq!(text, r#"{"Screen":"Desktop"}"#);
        assert_eq!(serde_json::from_str::<ClassMode>(&text).unwrap(), mode);
    }
}
