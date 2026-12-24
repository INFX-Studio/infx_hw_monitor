//! INFX HW Monitor 진입점입니다.

// 콘솔 창 없이 실행합니다. `--version`, `--dump`는 부모 콘솔에 출력합니다.
#![windows_subsystem = "windows"]

mod collector;
mod icon;
mod overlay;
mod settings;
mod settings_window;
mod threshold;
mod tray;
mod updater;
mod version;

use std::error::Error;
use std::thread::sleep;
use std::time::Duration;

use windows::Win32::Foundation::{ERROR_ALREADY_EXISTS, GetLastError};
use windows::Win32::System::Console::{
    ATTACH_PARENT_PROCESS, AttachConsole, GetStdHandle, STD_OUTPUT_HANDLE,
};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::WindowsAndMessaging::{
    DispatchMessageW, GetMessageW, MB_ICONERROR, MB_ICONWARNING, MSG, TranslateMessage,
};

use windows::core::w;

use collector::{Collector, GpuMode};
use overlay::window;
use version::Version;

const SAMPLE_INTERVAL: Duration = Duration::from_secs(1);
const GIB: f64 = (1u64 << 30) as f64;

fn main() {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let has = |flag: &str| args.iter().any(|arg| arg == flag);

    if has("--quit") {
        // 인스톨러가 파일을 바꾸거나 제거하기 전에 실행 중인 프로그램을 끝낼 때 씁니다.
        std::process::exit(if window::quit_running() { 0 } else { 1 });
    }

    if has("--version") || has("--dump") {
        // 출력을 파일이나 파이프로 돌린 경우에는 그대로 출력합니다. 이때 콘솔에 붙으면 출력이
        // 콘솔로 바뀌어 배치 파일 등에서 읽지 못하므로, 돌린 곳이 없을 때만 부모 콘솔에 붙습니다.
        // SAFETY: 별도 전제 조건이 없습니다.
        unsafe {
            let redirected =
                GetStdHandle(STD_OUTPUT_HANDLE).is_ok_and(|handle| !handle.0.is_null());
            if !redirected {
                let _ = AttachConsole(ATTACH_PARENT_PROCESS);
            }
        }

        if has("--version") {
            println!("{}", Version::current());
            return;
        }
        let mode = if has("--pdh") {
            GpuMode::PdhOnly
        } else {
            GpuMode::Auto
        };
        if let Err(e) = dump(mode) {
            eprintln!("오류: {e}");
            std::process::exit(1);
        }
        return;
    }

    if let Err(e) = run() {
        window::notify(&format!("시작하지 못했습니다.\n{e}"), MB_ICONERROR);
        std::process::exit(1);
    }
}

/// 오버레이를 띄우고 메시지 루프를 돕니다.
fn run() -> Result<(), Box<dyn Error>> {
    // 이미 실행 중이면 조용히 끝냅니다.
    // SAFETY: 이름 문자열은 상수이고, 만든 핸들은 프로세스가 끝날 때까지 유지합니다.
    let _mutex = unsafe { CreateMutexW(None, false, w!("Local\\InfxHwMonitorSingleInstance"))? };
    // SAFETY: 바로 앞 호출의 오류 코드를 읽습니다.
    if unsafe { GetLastError() } == ERROR_ALREADY_EXISTS {
        return Ok(());
    }

    let settings_path = settings::path();
    let (settings, notice) = settings::load(&settings_path);
    if let Some(notice) = notice {
        window::notify(&notice, MB_ICONWARNING);
    }
    tray::create(&settings)?;
    window::create(settings, settings_path)?;

    let mut message = MSG::default();
    // SAFETY: message는 유효한 출력 포인터입니다. WM_QUIT을 받으면 0, 오류면 -1을 돌려줍니다.
    while unsafe { GetMessageW(&mut message, None, 0, 0) }.0 > 0 {
        // 설정 창의 Tab 이동 등은 대화 상자 방식으로 처리합니다.
        if settings_window::handle_dialog_message(&message) {
            continue;
        }
        // SAFETY: GetMessageW가 채운 메시지를 그대로 넘깁니다.
        unsafe {
            let _ = TranslateMessage(&message);
            DispatchMessageW(&message);
        }
    }
    Ok(())
}

/// 수집한 값을 1초마다 콘솔에 출력합니다. Ctrl+C로 끝냅니다.
fn dump(mode: GpuMode) -> Result<(), Box<dyn Error>> {
    let collector = Collector::new(mode)?;
    println!(
        "INFX HW Monitor {} (GPU 수집: {})",
        Version::current(),
        collector.gpu_backend_name()
    );

    loop {
        sleep(SAMPLE_INTERVAL);
        let snapshot = collector.sample()?;
        let mut line = format!(
            "CPU {:3.0}% {:.2}GHz | MEM {:3.0}%",
            snapshot.cpu_percent, snapshot.cpu_ghz, snapshot.mem_percent
        );
        for (index, gpu) in snapshot.gpus.iter().enumerate() {
            let util = match gpu.util_percent {
                Some(percent) => format!("{percent:3.0}%"),
                None => " --%".to_string(),
            };
            line += &format!(
                " | GPU{index} {util} {:.1}/{:.1}GB ({})",
                gpu.mem_used as f64 / GIB,
                gpu.mem_total as f64 / GIB,
                gpu.name
            );
        }
        println!("{line}");
    }
}
