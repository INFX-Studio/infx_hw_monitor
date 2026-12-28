# INFX HW Monitor

CPU, 메모리, GPU 사용량을 화면 위 오버레이로 항상 보여 주는 Windows 전용 프로그램입니다.

## 빌드

Rust toolchain(MSVC)과 git이 필요합니다. 버전의 커밋 수를 git에서 읽으므로 git 저장소 안에서 빌드해야 합니다.

```
cargo build --release
target\release\infx_hw_monitor.exe --version
```

## 릴리스

Inno Setup 6과 `gh` CLI가 필요합니다. 모든 변경을 커밋하고 push한 뒤 실행합니다.

```
build-new-release.bat
```

release 빌드, 인스톨러 생성(`installer\output`), GitHub Release 등록을 차례로 합니다. 폐쇄망의 `W:\inhouse\infx_hw_monitor`에는 인스톨러를 따로 전달해 둡니다. `--no-github`를 붙이면 GitHub Release 등록을 건너뜁니다.

## 설치와 업데이트

`install_infx_hw_monitor_v0.000.exe`를 실행하면 사용자 계정에 설치되고 Windows에 로그인할 때 자동으로 실행됩니다. 새 버전이 있으면 트레이 아이콘과 오버레이에 표시가 붙고, 트레이 우클릭 메뉴의 `업데이트`를 누르면 설치됩니다.

## 버전

형식은 `v<메이저>.<커밋 수>`입니다. 예: `v0.123`

## 문서

요구사항과 개발계획은 [DEV_PLAN_GUIDE.md](DEV_PLAN_GUIDE.md)를 참고하십시오.
