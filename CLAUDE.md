# CLAUDE.md

This file provides guidance to Claude Code (claude.ai/code) when working with code in this repository.

## 프로젝트

INFX HW Monitor는 CPU, 메모리, GPU 사용량을 화면 위 오버레이로 항상 보여 주는 Windows 전용 Rust 프로그램입니다. 요구사항, 확정 설계, 단계별 계획의 기준 문서는 `DEV_PLAN_GUIDE.md`입니다. 문서와 다르게 구현해야 하면 구현 전에 사용자에게 먼저 묻고, 계획이 바뀌면 문서도 함께 고칩니다.

이 저장소는 public입니다. 비밀 값은 소스에 넣지 않습니다.

## 명령

```
cargo build --release
cargo fmt --check
cargo clippy --all-targets -- -D warnings
cargo test
cargo test <테스트 이름 일부>                      # 테스트 하나만 실행 (테스트 이름은 한국어입니다)
target\release\infx_hw_monitor.exe --version       # v0.123 형식의 버전 출력
target\release\infx_hw_monitor.exe --dump [--pdh]  # 오버레이 없이 수집 값을 1초마다 콘솔에 출력 (--pdh는 NVML을 쓰지 않음)
target\release\infx_hw_monitor.exe --quit          # 실행 중인 프로그램을 끝내고 기다림 (인스톨러가 사용)
build-new-release.bat [--no-github]                # release 빌드, 인스톨러(installer\output), GitHub Release
```

단계를 마칠 때마다 fmt, clippy, test를 모두 통과시킵니다.

## 버전과 커밋

- 버전은 `v<메이저>.<커밋 수 3자리>`입니다. `build.rs`가 `git rev-list --count HEAD`를 `INFX_COMMIT_COUNT`로 넣으므로 커밋할 때마다 버전이 오릅니다. 커밋을 불필요하게 쪼개지 않습니다.
- `Cargo.toml`의 `version`은 `0.0.0`으로 고정합니다. 메이저는 `build.rs`와 `src/version.rs`의 `MAJOR` 두 곳을 같이 바꿉니다.
- `build-new-release.bat`는 커밋하지 않은 변경이 있거나 `main`이 `origin/main`과 다르면 중단합니다. GitHub Release는 public 게시이므로 사용자가 직접 지시했을 때만 실행하고, 그 외에는 `--no-github`로 확인합니다.
- `.bat` 파일은 CRLF여야 실행됩니다(`.gitattributes`로 고정).
- 이 개발환경의 W 드라이브에는 인스톨러를 두지 않습니다. `W:\inhouse\infx_hw_monitor`는 폐쇄망에서 쓰는 업데이트 경로입니다.

## 구조

단일 스레드 Win32 메시지 루프 프로그램입니다. 진입점은 `src/infx_hw_monitor.rs`이고, 단일 인스턴스 뮤텍스 → 설정 읽기 → `tray::create` → `overlay::window::create` → 메시지 루프 순서로 시작합니다.

- **상태 보관**: 오버레이(`OVERLAY`), 트레이(`TRAY`), 설정 창은 각각 thread_local `RefCell`에 있습니다. 오버레이는 `window::with(|overlay| ...)`로만 접근하며, 이미 borrow 중이면(창 프로시저 재진입) `None`을 돌려줍니다. Win32 호출은 호출 도중 다른 메시지를 다시 들여보낼 수 있으므로, borrow를 잡은 채 메시지 창을 띄우거나 다른 모듈의 borrow를 요구하는 호출을 하지 않습니다. 창 프로시저(`extern "system"`) 안의 panic은 abort입니다.
- **설정 변경 흐름**: 모든 설정 변경은 `Overlay::update_settings(change)` 한 곳을 거칩니다. 여기서 클릭 통과·표시 상태 적용, 다시 그리기, 트레이 체크 표시 동기화(`tray::sync`), `settings.json` 저장을 모두 합니다. 트레이 메뉴, 설정 창, 드래그·크기 조절이 모두 이 함수를 씁니다. 설정 창은 값이 바뀐 컨트롤 하나만 반영합니다(전체를 덮어쓰면 다른 경로로 바뀐 값을 되돌립니다).
- **수집** (`src/collector/`): `Collector::sample()`이 1초마다 `Snapshot`을 만듭니다. CPU 사용률·속도와 비NVIDIA GPU는 PDH 카운터, 메모리는 `GlobalMemoryStatusEx`, NVIDIA GPU는 NVML을 씁니다. GPU 백엔드는 시작할 때 자동으로 고릅니다. GPU 사용률을 읽지 못하면 `None`이고 화면에는 `--`로 표시합니다.
- **표시 파이프라인** (`src/overlay/`): `metrics.rs`(Snapshot → 표시 항목, 임계치 단계) → `layout.rs`(가로형·세로형·카드형 배치 계산, 순수 함수) → `render.rs`(Direct2D 소프트웨어 렌더 타깃으로 DIB에 그림) → `window.rs`(`UpdateLayeredWindow`로 표시). VRAM을 쓰지 않기 위해 하드웨어 렌더 타깃을 쓰지 않습니다. 손잡이로 하는 크기 조절은 글자 크기가 아니라 창 크기(`Settings::size`, 배율 100% 기준)를 바꾸고, `layout()`이 내용보다 큰 만큼을 여백으로 나눠 넣습니다. 항목 이름 색은 `render.rs`의 `label_color`가 이름 앞부분(CPU/RAM/GPU)으로 정합니다.
- **topmost 유지**: 작업표시줄과 경쟁하므로 foreground 변경 WinEvent hook, 지연 타이머, 1초 tick에서 topmost를 다시 적용합니다. 오버레이는 포커스를 가져가지 않습니다(`WS_EX_NOACTIVATE`).
- **아이콘**: `src/icon.rs`는 std만 쓰는 그림 함수이며, 트레이 아이콘과 `build.rs`(exe 아이콘용 `.ico` 생성, `include!`)가 함께 씁니다. exe의 매니페스트(comctl32 v6, PerMonitorV2)와 버전 리소스도 `build.rs`가 넣습니다.
- **업데이트** (`src/updater.rs`): `W:\inhouse\infx_hw_monitor`의 `install_infx_hw_monitor_v*.exe` 파일명에서 최고 버전을 고릅니다. 폴더 읽기는 별도 스레드에서 하고 결과는 채널과 `WM_UPDATE_CHECKED` 메시지로 받습니다. 새 버전은 알리기만 하고(트레이 아이콘 배지, 메뉴 항목, 오버레이 배지), 메뉴의 업데이트를 눌렀을 때만 인스톨러를 silent로 실행합니다. 메뉴의 `업데이트 확인`은 같은 확인을 바로 하고 결과를 메시지 창으로 알립니다(새 버전이 있으면 설치 여부를 묻습니다).
- **인스톨러** (`installer/infx_hw_monitor.iss`): 사용자 계정 설치(UAC 없음)입니다. 닫기(`WM_CLOSE`)는 트레이로 숨기기만 하므로, 인스톨러는 설치된 exe의 `--quit`으로 실행 중인 프로그램을 끝내고, silent 설치가 끝나면 다시 실행합니다. 버전은 `ISCC /DAppVersion=... /DAppVersionNumeric=...`으로 넘깁니다.

## 규칙

- 주석, UI 문구, 문서는 한국어 존댓말로 씁니다. `unsafe` 블록에는 `// SAFETY:` 주석을 답니다.
- 순수 로직(`version`, `updater`, `settings`, `threshold`, `overlay/layout`, `overlay/metrics`)은 TDD로 개발합니다. 수집 정확도, topmost, 트레이, 설치·업데이트 흐름은 실제 실행으로 확인합니다.
- 방어·fallback 코드는 사용자 승인 후에만 넣습니다. 승인된 것은 수집 실패 시 오류 표시 후 계속, 설정 파일 손상 시 알리고 기본값 사용(`.json.bak` 보관), 화면 밖 위치는 기본 위치로 이동, 설정 창 아이콘을 불러오지 못하면 시스템 기본 아이콘 사용, 설정 파일의 `size`가 잘못되면 그 항목만 지우고 알림입니다.
- crate를 새로 쓰거나 버전을 올릴 때는 최신 문서를 먼저 확인합니다(`windows` 0.101, `tray-icon` 0.29와 재수출되는 `muda`, `nvml-wrapper` 0.13).

## 실행 확인 요령

- 화면 캡처는 layered window가 잡히도록 `BitBlt`에 `CAPTUREBLT`를 씁니다.
- 마우스 시뮬레이션 대신 창 메시지로 확인합니다. 창 클래스는 `InfxHwMonitorOverlay`, `InfxHwMonitorSettings`, `tray_icon_app`(트레이 메뉴의 `WM_COMMAND`를 받는 창)입니다. 다만 드래그·크기 조절은 실제 커서 위치를 읽으므로 메시지로 흉내 낼 수 없습니다. 사용자가 PC를 쓰는 중에는 커서를 옮기는 시험을 하지 않고, `settings.json`의 `size`·`position`을 써 넣고 실행해 확인합니다.
- 설정 파일은 `%APPDATA%\infx\infx_hw_monitor\settings.json`, 설치 경로는 `%LOCALAPPDATA%\Programs\infx\infx_hw_monitor`입니다.
- PowerShell `Start-Process -Wait`는 인스톨러가 띄운 앱까지 기다리므로 `-PassThru`와 `WaitForExit`을 씁니다.
