//! 새 버전 인스톨러를 찾고 실행합니다.
//!
//! Works 앱과 같은 방식으로, 지정한 폴더에 있는 인스톨러 파일명에서 버전을 읽어 새 버전을 판별합니다.
//! 새 버전이 있어도 알리기만 하고, 설치는 사용자가 업데이트를 눌렀을 때만 합니다.

use std::io;
use std::path::{Path, PathBuf};
use std::process::Command;

use crate::version::Version;

/// 인스톨러를 올려 두는 폴더입니다.
pub const INSTALLER_DIR: &str = r"W:\inhouse\infx_hw_monitor";

/// 새 버전 확인 주기(밀리초)입니다. 1시간입니다.
pub const CHECK_INTERVAL_MS: u32 = 60 * 60 * 1000;

const INSTALLER_PREFIX: &str = "install_infx_hw_monitor_";
const INSTALLER_SUFFIX: &str = ".exe";

/// 설치할 수 있는 새 버전입니다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Update {
    pub version: Version,
    pub path: PathBuf,
}

/// 인스톨러 파일명(`install_infx_hw_monitor_v0.123.exe`)에서 버전을 읽습니다.
/// 대소문자는 가리지 않고, 형식이 다르면 `None`을 돌려줍니다.
pub fn parse_installer_version(file_name: &str) -> Option<Version> {
    let lower = file_name.to_ascii_lowercase();
    let version = lower
        .strip_prefix(INSTALLER_PREFIX)?
        .strip_suffix(INSTALLER_SUFFIX)?;
    Version::parse(version)
}

/// 폴더에서 버전이 가장 높은 인스톨러를 찾습니다.
/// 폴더를 읽을 수 없으면(W 드라이브가 연결되지 않은 장비 등) `None`을 돌려줍니다.
pub fn find_latest(dir: &Path) -> Option<Update> {
    std::fs::read_dir(dir)
        .ok()?
        .flatten()
        .filter(|entry| entry.file_type().is_ok_and(|kind| kind.is_file()))
        .filter_map(|entry| {
            let version = parse_installer_version(entry.file_name().to_str()?)?;
            Some(Update {
                version,
                path: entry.path(),
            })
        })
        .max_by_key(|update| update.version)
}

/// 새 버전 확인 결과입니다.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct CheckResult {
    /// 현재 버전보다 높은 인스톨러 중 가장 높은 것입니다. 없으면 `None`입니다.
    pub update: Option<Update>,
    /// 인스톨러 폴더를 읽을 수 있었는지 여부입니다. W 드라이브가 연결되지 않은 장비에서는 `false`입니다.
    pub reachable: bool,
}

/// 폴더에 `current`보다 높은 버전의 인스톨러가 있는지 확인합니다.
pub fn check(dir: &Path, current: Version) -> CheckResult {
    CheckResult {
        update: find_latest(dir).filter(|update| update.version > current),
        reachable: std::fs::read_dir(dir).is_ok(),
    }
}

/// 사용자가 직접 업데이트 확인을 눌렀을 때 보여 줄 안내 문구입니다.
/// 새 버전이 있으면 `None`을 돌려주고, 그때는 설치 여부를 따로 묻습니다.
pub fn no_update_message(result: &CheckResult, current: Version) -> Option<String> {
    if result.update.is_some() {
        None
    } else if result.reachable {
        Some(format!("최신 버전을 사용하고 있습니다. ({current})"))
    } else {
        Some(format!(
            "업데이트 폴더에 연결할 수 없어 확인하지 못했습니다.\n{INSTALLER_DIR}"
        ))
    }
}

/// 인스톨러를 silent 모드로 실행합니다.
/// 인스톨러가 실행 중인 프로그램을 끝내고 파일을 바꾼 뒤 다시 실행합니다.
pub fn launch(installer: &Path) -> io::Result<()> {
    Command::new(installer)
        .args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"])
        .spawn()
        .map(drop)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn version(major: u32, commits: u32) -> Version {
        Version { major, commits }
    }

    /// 테스트마다 따로 쓰는 임시 폴더입니다. 버려질 때 지웁니다.
    struct TempDir(PathBuf);

    impl TempDir {
        fn new(name: &str) -> Self {
            let path = std::env::temp_dir().join(format!(
                "infx_hw_monitor_updater_{name}_{}",
                std::process::id()
            ));
            let _ = std::fs::remove_dir_all(&path);
            std::fs::create_dir_all(&path).unwrap();
            Self(path)
        }

        fn file(&self, name: &str) {
            std::fs::write(self.0.join(name), b"").unwrap();
        }
    }

    impl Drop for TempDir {
        fn drop(&mut self) {
            let _ = std::fs::remove_dir_all(&self.0);
        }
    }

    #[test]
    fn 인스톨러_파일명에서_버전을_읽는다() {
        assert_eq!(
            parse_installer_version("install_infx_hw_monitor_v0.123.exe"),
            Some(version(0, 123))
        );
        assert_eq!(
            parse_installer_version("install_infx_hw_monitor_v1.1000.exe"),
            Some(version(1, 1000))
        );
    }

    #[test]
    fn 파일명의_대소문자는_가리지_않는다() {
        assert_eq!(
            parse_installer_version("Install_INFX_HW_Monitor_V0.007.EXE"),
            Some(version(0, 7))
        );
    }

    #[test]
    fn 형식이_다른_파일명은_무시한다() {
        for name in [
            "install_infx_hw_monitor_v0.123.exe.bak",
            "install_infx_hw_monitor_0.123.exe",
            "install_infx_hw_monitor_v0.exe",
            "install_infx_hw_monitor_v0.12a.exe",
            "install_infx_hw_monitor_v0.123.msi",
            "InfxWorksSetup_v0.01.002.exe",
            "copy of install_infx_hw_monitor_v0.123.exe",
            "",
        ] {
            assert_eq!(parse_installer_version(name), None, "{name}");
        }
    }

    #[test]
    fn 가장_높은_버전을_숫자로_비교해_고른다() {
        let dir = TempDir::new("latest");
        dir.file("install_infx_hw_monitor_v0.099.exe");
        dir.file("install_infx_hw_monitor_v0.1000.exe");
        dir.file("install_infx_hw_monitor_v0.130.exe");
        dir.file("readme.txt");

        let latest = find_latest(&dir.0).unwrap();
        assert_eq!(latest.version, version(0, 1000));
        assert_eq!(
            latest.path,
            dir.0.join("install_infx_hw_monitor_v0.1000.exe")
        );
    }

    #[test]
    fn 메이저를_먼저_비교한다() {
        let dir = TempDir::new("major");
        dir.file("install_infx_hw_monitor_v0.999.exe");
        dir.file("install_infx_hw_monitor_v1.001.exe");
        assert_eq!(find_latest(&dir.0).unwrap().version, version(1, 1));
    }

    #[test]
    fn 이름이_맞아도_폴더는_인스톨러로_보지_않는다() {
        let dir = TempDir::new("folder");
        std::fs::create_dir(dir.0.join("install_infx_hw_monitor_v0.500.exe")).unwrap();
        assert_eq!(find_latest(&dir.0), None);
    }

    #[test]
    fn 폴더가_없으면_건너뛴다() {
        let dir = TempDir::new("missing");
        assert_eq!(find_latest(&dir.0.join("없는_폴더")), None);
        let result = check(&dir.0.join("없는_폴더"), version(0, 1));
        assert_eq!(result.update, None);
        assert!(!result.reachable);
    }

    #[test]
    fn 현재보다_높은_버전만_업데이트로_알린다() {
        let dir = TempDir::new("check");
        dir.file("install_infx_hw_monitor_v0.130.exe");

        assert_eq!(
            check(&dir.0, version(0, 129))
                .update
                .map(|update| update.version),
            Some(version(0, 130))
        );
        assert_eq!(check(&dir.0, version(0, 130)).update, None);
        assert_eq!(check(&dir.0, version(0, 131)).update, None);
        assert!(check(&dir.0, version(0, 131)).reachable);
    }

    #[test]
    fn 직접_확인했을_때_새_버전이_있으면_안내_문구_대신_설치를_묻는다() {
        let dir = TempDir::new("manual_update");
        dir.file("install_infx_hw_monitor_v0.130.exe");
        let result = check(&dir.0, version(0, 129));
        assert_eq!(no_update_message(&result, version(0, 129)), None);
    }

    #[test]
    fn 직접_확인했을_때_새_버전이_없으면_최신이라고_알린다() {
        let dir = TempDir::new("manual_latest");
        dir.file("install_infx_hw_monitor_v0.130.exe");
        let result = check(&dir.0, version(0, 130));
        let message = no_update_message(&result, version(0, 130)).unwrap();
        assert!(message.contains("최신 버전"), "{message}");
        assert!(message.contains("v0.130"), "{message}");
    }

    #[test]
    fn 직접_확인했을_때_폴더를_읽지_못하면_확인하지_못했다고_알린다() {
        let dir = TempDir::new("manual_unreachable");
        let result = check(&dir.0.join("없는_폴더"), version(0, 130));
        let message = no_update_message(&result, version(0, 130)).unwrap();
        assert!(message.contains("연결할 수 없어"), "{message}");
        assert!(message.contains(INSTALLER_DIR), "{message}");
    }
}
