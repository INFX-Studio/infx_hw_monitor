//! 설정을 JSON 파일로 읽고 씁니다.

use std::fs;
use std::io;
use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

use crate::overlay::layout::Style;
use crate::threshold::Thresholds;

/// 오버레이 투명도(%) 범위입니다. 100이 가장 진합니다.
pub const OPACITY_MIN: u8 = 20;
pub const OPACITY_MAX: u8 = 100;
/// 글자 크기 범위입니다.
pub const FONT_SIZE_MIN: f32 = 8.0;
pub const FONT_SIZE_MAX: f32 = 48.0;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Settings {
    pub style: Style,
    /// 오버레이 창의 불투명도(%)
    pub opacity: u8,
    pub font_size: f32,
    pub font_family: String,
    pub thresholds: Thresholds,
    /// 오버레이 왼쪽 위 모서리의 화면 좌표입니다. 한 번도 옮기지 않았으면 `None`입니다.
    pub position: Option<(i32, i32)>,
    /// 사용자가 손잡이로 정한 창 크기입니다. 배율 100% 기준 값이고, 내용보다 큰 만큼이 여백이 됩니다.
    /// 정하지 않았으면 `None`이고 창은 내용 크기에 맞춰집니다.
    pub size: Option<(f32, f32)>,
    pub visible: bool,
    /// 위치 잠금: 드래그로 옮기거나 크기를 바꿀 수 없습니다.
    pub locked: bool,
    /// 클릭 통과: 마우스 입력이 오버레이 아래 창으로 전달됩니다.
    pub click_through: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            style: Style::Horizontal,
            opacity: 90,
            font_size: 13.0,
            font_family: "Segoe UI".into(),
            thresholds: Thresholds::default(),
            position: None,
            size: None,
            visible: true,
            locked: false,
            click_through: false,
        }
    }
}

impl Settings {
    /// 범위를 벗어난 값을 기본값으로 되돌리고, 되돌린 항목의 이름을 돌려줍니다.
    pub fn sanitize(&mut self) -> Vec<&'static str> {
        let default = Self::default();
        let mut reset = Vec::new();

        if !(OPACITY_MIN..=OPACITY_MAX).contains(&self.opacity) {
            self.opacity = default.opacity;
            reset.push("투명도");
        }
        if !(FONT_SIZE_MIN..=FONT_SIZE_MAX).contains(&self.font_size) {
            self.font_size = default.font_size;
            reset.push("글자 크기");
        }
        if self.font_family.trim().is_empty() {
            self.font_family = default.font_family;
            reset.push("글꼴");
        }
        if self
            .size
            .is_some_and(|(w, h)| !(w.is_finite() && h.is_finite() && w > 0.0 && h > 0.0))
        {
            self.size = None;
            reset.push("창 크기");
        }
        if !self.thresholds.is_valid() {
            self.thresholds = default.thresholds;
            reset.push("임계치 기준값");
        }
        reset
    }
}

/// 설정 파일 경로입니다: `%APPDATA%\infx\infx_hw_monitor\settings.json`
pub fn path() -> PathBuf {
    let appdata =
        std::env::var_os("APPDATA").expect("Windows는 APPDATA 환경 변수를 항상 설정합니다");
    PathBuf::from(appdata)
        .join("infx")
        .join("infx_hw_monitor")
        .join("settings.json")
}

/// 설정 파일을 읽습니다. 사용자에게 알릴 내용이 있으면 함께 돌려줍니다.
///
/// - 파일이 없으면 기본값을 씁니다(첫 실행).
/// - 파일을 해석할 수 없으면 `.bak`으로 보관하고 기본값을 씁니다.
/// - 범위를 벗어난 값은 그 항목만 기본값으로 되돌립니다.
pub fn load(path: &Path) -> (Settings, Option<String>) {
    let text = match fs::read_to_string(path) {
        Ok(text) => text,
        Err(e) if e.kind() == io::ErrorKind::NotFound => return (Settings::default(), None),
        Err(e) => {
            let notice = format!(
                "설정 파일을 읽을 수 없어 기본값으로 시작합니다.\n{}\n{e}",
                path.display()
            );
            return (Settings::default(), Some(notice));
        }
    };

    match serde_json::from_str::<Settings>(&text) {
        Ok(mut settings) => {
            let reset = settings.sanitize();
            let notice = (!reset.is_empty()).then(|| {
                format!(
                    "설정 파일의 다음 값이 올바르지 않아 기본값으로 되돌렸습니다.\n{}",
                    reset.join(", ")
                )
            });
            (settings, notice)
        }
        Err(e) => {
            let backup = path.with_extension("json.bak");
            let kept = match fs::rename(path, &backup) {
                Ok(()) => format!(
                    "기존 파일은 다음 위치에 보관했습니다.\n{}",
                    backup.display()
                ),
                Err(e) => format!("기존 파일을 보관하지 못했습니다.\n{e}"),
            };
            let notice = format!("설정 파일이 손상되어 기본값으로 시작합니다.\n{e}\n\n{kept}");
            (Settings::default(), Some(notice))
        }
    }
}

/// 설정을 파일에 씁니다. 폴더가 없으면 만듭니다.
pub fn save(settings: &Settings, path: &Path) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let text = serde_json::to_string_pretty(settings).map_err(io::Error::other)?;
    fs::write(path, text)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::threshold::Threshold;

    /// 테스트마다 따로 쓰는 임시 폴더입니다. 버려질 때 지웁니다.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "infx_hw_monitor_test_{}_{name}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&path);
            fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn file(&self) -> PathBuf {
            self.0.join("settings.json")
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn 기본값() {
        let s = Settings::default();
        assert_eq!(s.style, Style::Horizontal);
        assert_eq!(s.opacity, 90);
        assert_eq!(s.font_size, 13.0);
        assert_eq!(s.font_family, "Segoe UI");
        assert_eq!(s.thresholds, Thresholds::default());
        assert_eq!(s.position, None);
        assert!(s.visible);
        assert!(!s.locked);
        assert!(!s.click_through);
    }

    #[test]
    fn 저장한_설정을_다시_읽으면_같다() {
        let dir = TempDir::new("roundtrip");
        let mut settings = Settings {
            style: Style::Card,
            opacity: 55,
            font_size: 20.5,
            font_family: "맑은 고딕".into(),
            position: Some((-1920, 1040)),
            visible: false,
            locked: true,
            click_through: true,
            ..Default::default()
        };
        settings.thresholds.vram = Threshold {
            warning: 60.0,
            danger: 85.0,
        };

        save(&settings, &dir.file()).unwrap();
        assert_eq!(load(&dir.file()), (settings, None));
    }

    #[test]
    fn 저장할_때_폴더가_없으면_만든다() {
        let dir = TempDir::new("mkdir");
        let path = dir.0.join("a").join("b").join("settings.json");
        save(&Settings::default(), &path).unwrap();
        assert!(path.exists());
    }

    #[test]
    fn 파일이_없으면_알림_없이_기본값을_쓴다() {
        let dir = TempDir::new("missing");
        assert_eq!(load(&dir.file()), (Settings::default(), None));
    }

    #[test]
    fn 빠진_항목은_기본값으로_채운다() {
        let dir = TempDir::new("partial");
        fs::write(
            dir.file(),
            r#"{"style":"vertical","thresholds":{"cpu":{"warning":50,"danger":80}}}"#,
        )
        .unwrap();

        let (settings, notice) = load(&dir.file());
        assert_eq!(notice, None);
        assert_eq!(settings.style, Style::Vertical);
        assert_eq!(settings.thresholds.cpu.warning, 50.0);
        assert_eq!(settings.thresholds.memory, Threshold::default());
        assert_eq!(settings.opacity, 90);
    }

    #[test]
    fn 기준값_하나만_적어도_나머지는_기본값으로_채운다() {
        let dir = TempDir::new("partial_threshold");
        fs::write(dir.file(), r#"{"thresholds":{"cpu":{"warning":50}}}"#).unwrap();
        let (settings, notice) = load(&dir.file());
        assert_eq!(notice, None);
        assert_eq!(
            settings.thresholds.cpu,
            Threshold {
                warning: 50.0,
                danger: 90.0
            }
        );
    }

    #[test]
    fn 모르는_항목은_무시한다() {
        let dir = TempDir::new("unknown");
        fs::write(dir.file(), r#"{"opacity":40,"future_option":true}"#).unwrap();
        let (settings, notice) = load(&dir.file());
        assert_eq!(notice, None);
        assert_eq!(settings.opacity, 40);
    }

    #[test]
    fn 손상된_파일은_보관하고_기본값을_쓰며_알린다() {
        let dir = TempDir::new("corrupt");
        fs::write(dir.file(), "{ 손상").unwrap();

        let (settings, notice) = load(&dir.file());
        assert_eq!(settings, Settings::default());
        assert!(notice.unwrap().contains("손상"));
        assert!(!dir.file().exists());
        assert_eq!(
            fs::read_to_string(dir.0.join("settings.json.bak")).unwrap(),
            "{ 손상"
        );
    }

    #[test]
    fn 범위를_벗어난_값은_그_항목만_기본값으로_되돌리고_알린다() {
        let dir = TempDir::new("range");
        fs::write(
            dir.file(),
            r#"{"style":"card","opacity":5,"font_size":0,"font_family":" ",
                "thresholds":{"gpu":{"warning":95,"danger":90}}}"#,
        )
        .unwrap();

        let (settings, notice) = load(&dir.file());
        let notice = notice.unwrap();
        for name in ["투명도", "글자 크기", "글꼴", "임계치 기준값"] {
            assert!(notice.contains(name), "{notice}");
        }
        assert_eq!(
            settings,
            Settings {
                style: Style::Card,
                ..Default::default()
            }
        );
    }

    #[test]
    fn 범위_안의_값은_되돌리지_않는다() {
        let mut settings = Settings {
            opacity: OPACITY_MIN,
            font_size: FONT_SIZE_MAX,
            ..Default::default()
        };
        assert!(settings.sanitize().is_empty());
        assert_eq!(settings.opacity, OPACITY_MIN);
        assert_eq!(settings.font_size, FONT_SIZE_MAX);
    }
}
