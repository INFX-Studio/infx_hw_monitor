# INFX HW Monitor

CPU, 메모리, GPU 사용량을 화면 위 오버레이로 항상 보여 주는 Windows 전용 프로그램입니다.

## 빌드

Rust toolchain(MSVC)과 git이 필요합니다. 버전의 커밋 수를 git에서 읽으므로 git 저장소 안에서 빌드해야 합니다.

```
cargo build --release
target\release\infx_hw_monitor.exe --version
```

## 버전

형식은 `v<메이저>.<커밋 수>`입니다. 예: `v0.123`

## 문서

요구사항과 개발계획은 [DEV_PLAN_GUIDE.md](DEV_PLAN_GUIDE.md)를 참고하십시오.
