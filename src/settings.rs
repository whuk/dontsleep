//! 마지막으로 고른 설정을 저장한다.

use std::io;
use std::path::Path;

/// 고를 수 있는 배터리 한도(%).
pub const BATTERY_LIMITS: [u8; 4] = [5, 10, 15, 20];
pub const DEFAULT_BATTERY_LIMIT: u8 = 20;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Settings {
    pub wanted: bool,
    pub min_battery: u8,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            wanted: false,
            min_battery: DEFAULT_BATTERY_LIMIT,
        }
    }
}

/// 없거나 잘못된 값은 기본값으로 본다.
pub fn load(path: &Path) -> Settings {
    let state = std::fs::read_to_string(path)
        .ok()
        .and_then(|text| serde_json::from_str::<serde_json::Value>(&text).ok())
        .unwrap_or_default();
    Settings {
        wanted: state["wanted"].as_bool().unwrap_or(false),
        min_battery: BATTERY_LIMITS
            .into_iter()
            .find(|limit| state["min_battery"].as_u64() == Some(u64::from(*limit)))
            .unwrap_or(DEFAULT_BATTERY_LIMIT),
    }
}

pub fn save(path: &Path, settings: Settings) -> io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let state = serde_json::json!({
        "wanted": settings.wanted,
        "min_battery": settings.min_battery,
    });
    std::fs::write(path, state.to_string())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn default_is_off_with_20_percent() {
        let dir = tempfile::tempdir().unwrap();
        let expected = Settings {
            wanted: false,
            min_battery: 20,
        };
        assert_eq!(load(&dir.path().join("none.json")), expected);
    }

    #[test]
    fn settings_round_trip() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("새 폴더/state.json");
        for min_battery in BATTERY_LIMITS {
            for wanted in [true, false] {
                let settings = Settings {
                    wanted,
                    min_battery,
                };
                save(&path, settings).unwrap();
                assert_eq!(load(&path), settings);
            }
        }
    }

    #[test]
    fn invalid_values_fall_back_one_by_one() {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join("state.json");
        for (text, wanted, min_battery) in [
            ("", false, 20),
            ("{", false, 20),
            ("[]", false, 20),
            (r#"{"wanted":"yes","min_battery":10}"#, false, 10),
            (r#"{"wanted":true}"#, true, 20), // 이전 버전의 파일
            (r#"{"wanted":true,"min_battery":0}"#, true, 20),
            (r#"{"wanted":true,"min_battery":266}"#, true, 20),
            (r#"{"wanted":true,"min_battery":"5"}"#, true, 20),
        ] {
            std::fs::write(&path, text).unwrap();
            let expected = Settings {
                wanted,
                min_battery,
            };
            assert_eq!(load(&path), expected, "{text:?}");
        }
    }
}
