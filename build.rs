//! 빌드할 때 다음을 실행 파일에 넣습니다.
//!
//! - git 커밋 수(`INFX_COMMIT_COUNT` 환경 변수) → 버전
//! - exe 아이콘, 버전 리소스, 매니페스트

use std::path::Path;
use std::process::Command;

// 트레이 아이콘과 같은 그림을 exe 아이콘으로 씁니다.
#[allow(dead_code)]
mod icon {
    include!("src/icon.rs");
}

/// 메이저 버전입니다. `src/version.rs`의 `MAJOR`와 같아야 합니다.
const MAJOR: u64 = 0;

/// 공용 컨트롤 v6(설정 창의 슬라이더 등)과 모니터별 DPI 인식을 켭니다.
const MANIFEST: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <dependency>
    <dependentAssembly>
      <assemblyIdentity type="win32" name="Microsoft.Windows.Common-Controls" version="6.0.0.0"
        processorArchitecture="*" publicKeyToken="6595b64144ccf1df" language="*"/>
    </dependentAssembly>
  </dependency>
  <application xmlns="urn:schemas-microsoft-com:asm.v3">
    <windowsSettings>
      <dpiAwareness xmlns="http://schemas.microsoft.com/SMI/2016/WindowsSettings">PerMonitorV2</dpiAwareness>
    </windowsSettings>
  </application>
</assembly>
"#;

fn main() {
    // 커밋이 추가되면 .git/logs/HEAD가 바뀌므로 다시 실행됩니다.
    println!("cargo:rerun-if-changed=.git/logs/HEAD");
    println!("cargo:rerun-if-changed=build.rs");
    println!("cargo:rerun-if-changed=src/icon.rs");

    let commits = commit_count();
    println!("cargo:rustc-env=INFX_COMMIT_COUNT={commits}");

    let out_dir = std::env::var("OUT_DIR").expect("cargo가 OUT_DIR을 설정합니다");
    let icon_path = Path::new(&out_dir).join("infx_hw_monitor.ico");
    std::fs::write(&icon_path, ico(&[16, 20, 24, 32, 40, 48, 64])).expect("아이콘 파일 쓰기 실패");

    let version = format!("v{MAJOR}.{commits:03}");
    let mut resource = winresource::WindowsResource::new();
    resource
        .set_icon(icon_path.to_str().expect("OUT_DIR 경로는 UTF-8입니다"))
        .set_manifest(MANIFEST)
        .set_version_info(
            winresource::VersionInfo::FILEVERSION,
            MAJOR << 48 | u64::from(commits) << 32,
        )
        .set_version_info(
            winresource::VersionInfo::PRODUCTVERSION,
            MAJOR << 48 | u64::from(commits) << 32,
        )
        .set("ProductName", "INFX HW Monitor")
        .set("FileDescription", "INFX HW Monitor")
        .set("CompanyName", "INFX")
        .set("FileVersion", &version)
        .set("ProductVersion", &version);
    resource.compile().expect("리소스 컴파일 실패");
}

fn commit_count() -> u32 {
    let output = Command::new("git")
        .args(["rev-list", "--count", "HEAD"])
        .output()
        .expect("git을 실행할 수 없습니다. 버전에 커밋 수가 필요합니다.");
    assert!(
        output.status.success(),
        "git rev-list --count HEAD 실패: {}",
        String::from_utf8_lossy(&output.stderr)
    );
    String::from_utf8(output.stdout)
        .expect("git 출력이 UTF-8이 아닙니다.")
        .trim()
        .parse()
        .expect("커밋 수를 숫자로 읽을 수 없습니다.")
}

/// 여러 크기의 그림을 담은 .ico 파일 내용을 만듭니다.
fn ico(sizes: &[u32]) -> Vec<u8> {
    let images: Vec<Vec<u8>> = sizes.iter().map(|&size| ico_image(size)).collect();

    // 파일 헤더: 예약(0), 종류(1 = 아이콘), 그림 수
    let mut file = Vec::new();
    file.extend_from_slice(&0u16.to_le_bytes());
    file.extend_from_slice(&1u16.to_le_bytes());
    file.extend_from_slice(&(sizes.len() as u16).to_le_bytes());

    // 그림 목록: 각 항목은 16바이트입니다.
    let mut offset = 6 + 16 * sizes.len() as u32;
    for (&size, image) in sizes.iter().zip(&images) {
        file.extend_from_slice(&[size as u8, size as u8, 0, 0]);
        file.extend_from_slice(&1u16.to_le_bytes()); // 색 평면 수
        file.extend_from_slice(&32u16.to_le_bytes()); // 픽셀당 비트 수
        file.extend_from_slice(&(image.len() as u32).to_le_bytes());
        file.extend_from_slice(&offset.to_le_bytes());
        offset += image.len() as u32;
    }
    for image in images {
        file.extend_from_slice(&image);
    }
    file
}

/// .ico 안에 들어가는 그림 하나(32비트 BMP)를 만듭니다.
fn ico_image(size: u32) -> Vec<u8> {
    let rgba = icon::rgba(size, false);
    let mut image = Vec::new();

    // BITMAPINFOHEADER. 높이는 색 데이터와 마스크를 합쳐 두 배로 적습니다.
    image.extend_from_slice(&40u32.to_le_bytes());
    image.extend_from_slice(&(size as i32).to_le_bytes());
    image.extend_from_slice(&(size as i32 * 2).to_le_bytes());
    image.extend_from_slice(&1u16.to_le_bytes());
    image.extend_from_slice(&32u16.to_le_bytes());
    image.extend_from_slice(&[0; 24]);

    // 색 데이터: 아래 행부터, BGRA 순서
    for row in (0..size as usize).rev() {
        for pixel in rgba[row * size as usize * 4..][..size as usize * 4]
            .as_chunks::<4>()
            .0
        {
            image.extend_from_slice(&[pixel[2], pixel[1], pixel[0], pixel[3]]);
        }
    }

    // 1비트 마스크: 알파 채널을 쓰므로 모두 0으로 둡니다. 행은 4바이트 단위로 맞춥니다.
    let mask_row = size.div_ceil(32) as usize * 4;
    image.resize(image.len() + mask_row * size as usize, 0);
    image
}
