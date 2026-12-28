//! 오버레이 창입니다. 테두리 없는 always-on-top layered window로 만듭니다.

use std::cell::{Cell, RefCell};
use std::error::Error;
use std::path::{Path, PathBuf};
use std::sync::mpsc::{Receiver, Sender, channel};

use windows::Win32::Foundation::{
    COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, POINT, RECT, SIZE, WPARAM,
};
use windows::Win32::Foundation::{CloseHandle, WAIT_OBJECT_0};
use windows::Win32::Graphics::Gdi::{
    AC_SRC_ALPHA, AC_SRC_OVER, BLENDFUNCTION, MONITOR_DEFAULTTONULL, MonitorFromRect,
    ScreenToClient,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::System::Threading::{OpenProcess, PROCESS_SYNCHRONIZE, WaitForSingleObject};
use windows::Win32::UI::Accessibility::{HWINEVENTHOOK, SetWinEventHook};
use windows::Win32::UI::HiDpi::GetDpiForWindow;
use windows::Win32::UI::Input::KeyboardAndMouse::{ReleaseCapture, SetCapture};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DefWindowProcW, DestroyWindow, EVENT_SYSTEM_FOREGROUND, GWL_EXSTYLE,
    GetCursorPos, GetWindowLongPtrW, GetWindowRect, HTCLIENT, HWND_TOPMOST, IDC_ARROW,
    IDC_SIZENWSE, IDYES, KillTimer, LoadCursorW, MA_NOACTIVATE, MB_ICONERROR, MB_ICONINFORMATION,
    MB_ICONQUESTION, MB_ICONWARNING, MB_OK, MB_SETFOREGROUND, MB_TOPMOST, MB_YESNO,
    MESSAGEBOX_STYLE, MessageBoxW, PostQuitMessage, RegisterClassExW, SPI_GETWORKAREA, SW_HIDE,
    SW_SHOWNOACTIVATE, SWP_NOACTIVATE, SWP_NOMOVE, SWP_NOSIZE, SWP_NOZORDER, SetCursor, SetTimer,
    SetWindowLongPtrW, SetWindowPos, ShowWindow, SystemParametersInfoW, ULW_ALPHA,
    UpdateLayeredWindow, WINEVENT_OUTOFCONTEXT, WM_CAPTURECHANGED, WM_CLOSE, WM_DESTROY,
    WM_DPICHANGED, WM_LBUTTONDOWN, WM_LBUTTONUP, WM_MOUSEACTIVATE, WM_MOUSEMOVE, WM_RBUTTONUP,
    WM_SETCURSOR, WM_TIMER, WNDCLASSEXW, WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW,
    WS_EX_TOPMOST, WS_EX_TRANSPARENT, WS_POPUP,
};
use windows::Win32::UI::WindowsAndMessaging::{
    FindWindowW, GetWindowThreadProcessId, PostMessageW, WM_APP,
};
use windows::core::PCWSTR;
use windows::core::{HSTRING, w};

use super::layout::layout;
use super::metrics::{Levels, Metric, Value};
use super::render::{Decorations, Renderer};
use crate::collector::{Collector, GpuMode};
use crate::settings::{self, Settings};
use crate::threshold::Level;
use crate::tray;
use crate::updater::{self, CheckResult};
use crate::version::Version;

const APP_NAME: &str = "INFX HW Monitor";

/// 값을 수집하고 다시 그리는 주기 타이머입니다.
const TIMER_SAMPLE: usize = 1;
/// 다른 창이 앞으로 나온 직후 topmost를 한 번 더 적용하는 타이머입니다.
const TIMER_TOPMOST: usize = 2;
/// 새 버전을 확인하는 타이머입니다.
const TIMER_UPDATE: usize = 3;

const SAMPLE_INTERVAL_MS: u32 = 1000;
/// 시작 직후 첫 수집까지의 간격입니다. 사용률 계산에는 두 번의 수집이 필요합니다.
const FIRST_SAMPLE_DELAY_MS: u32 = 300;
const TOPMOST_DELAY_MS: u32 = 150;
/// 기본 위치에서 작업 영역 가장자리까지의 여백(픽셀)입니다.
const DEFAULT_MARGIN: i32 = 12;

thread_local! {
    static OVERLAY: RefCell<Option<Overlay>> = const { RefCell::new(None) };
    /// WinEvent 콜백에서 쓰는 오버레이 창 핸들입니다.
    static OVERLAY_HWND: Cell<isize> = const { Cell::new(0) };
    /// 새 버전 확인 결과를 주고받는 통로입니다. 확인은 다른 스레드에서 하고 결과만 이 스레드에서 받습니다.
    static UPDATE_CHANNEL: (Sender<Checked>, Receiver<Checked>) = channel();
}

/// 마우스 드래그 상태입니다.
enum Drag {
    None,
    /// 창을 옮기는 중입니다. 창 왼쪽 위에서 커서까지의 거리를 기억합니다.
    Move {
        offset: POINT,
    },
    /// 오른쪽 아래 손잡이로 크기를 바꾸는 중입니다.
    Resize {
        start_cursor: POINT,
        start_size: (i32, i32),
    },
}

pub struct Overlay {
    hwnd: HWND,
    renderer: Renderer,
    collector: Collector,
    levels: Levels,
    metrics: Vec<Metric>,
    settings: Settings,
    settings_path: PathBuf,
    dpi: u32,
    size: (i32, i32),
    /// 여백 없이 내용만 담을 때의 창 크기(픽셀)입니다.
    natural_size: (f32, f32),
    /// 크기 조절 손잡이가 놓이는 영역의 오른쪽 아래 모서리(창 안 좌표)입니다.
    grip_corner: (i32, i32),
    drag: Drag,
    /// 첫 수집을 마치고 창을 화면에 놓았는지 여부입니다.
    placed: bool,
    update_available: bool,
}

/// 오류를 메시지 창으로 알립니다.
pub fn notify(text: &str, style: MESSAGEBOX_STYLE) {
    // SAFETY: 문자열은 호출 동안 유효합니다.
    unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(text),
            &HSTRING::from(APP_NAME),
            MB_OK | style,
        );
    }
}

/// 메시지 창으로 예/아니요를 묻습니다. 예를 고르면 `true`를 돌려줍니다.
fn ask(text: &str) -> bool {
    // SAFETY: 문자열은 호출 동안 유효합니다.
    let choice = unsafe {
        MessageBoxW(
            None,
            &HSTRING::from(text),
            &HSTRING::from(APP_NAME),
            MB_YESNO | MB_ICONQUESTION | MB_SETFOREGROUND | MB_TOPMOST,
        )
    };
    choice == IDYES
}

/// 계속 실행할 수 없는 오류를 알리고 메시지 루프를 끝냅니다.
fn fail(error: &dyn Error) {
    notify(&format!("오류가 발생해 종료합니다.\n{error}"), MB_ICONERROR);
    // SAFETY: 메시지 루프가 있는 스레드에서 호출합니다.
    unsafe { PostQuitMessage(1) };
}

/// 오버레이 창을 만들고 주기 수집을 시작합니다. 메시지 루프가 있는 스레드에서 호출합니다.
pub fn create(settings: Settings, settings_path: PathBuf) -> Result<(), Box<dyn Error>> {
    let collector = Collector::new(GpuMode::Auto)?;
    let renderer = Renderer::new()?;

    // SAFETY: 창 클래스와 창을 유효한 인자로 만들고, 만든 핸들만 사용합니다.
    let hwnd = unsafe {
        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let class_name = CLASS_NAME;
        RegisterClassExW(&WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: class_name,
            ..Default::default()
        });
        let hwnd = CreateWindowExW(
            // TOOLWINDOW: 작업표시줄에 단추를 만들지 않습니다.
            // NOACTIVATE: 오버레이를 클릭해도 작업 중인 창의 포커스를 뺏지 않습니다.
            WS_EX_LAYERED | WS_EX_TOPMOST | WS_EX_TOOLWINDOW | WS_EX_NOACTIVATE,
            class_name,
            &HSTRING::from(APP_NAME),
            WS_POPUP,
            0,
            0,
            0,
            0,
            None,
            None,
            Some(instance),
            None,
        )?;
        SetTimer(Some(hwnd), TIMER_SAMPLE, FIRST_SAMPLE_DELAY_MS, None);
        // 다른 창이 앞으로 나올 때마다 topmost를 다시 적용합니다.
        SetWinEventHook(
            EVENT_SYSTEM_FOREGROUND,
            EVENT_SYSTEM_FOREGROUND,
            None,
            Some(foreground_changed),
            0,
            0,
            WINEVENT_OUTOFCONTEXT,
        );
        hwnd
    };

    // SAFETY: hwnd는 방금 만든 유효한 창입니다.
    let dpi = unsafe { GetDpiForWindow(hwnd) };
    let overlay = Overlay {
        hwnd,
        renderer,
        collector,
        levels: Levels::default(),
        metrics: Vec::new(),
        settings,
        settings_path,
        dpi,
        size: (0, 0),
        natural_size: (0.0, 0.0),
        grip_corner: (0, 0),
        drag: Drag::None,
        placed: false,
        update_available: false,
    };
    overlay.apply_click_through();

    OVERLAY_HWND.set(hwnd.0 as isize);
    OVERLAY.set(Some(overlay));

    // 시작할 때 한 번, 그 뒤로는 주기적으로 새 버전을 확인합니다.
    // SAFETY: hwnd는 방금 만든 유효한 창입니다.
    unsafe { SetTimer(Some(hwnd), TIMER_UPDATE, updater::CHECK_INTERVAL_MS, None) };
    check_update(false);
    Ok(())
}

/// 다른 스레드에서 끝낸 새 버전 확인 결과입니다.
struct Checked {
    result: CheckResult,
    /// 사용자가 메뉴에서 직접 확인을 눌렀는지 여부입니다. 직접 눌렀을 때만 결과를 창으로 알립니다.
    manual: bool,
}

/// 메뉴의 업데이트 확인을 눌렀을 때 호출합니다. 결과가 나오면 창으로 알립니다.
pub fn check_update_now() {
    check_update(true);
}

/// 새 버전이 있는지 확인합니다.
/// 네트워크 드라이브가 늦게 응답해도 화면이 멈추지 않도록 다른 스레드에서 폴더를 읽고,
/// 결과는 `WM_UPDATE_CHECKED` 메시지로 알립니다.
fn check_update(manual: bool) {
    let hwnd = OVERLAY_HWND.get();
    let sender = UPDATE_CHANNEL.with(|(sender, _)| sender.clone());
    std::thread::spawn(move || {
        let result = updater::check(Path::new(updater::INSTALLER_DIR), Version::current());
        if sender.send(Checked { result, manual }).is_ok() {
            // SAFETY: 창이 이미 없어졌으면 실패할 뿐이고, 프로그램이 끝나는 중이므로 결과는 버립니다.
            let _ = unsafe {
                PostMessageW(
                    Some(HWND(hwnd as *mut _)),
                    WM_UPDATE_CHECKED,
                    WPARAM(0),
                    LPARAM(0),
                )
            };
        }
    });
}

/// 새 버전 확인 결과를 트레이와 오버레이에 반영합니다.
fn on_update_checked() {
    // 우클릭 메뉴가 떠 있으면 결과를 통로에 둔 채 미루고, 메뉴가 닫힌 뒤에 반영합니다.
    if tray::is_menu_open() {
        return;
    }
    let checked: Vec<Checked> = UPDATE_CHANNEL.with(|(_, receiver)| receiver.try_iter().collect());
    let Some((latest, manual)) = pick_results(checked) else {
        return;
    };
    let available = latest.update.is_some();
    if let Err(e) = tray::set_update(latest.update) {
        fail(e.as_ref());
        return;
    }
    with(|overlay| overlay.set_update_available(available));

    let Some(result) = manual else {
        return;
    };
    // 여기서부터는 메시지 창을 띄우므로 오버레이와 트레이를 빌리지 않은 상태여야 합니다.
    // 결과가 늦게 와서 사용자가 다른 창을 쓰고 있어도 보이도록 맨 앞에 띄웁니다.
    match (
        &result.update,
        updater::no_update_message(&result, Version::current()),
    ) {
        (Some(update), _) => {
            let question = format!(
                "새 버전 {}이(가) 있습니다. (현재 {})\n지금 업데이트하시겠습니까?",
                update.version,
                Version::current()
            );
            // 창이 떠 있는 동안 다른 확인 결과가 들어와도, 물어본 그 인스톨러를 실행합니다.
            if ask(&question) {
                tray::launch_update(&update.path);
            }
        }
        (None, Some(message)) => {
            notify(&message, MB_ICONINFORMATION | MB_SETFOREGROUND | MB_TOPMOST)
        }
        (None, None) => {}
    }
}

/// 쌓인 확인 결과에서 화면 표시에 쓸 결과와 창으로 알릴 결과를 고릅니다.
/// 표시(배지·메뉴 항목)에는 가장 마지막 결과를 쓰고, 창으로는 사용자가 직접 누른 확인 중
/// 가장 마지막 결과를 알립니다. 직접 누른 확인이 없으면 창으로 알리지 않습니다.
fn pick_results(checked: Vec<Checked>) -> Option<(CheckResult, Option<CheckResult>)> {
    let manual = checked
        .iter()
        .rev()
        .find(|checked| checked.manual)
        .map(|checked| checked.result.clone());
    let latest = checked.into_iter().next_back()?.result;
    Some((latest, manual))
}

/// 오버레이 상태에 접근합니다. 오버레이가 없거나 이미 사용 중이면 `None`을 돌려줍니다.
pub fn with<T>(f: impl FnOnce(&mut Overlay) -> T) -> Option<T> {
    OVERLAY.with(|cell| {
        let mut guard = cell.try_borrow_mut().ok()?;
        guard.as_mut().map(f)
    })
}

impl Overlay {
    pub fn settings(&self) -> &Settings {
        &self.settings
    }

    /// 설정을 바꾸고 화면과 설정 파일에 바로 반영합니다.
    pub fn update_settings(&mut self, change: impl FnOnce(&mut Settings)) {
        change(&mut self.settings);
        self.apply_click_through();
        self.apply_visibility();
        if let Err(e) = self.render() {
            return fail(&e);
        }
        tray::sync(&self.settings);
        self.save_settings();
    }

    /// 새 버전이 있다는 표시를 켜거나 끕니다.
    pub fn set_update_available(&mut self, available: bool) {
        if self.update_available != available {
            self.update_available = available;
            if let Err(e) = self.render() {
                fail(&e);
            }
        }
    }

    fn save_settings(&self) {
        if let Err(e) = settings::save(&self.settings, &self.settings_path) {
            notify(
                &format!(
                    "설정을 저장하지 못했습니다.\n{}\n{e}",
                    self.settings_path.display()
                ),
                MB_ICONWARNING,
            );
        }
    }

    /// 값을 수집하고 다시 그립니다.
    fn tick(&mut self) -> windows::core::Result<()> {
        self.metrics = match self.collector.sample() {
            Ok(snapshot) => self.levels.metrics(&snapshot, &self.settings.thresholds),
            Err(e) => vec![Metric {
                label: String::new(),
                values: vec![Value {
                    text: format!("수집 오류: {e}"),
                    template: "",
                    level: Level::Danger,
                    bar: None,
                }],
            }],
        };
        self.render()?;

        if !self.placed {
            self.placed = true;
            self.place()?;
            self.apply_visibility();
            // SAFETY: hwnd는 유효한 창입니다. 같은 ID로 다시 설정하면 주기가 바뀝니다.
            unsafe { SetTimer(Some(self.hwnd), TIMER_SAMPLE, SAMPLE_INTERVAL_MS, None) };
        }
        self.raise();
        Ok(())
    }

    /// 현재 값과 설정으로 창 내용을 다시 그립니다.
    /// 창 크기는 내용에 맞추되, 사용자가 정한 크기가 더 크면 그 크기를 씁니다.
    fn render(&mut self) -> windows::core::Result<()> {
        let font_pixels = self.settings.font_size * self.dpi as f32 / 96.0;
        self.renderer
            .set_font(&self.settings.font_family, font_pixels)?;
        let scale = self.dpi as f32 / 96.0;
        let min_size = self
            .settings
            .size
            .map_or((0.0, 0.0), |(w, h)| (w * scale, h * scale));
        self.natural_size = self.renderer.with_measure(|measure| {
            let natural = layout(self.settings.style, &self.metrics, measure, (0.0, 0.0));
            (natural.width, natural.height)
        });
        let layout = self
            .renderer
            .with_measure(|measure| layout(self.settings.style, &self.metrics, measure, min_size));
        let decorations = Decorations {
            grip: self.is_interactive(),
            update_badge: self.update_available,
        };
        let (dc, width, height) = self.renderer.draw(&layout, decorations)?;
        self.size = (width, height);
        let frame = layout.frame();
        self.grip_corner = (frame.right().ceil() as i32, frame.bottom().ceil() as i32);

        let blend = BLENDFUNCTION {
            BlendOp: AC_SRC_OVER as u8,
            BlendFlags: 0,
            SourceConstantAlpha: (f32::from(self.settings.opacity) / 100.0 * 255.0).round() as u8,
            AlphaFormat: AC_SRC_ALPHA as u8,
        };
        // SAFETY: dc에는 width×height 크기의 그림이 있고, 포인터 인자는 호출 동안 유효합니다.
        unsafe {
            UpdateLayeredWindow(
                self.hwnd,
                None,
                None,
                Some(&SIZE {
                    cx: width,
                    cy: height,
                }),
                Some(dc),
                Some(&POINT::default()),
                COLORREF(0),
                Some(&blend),
                ULW_ALPHA,
            )
        }
    }

    /// 드래그로 옮기거나 크기를 바꿀 수 있는 상태인지 여부입니다.
    fn is_interactive(&self) -> bool {
        !self.settings.locked && !self.settings.click_through
    }

    /// 창을 저장된 위치에 놓습니다. 저장된 위치가 없거나 화면 밖이면 기본 위치에 놓습니다.
    fn place(&mut self) -> windows::core::Result<()> {
        let (width, height) = self.size;
        let saved = self.settings.position.filter(|&(x, y)| {
            let rect = RECT {
                left: x,
                top: y,
                right: x + width,
                bottom: y + height,
            };
            // SAFETY: rect는 유효한 포인터입니다.
            !unsafe { MonitorFromRect(&rect, MONITOR_DEFAULTTONULL) }.is_invalid()
        });
        let (x, y) = saved.unwrap_or_else(|| {
            // 주 모니터 작업 영역의 오른쪽 아래입니다.
            let mut area = RECT::default();
            // SAFETY: area는 RECT 크기의 유효한 출력 포인터입니다.
            let found = unsafe {
                SystemParametersInfoW(
                    SPI_GETWORKAREA,
                    0,
                    Some((&raw mut area).cast()),
                    Default::default(),
                )
            };
            match found {
                Ok(()) => (
                    area.right - width - DEFAULT_MARGIN,
                    area.bottom - height - DEFAULT_MARGIN,
                ),
                Err(_) => (DEFAULT_MARGIN, DEFAULT_MARGIN),
            }
        });
        self.move_to(x, y)
    }

    /// 창을 옮깁니다. 배율이 다른 모니터로 넘어갔으면 새 배율로 다시 그립니다.
    fn move_to(&mut self, x: i32, y: i32) -> windows::core::Result<()> {
        // SAFETY: hwnd는 유효한 창입니다.
        let dpi = unsafe {
            SetWindowPos(
                self.hwnd,
                None,
                x,
                y,
                0,
                0,
                SWP_NOSIZE | SWP_NOZORDER | SWP_NOACTIVATE,
            )?;
            // 이 호출 안에서 오는 WM_DPICHANGED는 오버레이 상태를 쓰는 중이라 처리하지
            // 못하므로 여기서 직접 확인합니다.
            GetDpiForWindow(self.hwnd)
        };
        if dpi != self.dpi {
            self.dpi = dpi;
            self.render()?;
        }
        Ok(())
    }

    /// 다른 topmost 창(작업표시줄 등) 위로 다시 올립니다.
    fn raise(&self) {
        raise(self.hwnd);
    }

    fn apply_visibility(&self) {
        if !self.placed {
            return;
        }
        let command = if self.settings.visible {
            SW_SHOWNOACTIVATE
        } else {
            SW_HIDE
        };
        // SAFETY: hwnd는 유효한 창입니다.
        let _ = unsafe { ShowWindow(self.hwnd, command) };
    }

    /// 클릭 통과 설정에 맞춰 창 스타일을 바꿉니다.
    fn apply_click_through(&self) {
        // SAFETY: hwnd는 유효한 창입니다.
        unsafe {
            let style = GetWindowLongPtrW(self.hwnd, GWL_EXSTYLE);
            let transparent = WS_EX_TRANSPARENT.0 as isize;
            let style = if self.settings.click_through {
                style | transparent
            } else {
                style & !transparent
            };
            SetWindowLongPtrW(self.hwnd, GWL_EXSTYLE, style);
        }
    }

    /// 창 안의 점이 크기 조절 손잡이 위에 있는지 여부입니다.
    fn in_grip(&self, point: POINT) -> bool {
        let grip = (self.renderer.line_height() * 0.6).max(10.0) as i32;
        let (right, bottom) = self.grip_corner;
        (right - grip..=right).contains(&point.x) && (bottom - grip..=bottom).contains(&point.y)
    }

    fn begin_drag(&mut self, client: POINT) {
        if !self.is_interactive() {
            return;
        }
        self.drag = if self.in_grip(client) {
            Drag::Resize {
                start_cursor: cursor_position(),
                start_size: self.size,
            }
        } else {
            Drag::Move { offset: client }
        };
        // SAFETY: hwnd는 유효한 창입니다.
        unsafe { SetCapture(self.hwnd) };
    }

    fn drag_to(&mut self, cursor: POINT) -> windows::core::Result<()> {
        match self.drag {
            Drag::None => {}
            Drag::Move { offset } => self.move_to(cursor.x - offset.x, cursor.y - offset.y)?,
            Drag::Resize {
                start_cursor,
                start_size,
            } => {
                // 창의 오른쪽 아래 모서리가 커서를 그대로 따라갑니다. 글자 크기는 바뀌지 않고
                // 내용보다 커진 만큼이 여백이 됩니다. 내용보다 작게는 줄어들지 않습니다.
                let scale = self.dpi as f32 / 96.0;
                let size = dragged_size(start_size, start_cursor, cursor, scale);
                if self.settings.size != Some(size) {
                    self.settings.size = Some(size);
                    self.render()?;
                }
            }
        }
        Ok(())
    }

    /// 드래그를 끝내고 위치와 창 크기를 저장합니다.
    fn end_drag(&mut self) {
        if matches!(self.drag, Drag::None) {
            return;
        }
        let resized = matches!(self.drag, Drag::Resize { .. });
        self.drag = Drag::None;
        // SAFETY: 이 스레드가 가진 캡처를 놓습니다.
        let _ = unsafe { ReleaseCapture() };

        if resized {
            // 내용 크기까지 줄였으면 정한 크기를 지워, 다시 내용에 맞춰지게 합니다.
            let scale = self.dpi as f32 / 96.0;
            self.settings.size = fitted_size(self.settings.size, self.natural_size, scale);
        }

        let mut rect = RECT::default();
        // SAFETY: hwnd는 유효한 창이고 rect는 유효한 출력 포인터입니다.
        if unsafe { GetWindowRect(self.hwnd, &mut rect) }.is_ok() {
            self.settings.position = Some((rect.left, rect.top));
        }
        self.save_settings();
    }
}

/// 오버레이 창의 클래스 이름입니다.
const CLASS_NAME: PCWSTR = w!("InfxHwMonitorOverlay");

/// 다른 프로세스(`--quit`)가 보내는 종료 요청 메시지입니다.
const WM_QUIT_REQUEST: u32 = WM_APP + 1;

/// 새 버전 확인이 끝났음을 알리는 메시지입니다.
const WM_UPDATE_CHECKED: u32 = WM_APP + 2;

/// 종료 요청 뒤 프로그램이 끝나기를 기다리는 시간(밀리초)입니다.
const QUIT_WAIT_MS: u32 = 15_000;

/// 실행 중인 프로그램에 종료를 요청하고 끝날 때까지 기다립니다. 인스톨러가 파일을 바꾸기 전에 씁니다.
/// 실행 중인 프로그램이 없거나 끝났으면 `true`, 기다려도 끝나지 않았으면 `false`를 돌려줍니다.
pub fn quit_running() -> bool {
    // SAFETY: 클래스 이름은 유효한 문자열이고, 받은 창 핸들과 프로세스 핸들은 이 블록 안에서만 씁니다.
    unsafe {
        let Ok(hwnd) = FindWindowW(CLASS_NAME, None) else {
            return true;
        };
        let mut pid = 0;
        GetWindowThreadProcessId(hwnd, Some(&mut pid));
        let Ok(process) = OpenProcess(PROCESS_SYNCHRONIZE, false, pid) else {
            // 창을 찾은 뒤 그 사이에 프로그램이 끝났습니다.
            return true;
        };
        let _ = PostMessageW(Some(hwnd), WM_QUIT_REQUEST, WPARAM(0), LPARAM(0));
        let exited = WaitForSingleObject(process, QUIT_WAIT_MS) == WAIT_OBJECT_0;
        let _ = CloseHandle(process);
        exited
    }
}

/// 프로그램을 끝냅니다. 트레이 메뉴의 종료에서 호출합니다.
pub fn quit() {
    let hwnd = HWND(OVERLAY_HWND.get() as *mut _);
    // SAFETY: 오버레이 창을 없애면 WM_DESTROY에서 메시지 루프를 끝냅니다.
    let _ = unsafe { DestroyWindow(hwnd) };
}

/// 손잡이를 끌었을 때의 창 크기(배율 100% 기준)를 구합니다.
/// 커서가 움직인 만큼 그대로 커지거나 작아지므로 창의 오른쪽 아래 모서리가 커서를 따라갑니다.
fn dragged_size(
    start_size: (i32, i32),
    start_cursor: POINT,
    cursor: POINT,
    scale: f32,
) -> (f32, f32) {
    (
        (start_size.0 + cursor.x - start_cursor.x).max(1) as f32 / scale,
        (start_size.1 + cursor.y - start_cursor.y).max(1) as f32 / scale,
    )
}

/// 사용자가 정한 창 크기(배율 100% 기준)가 내용 크기(픽셀)보다 큰 방향이 없으면 `None`을 돌려줍니다.
fn fitted_size(size: Option<(f32, f32)>, natural: (f32, f32), scale: f32) -> Option<(f32, f32)> {
    size.filter(|&(w, h)| w * scale > natural.0 || h * scale > natural.1)
}

fn cursor_position() -> POINT {
    let mut point = POINT::default();
    // SAFETY: point는 유효한 출력 포인터입니다.
    let _ = unsafe { GetCursorPos(&mut point) };
    point
}

fn raise(hwnd: HWND) {
    // SAFETY: hwnd는 유효한 창입니다.
    let _ = unsafe {
        SetWindowPos(
            hwnd,
            Some(HWND_TOPMOST),
            0,
            0,
            0,
            0,
            SWP_NOMOVE | SWP_NOSIZE | SWP_NOACTIVATE,
        )
    };
}

/// lParam의 하위·상위 16비트에서 부호 있는 좌표를 읽습니다.
fn point_from_lparam(lparam: LPARAM) -> POINT {
    POINT {
        x: i32::from(lparam.0 as u16 as i16),
        y: i32::from((lparam.0 >> 16) as u16 as i16),
    }
}

/// 다른 창이 앞으로 나왔을 때 호출됩니다.
extern "system" fn foreground_changed(
    _hook: HWINEVENTHOOK,
    _event: u32,
    _hwnd: HWND,
    _object: i32,
    _child: i32,
    _thread: u32,
    _time: u32,
) {
    let hwnd = HWND(OVERLAY_HWND.get() as *mut _);
    if hwnd.is_invalid() {
        return;
    }
    raise(hwnd);
    // 작업표시줄은 클릭된 뒤 조금 늦게 자신을 앞으로 올리므로 잠시 뒤에 한 번 더 올립니다.
    // SAFETY: hwnd는 유효한 창입니다.
    unsafe { SetTimer(Some(hwnd), TIMER_TOPMOST, TOPMOST_DELAY_MS, None) };
}

extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_QUIT_REQUEST => {
            quit();
            return LRESULT(0);
        }
        WM_UPDATE_CHECKED => {
            on_update_checked();
            return LRESULT(0);
        }
        // 오버레이를 우클릭하면 트레이와 같은 메뉴를 엽니다.
        // 메뉴가 떠 있는 동안에도 수집과 그리기가 이어지도록 오버레이 상태를 빌리지 않고 엽니다.
        WM_RBUTTONUP => {
            tray::show_menu(hwnd);
            // 메뉴가 떠 있는 동안 미뤄 둔 새 버전 확인 결과를 반영합니다.
            on_update_checked();
            return LRESULT(0);
        }
        WM_TIMER if wparam.0 == TIMER_UPDATE => {
            check_update(false);
            return LRESULT(0);
        }
        _ => {}
    }
    let handled = with(|overlay| -> Option<LRESULT> {
        let result = match message {
            WM_TIMER if wparam.0 == TIMER_SAMPLE => overlay.tick(),
            WM_TIMER if wparam.0 == TIMER_TOPMOST => {
                // SAFETY: hwnd는 유효한 창입니다.
                let _ = unsafe { KillTimer(Some(hwnd), TIMER_TOPMOST) };
                overlay.raise();
                Ok(())
            }
            WM_MOUSEACTIVATE => return Some(LRESULT(MA_NOACTIVATE as isize)),
            WM_LBUTTONDOWN => {
                overlay.begin_drag(point_from_lparam(lparam));
                Ok(())
            }
            WM_MOUSEMOVE => overlay.drag_to(cursor_position()),
            WM_LBUTTONUP | WM_CAPTURECHANGED => {
                overlay.end_drag();
                Ok(())
            }
            WM_SETCURSOR if (lparam.0 as u32 & 0xFFFF) == HTCLIENT => {
                let mut point = cursor_position();
                // SAFETY: hwnd는 유효한 창이고 point는 유효한 포인터입니다.
                let _ = unsafe { ScreenToClient(hwnd, &mut point) };
                let cursor = if overlay.is_interactive() && overlay.in_grip(point) {
                    IDC_SIZENWSE
                } else {
                    IDC_ARROW
                };
                // SAFETY: 시스템 커서를 불러와 설정합니다.
                unsafe {
                    if let Ok(cursor) = LoadCursorW(None, cursor) {
                        SetCursor(Some(cursor));
                    }
                }
                return Some(LRESULT(1));
            }
            WM_DPICHANGED => {
                overlay.dpi = (wparam.0 & 0xFFFF) as u32;
                overlay.render()
            }
            // 닫기 요청(Alt+F4 등)으로는 종료하지 않고 오버레이를 숨겨 트레이로 들어갑니다.
            // 종료는 트레이 메뉴에서만 합니다.
            WM_CLOSE => {
                overlay.update_settings(|settings| settings.visible = false);
                Ok(())
            }
            _ => return None,
        };
        if let Err(e) = result {
            fail(&e);
        }
        Some(LRESULT(0))
    });

    match handled.flatten() {
        Some(result) => result,
        None => {
            if message == WM_DESTROY {
                // SAFETY: 메시지 루프가 있는 스레드에서 호출합니다.
                unsafe { PostQuitMessage(0) };
            }
            // SAFETY: 받은 인자를 그대로 넘깁니다.
            unsafe { DefWindowProcW(hwnd, message, wparam, lparam) }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn checked(version: Option<u32>, reachable: bool, manual: bool) -> Checked {
        Checked {
            result: CheckResult {
                update: version.map(|commits| updater::Update {
                    version: Version { major: 0, commits },
                    path: format!("install_infx_hw_monitor_v0.{commits}.exe").into(),
                }),
                reachable,
            },
            manual,
        }
    }

    #[test]
    fn 확인_결과가_없으면_아무것도_고르지_않는다() {
        assert_eq!(pick_results(Vec::new()), None);
    }

    #[test]
    fn 자동_확인만_있으면_마지막_결과를_표시하고_창으로_알리지_않는다() {
        let (latest, manual) = pick_results(vec![
            checked(Some(20), true, false),
            checked(None, true, false),
        ])
        .unwrap();
        assert_eq!(latest, checked(None, true, false).result);
        assert_eq!(manual, None);
    }

    #[test]
    fn 직접_누른_확인_뒤에_자동_확인이_쌓여도_직접_누른_결과를_창으로_알린다() {
        let (latest, manual) = pick_results(vec![
            checked(Some(20), true, true),
            checked(None, false, false),
        ])
        .unwrap();
        assert_eq!(latest, checked(None, false, false).result);
        assert_eq!(manual, Some(checked(Some(20), true, true).result));
    }

    #[test]
    fn 직접_누른_확인이_여러_번이면_마지막_것을_창으로_알린다() {
        let (_, manual) = pick_results(vec![
            checked(Some(20), true, true),
            checked(Some(21), true, true),
            checked(Some(21), true, false),
        ])
        .unwrap();
        assert_eq!(manual, Some(checked(Some(21), true, true).result));
    }

    #[test]
    fn 손잡이를_끈_만큼_창_크기가_바뀐다() {
        let at = |x, y| POINT { x, y };
        assert_eq!(
            dragged_size((500, 40), at(1000, 800), at(1173, 841), 1.0),
            (673.0, 81.0)
        );
        assert_eq!(
            dragged_size((500, 40), at(1000, 800), at(900, 790), 1.0),
            (400.0, 30.0)
        );
        // 배율 150%에서는 픽셀을 배율 100% 기준 값으로 바꿔 저장합니다.
        assert_eq!(
            dragged_size((600, 60), at(0, 0), at(150, 30), 1.5),
            (500.0, 60.0)
        );
        // 창 밖으로 끌어도 0 이하가 되지 않습니다.
        assert_eq!(
            dragged_size((500, 40), at(1000, 800), at(0, 0), 1.0),
            (1.0, 1.0)
        );
    }

    #[test]
    fn 내용보다_큰_방향이_있으면_정한_크기를_유지한다() {
        let natural = (300.0, 40.0);
        assert_eq!(
            fitted_size(Some((400.0, 30.0)), natural, 1.0),
            Some((400.0, 30.0))
        );
        assert_eq!(
            fitted_size(Some((100.0, 60.0)), natural, 1.0),
            Some((100.0, 60.0))
        );
    }

    #[test]
    fn 내용_크기_이하로_줄이면_정한_크기를_지운다() {
        let natural = (300.0, 40.0);
        assert_eq!(fitted_size(Some((300.0, 40.0)), natural, 1.0), None);
        assert_eq!(fitted_size(Some((10.0, 10.0)), natural, 1.0), None);
        assert_eq!(fitted_size(None, natural, 1.0), None);
    }

    #[test]
    fn 정한_크기는_배율을_곱해_내용_크기와_비교한다() {
        // 배율 150%에서 250은 375픽셀이므로 내용(300픽셀)보다 큽니다.
        assert_eq!(
            fitted_size(Some((250.0, 10.0)), (300.0, 40.0), 1.5),
            Some((250.0, 10.0))
        );
        assert_eq!(fitted_size(Some((250.0, 10.0)), (300.0, 40.0), 1.0), None);
    }

    #[test]
    fn lparam에서_음수_좌표를_읽는다() {
        let lparam = LPARAM(((-5i16 as u16 as isize) << 16) | (-20i16 as u16 as isize));
        let point = point_from_lparam(lparam);
        assert_eq!((point.x, point.y), (-20, -5));
    }
}
