//! 빌드할 때 git 커밋 수를 구해 `INFX_COMMIT_COUNT` 환경 변수로 넣습니다.

use std::process::Command;

fn main() {
    // 커밋이 추가되면 .git/logs/HEAD가 바뀌므로 다시 실행됩니다.
    println!("cargo:rerun-if-changed=.git/logs/HEAD");
    println!("cargo:rerun-if-changed=build.rs");

    let output = Command::new("git")
        .args(["rev-list", "--count", "HEAD"])
        .output()
        .expect("git을 실행할 수 없습니다. 버전에 커밋 수가 필요합니다.");
    assert!(
        output.status.success(),
        "git rev-list --count HEAD 실패: {}",
        String::from_utf8_lossy(&output.stderr)
    );

    let count = String::from_utf8(output.stdout).expect("git 출력이 UTF-8이 아닙니다.");
    let count: u32 = count
        .trim()
        .parse()
        .expect("커밋 수를 숫자로 읽을 수 없습니다.");
    println!("cargo:rustc-env=INFX_COMMIT_COUNT={count}");
}
