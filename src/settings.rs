//! 마지막으로 고른 켜짐/꺼짐을 저장한다.

use std::io;
use std::path::Path;

/// 파일이 없거나 깨졌으면 꺼짐으로 본다.
pub fn load(path: &Path) -> bool {
    std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .and_then(|state| state.get("wanted")?.as_bool())
        .unwrap_or(false)
}

pub fn save(path: &Path, wanted: bool) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    std::fs::write(path, serde_json::json!({ "wanted": wanted }).to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn settings_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("새 폴더/state.json");
        assert!(!load(&path));
        save(&path, true).unwrap();
        assert!(load(&path));
        save(&path, false).unwrap();
        assert!(!load(&path));
    }

    #[test]
    fn corrupt_settings_is_off() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.json");
        for text in ["", "{", "[]", r#"{"wanted":"yes"}"#] {
            std::fs::write(&path, text).unwrap();
            assert!(!load(&path), "{text:?}");
        }
    }
}
