//! `v<메이저>.<커밋 수>` 형식의 버전을 다룹니다.

use std::fmt;

/// 현재 메이저 버전입니다.
pub const MAJOR: u32 = 0;

/// 프로그램 버전입니다. 메이저를 먼저 비교하고, 같으면 커밋 수를 비교합니다.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub struct Version {
    pub major: u32,
    pub commits: u32,
}

impl Version {
    /// 지금 실행 중인 프로그램의 버전입니다. 커밋 수는 `build.rs`가 넣습니다.
    pub fn current() -> Self {
        let commits = env!("INFX_COMMIT_COUNT")
            .parse()
            .expect("build.rs가 숫자인 커밋 수를 넣습니다");
        Self {
            major: MAJOR,
            commits,
        }
    }

    /// `v0.123` 형식의 문자열을 읽습니다. 형식이 다르면 `None`을 돌려줍니다.
    #[cfg_attr(
        not(test),
        expect(dead_code, reason = "5단계 업데이트 검사에서 사용합니다")
    )]
    pub fn parse(text: &str) -> Option<Self> {
        let (major, commits) = text.strip_prefix('v')?.split_once('.')?;
        Some(Self {
            major: parse_number(major)?,
            commits: parse_number(commits)?,
        })
    }
}

/// 숫자로만 이루어진 문자열을 읽습니다. `+1` 같은 부호 표기는 받지 않습니다.
#[cfg_attr(
    not(test),
    expect(dead_code, reason = "5단계 업데이트 검사에서 사용합니다")
)]
fn parse_number(text: &str) -> Option<u32> {
    if text.is_empty() || !text.bytes().all(|b| b.is_ascii_digit()) {
        return None;
    }
    text.parse().ok()
}

impl fmt::Display for Version {
    /// 커밋 수는 3자리로 채우고, 999를 넘으면 자릿수가 늘어납니다.
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "v{}.{:03}", self.major, self.commits)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(major: u32, commits: u32) -> Version {
        Version { major, commits }
    }

    #[test]
    fn 세_자리_버전을_읽는다() {
        assert_eq!(Version::parse("v0.123"), Some(v(0, 123)));
        assert_eq!(Version::parse("v0.007"), Some(v(0, 7)));
        assert_eq!(Version::parse("v2.000"), Some(v(2, 0)));
    }

    #[test]
    fn 네_자리_커밋_수를_읽는다() {
        assert_eq!(Version::parse("v0.1000"), Some(v(0, 1000)));
    }

    #[test]
    fn 형식이_다르면_읽지_않는다() {
        for text in [
            "", "0.123", "v0", "v0.", "v.123", "v0.12a", "v0.1.2", "v0.+12", "v-1.3", " v0.123",
        ] {
            assert_eq!(Version::parse(text), None, "{text:?}");
        }
    }

    #[test]
    fn 커밋_수를_세_자리로_채워_표시한다() {
        assert_eq!(v(0, 1).to_string(), "v0.001");
        assert_eq!(v(0, 123).to_string(), "v0.123");
        assert_eq!(v(1, 1000).to_string(), "v1.1000");
    }

    #[test]
    fn 문자열이_아닌_숫자로_비교한다() {
        // 문자열 비교라면 "v0.1000" < "v0.999"가 됩니다.
        assert!(v(0, 1000) > v(0, 999));
        assert!(v(0, 130) > v(0, 123));
        assert_eq!(v(0, 123), v(0, 123));
    }

    #[test]
    fn 메이저를_먼저_비교한다() {
        assert!(v(1, 0) > v(0, 999));
    }

    #[test]
    fn 표시한_문자열을_다시_읽으면_같은_버전이다() {
        for version in [v(0, 0), v(0, 42), v(3, 1234)] {
            assert_eq!(Version::parse(&version.to_string()), Some(version));
        }
    }

    #[test]
    fn 현재_버전의_메이저는_상수와_같다() {
        assert_eq!(Version::current().major, MAJOR);
    }
}
