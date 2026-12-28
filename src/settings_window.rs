//! 설정 창입니다. 바꾼 값은 오버레이에 바로 반영하고 설정 파일에 저장합니다.

use std::cell::Cell;

use windows::Win32::Foundation::{COLORREF, HINSTANCE, HWND, LPARAM, LRESULT, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    COLOR_BTNFACE, CreateFontIndirectW, DeleteObject, GetSysColorBrush, HBRUSH, HDC, HFONT,
    SetBkMode, SetTextColor, TRANSPARENT,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Controls::{
    ICC_BAR_CLASSES, ICC_UPDOWN_CLASS, INITCOMMONCONTROLSEX, InitCommonControlsEx, TBM_SETPOS,
    TBM_SETRANGE, TBS_HORZ, TBS_NOTICKS, TOOLTIPS_CLASSW, TRACKBAR_CLASSW, TTDT_AUTOPOP,
    TTF_IDISHWND, TTF_SUBCLASS, TTM_ADDTOOLW, TTM_SETDELAYTIME, TTM_SETMAXTIPWIDTH, TTS_ALWAYSTIP,
    TTS_NOPREFIX, TTTOOLINFOW, UDM_SETRANGE32, UDS_ALIGNRIGHT, UDS_ARROWKEYS, UDS_AUTOBUDDY,
    UDS_SETBUDDYINT, UPDOWN_CLASSW,
};
use windows::Win32::UI::HiDpi::{
    AdjustWindowRectExForDpi, GetDpiForSystem, GetDpiForWindow, SystemParametersInfoForDpi,
};
use windows::Win32::UI::WindowsAndMessaging::{
    BS_DEFPUSHBUTTON, CB_ADDSTRING, CB_FINDSTRINGEXACT, CB_GETCURSEL, CB_GETLBTEXT,
    CB_GETLBTEXTLEN, CB_SETCURSEL, CBN_SELCHANGE, CBS_DROPDOWNLIST, CBS_SORT, CW_USEDEFAULT,
    CreateWindowExW, DefWindowProcW, DestroyWindow, EN_CHANGE, ES_NUMBER, GetDlgCtrlID, GetDlgItem,
    GetWindowTextW, HMENU, IDCANCEL, IsDialogMessageW, MSG, NONCLIENTMETRICSW, RegisterClassExW,
    SPI_GETNONCLIENTMETRICS, SW_SHOW, SendMessageW, SetForegroundWindow, SetWindowTextW,
    ShowWindow, WA_INACTIVE, WINDOW_EX_STYLE, WINDOW_STYLE, WM_ACTIVATE, WM_CLOSE, WM_COMMAND,
    WM_CTLCOLORSTATIC, WM_DESTROY, WM_HSCROLL, WM_SETFONT, WNDCLASSEXW, WS_CAPTION, WS_CHILD,
    WS_EX_CLIENTEDGE, WS_EX_CONTROLPARENT, WS_SYSMENU, WS_TABSTOP, WS_VISIBLE, WS_VSCROLL,
};
use windows::Win32::UI::WindowsAndMessaging::{
    GetSystemMetrics, HICON, IMAGE_ICON, LR_SHARED, LoadImageW, SM_CXICON, SM_CXSMICON, SM_CYICON,
    SM_CYSMICON, SYSTEM_METRICS_INDEX, WS_EX_TOPMOST, WS_POPUP,
};
use windows::core::{HSTRING, PCWSTR, PWSTR, w};

use crate::overlay::layout::Style;
use crate::overlay::{render, window};
use crate::settings::{FONT_SIZE_MAX, FONT_SIZE_MIN, OPACITY_MAX, OPACITY_MIN, Settings};
use crate::threshold::{Threshold, Thresholds};

/// `TBM_GETPOS`는 `WM_USER`와 같은 값입니다.
const TBM_GETPOS: u32 = 0x0400;
/// build.rs(winresource)가 exe에 넣는 프로그램 아이콘의 리소스 ID입니다.
const ICON_RESOURCE_ID: usize = 1;
/// STATIC 컨트롤이 마우스 입력을 받게 하는 스타일입니다.
const SS_NOTIFY: u32 = 0x0100;

// 컨트롤 ID
const ID_STYLE: i32 = 100;
const ID_OPACITY: i32 = 101;
const ID_OPACITY_VALUE: i32 = 102;
const ID_FONT_SIZE: i32 = 103;
const ID_FONT_SIZE_VALUE: i32 = 104;
const ID_FONT_FAMILY: i32 = 105;
const ID_ERROR: i32 = 106;
// 이름표 ID입니다. 툴팁을 붙이려면 이름표도 ID로 찾을 수 있어야 합니다.
const ID_LABEL_STYLE: i32 = 300;
const ID_LABEL_OPACITY: i32 = 301;
const ID_LABEL_FONT_SIZE: i32 = 302;
const ID_LABEL_FONT_FAMILY: i32 = 303;
const ID_LABEL_THRESHOLDS: i32 = 304;
const ID_LABEL_WARNING: i32 = 305;
const ID_LABEL_DANGER: i32 = 306;
/// 임계치 항목 이름표의 첫 ID입니다.
const ID_LABEL_THRESHOLD_FIRST: i32 = 310;
/// 임계치 입력 칸의 첫 ID입니다. 항목 순서대로 (주의, 위험) 쌍이 이어집니다.
const ID_THRESHOLD_FIRST: i32 = 200;
const THRESHOLD_COUNT: usize = 8;

const STYLES: [(Style, &str); 3] = [
    (Style::Horizontal, "가로형"),
    (Style::Vertical, "세로형"),
    (Style::Card, "카드형"),
];
const THRESHOLD_LABELS: [&str; 4] = ["CPU 사용률", "RAM 사용률", "GPU 사용률", "전용 GPU 메모리"];
const THRESHOLD_ERROR: &str = "주의 기준값은 위험 기준값보다 작아야 하고, 0~100 사이여야 합니다.";

const TIP_STYLE: &str = concat!(
    "표시 스타일\n\n",
    "• 가로형 :  모든 항목을 한 줄에 표시\n",
    "     작업표시줄 위에 두기 좋은 형태\n",
    "• 세로형 :  항목을 한 줄에 하나씩 표시\n",
    "• 카드형 :  항목마다 카드로 나누고 사용률 막대를 함께 표시\n\n",
    "• 선택 즉시 오버레이에 반영",
);

const TIP_OPACITY: &str = concat!(
    "투명도\n\n",
    "• 오버레이 전체(배경 + 글자)의 불투명도\n",
    "• 범위 :  20% ~ 100%\n",
    "• 값이 낮을수록 뒤 화면이 더 많이 비침\n",
    "• 100% :  전혀 비치지 않음\n\n",
    "• 조절 즉시 오버레이에 반영",
);

const TIP_FONT_SIZE: &str = concat!(
    "글자 크기\n\n",
    "• 오버레이에 표시되는 글자의 크기\n",
    "• 범위 :  8 ~ 48,  0.5 단위\n",
    "• 글자가 커지면 창의 최소 크기도 함께 커짐\n\n",
    "• 여백은 글자 크기와 별개\n",
    "     오버레이 오른쪽 아래 손잡이를 끌어 조절",
);

const TIP_FONT_FAMILY: &str = concat!(
    "글꼴\n\n",
    "• 오버레이에 사용할 글꼴\n",
    "• 이 PC에 설치된 글꼴 중에서 선택\n\n",
    "• 숫자 폭이 일정한 글꼴 권장\n",
    "     값이 바뀔 때 글자 위치의 흔들림 감소",
);

const TIP_THRESHOLDS: &str = concat!(
    "임계치 기준값\n\n",
    "• 사용률에 따라 값과 막대의 색을 바꾸는 기준\n",
    "• 주의 기준값 미만 :  값은 흰색, 막대는 하늘색 (정상)\n",
    "• 주의 기준값 이상 :  노란색\n",
    "• 위험 기준값 이상 :  빨간색\n\n",
    "• 입력 조건 :  0 ~ 100 사이의 정수,  주의 < 위험\n",
    "• 조건에 맞지 않는 값은 반영하지 않고 안내 문구 표시\n\n",
    "• 색이 깜빡이지 않도록, 기준값보다 2%p 아래로\n",
    "     내려가야 이전 단계의 색으로 복귀",
);

const TIP_WARNING: &str = concat!(
    "주의 기준값\n\n",
    "• 사용률이 이 값 이상이면 노란색으로 표시\n",
    "• 위험 기준값보다 작은 값만 입력 가능\n",
    "• 기본값 :  70",
);

const TIP_DANGER: &str = concat!(
    "위험 기준값\n\n",
    "• 사용률이 이 값 이상이면 빨간색으로 표시\n",
    "• 주의 기준값보다 큰 값만 입력 가능\n",
    "• 기본값 :  90",
);

/// 임계치 항목별 설명입니다. `THRESHOLD_LABELS`와 같은 순서입니다.
const TIP_THRESHOLD_ROWS: [&str; 4] = [
    concat!(
        "CPU 사용률 기준값\n\n",
        "• 대상 :  CPU 전체 사용률\n",
        "     작업 관리자의 CPU 사용률과 같은 기준\n",
        "• 왼쪽 칸 :  주의 (노란색),  오른쪽 칸 :  위험 (빨간색)\n",
        "• CPU 속도(GHz) 표시에는 적용하지 않음",
    ),
    concat!(
        "RAM 사용률 기준값\n\n",
        "• 대상 :  물리 메모리(RAM) 사용률\n",
        "     사용 중인 메모리 ÷ 설치된 전체 메모리\n",
        "• 왼쪽 칸 :  주의 (노란색),  오른쪽 칸 :  위험 (빨간색)",
    ),
    concat!(
        "GPU 사용률 기준값\n\n",
        "• 대상 :  GPU 사용률\n",
        "• GPU가 여러 개면 모든 GPU에 같은 기준 적용\n",
        "• 왼쪽 칸 :  주의 (노란색),  오른쪽 칸 :  위험 (빨간색)\n",
        "• 사용률을 읽지 못해 '--'로 표시될 때는 색 변경 없음",
    ),
    concat!(
        "전용 GPU 메모리 기준값\n\n",
        "• 대상 :  전용 GPU 메모리(VRAM) 사용률\n",
        "     사용 중인 VRAM ÷ GPU의 전체 VRAM\n",
        "• GPU가 여러 개면 모든 GPU에 같은 기준 적용\n",
        "• 왼쪽 칸 :  주의 (노란색),  오른쪽 칸 :  위험 (빨간색)",
    ),
];

const TIP_CLOSE: &str = concat!(
    "닫기\n\n",
    "• 설정 창 닫기\n",
    "• 바꾼 값은 바꾸는 즉시 저장되므로 따로 저장할 필요 없음",
);

/// 툴팁의 최대 너비(96 DPI 기준)입니다. 이 값을 정해야 줄바꿈이 적용됩니다.
const TIP_MAX_WIDTH: i32 = 420;
/// 툴팁이 떠 있는 시간(밀리초)입니다. 긴 설명을 읽을 수 있도록 시스템 최댓값에 가깝게 둡니다.
const TIP_SHOW_MS: isize = 30_000;

/// 창 내부 크기(96 DPI 기준)입니다.
const CLIENT_WIDTH: i32 = 372;
const CLIENT_HEIGHT: i32 = 392;

thread_local! {
    /// 열려 있는 설정 창의 핸들입니다. 없으면 0입니다.
    static WINDOW: Cell<isize> = const { Cell::new(0) };
    /// 컨트롤에 값을 채우는 중인지 여부입니다. 이때 오는 변경 알림은 무시합니다.
    static LOADING: Cell<bool> = const { Cell::new(false) };
    /// 컨트롤에 쓰는 글꼴입니다. 창을 닫을 때 지웁니다.
    static FONT: Cell<isize> = const { Cell::new(0) };
    /// 임계치 입력이 올바르지 않은지 여부입니다. 오류 문구의 색을 정합니다.
    static INVALID: Cell<bool> = const { Cell::new(false) };
}

fn current() -> Option<HWND> {
    let handle = WINDOW.get();
    (handle != 0).then_some(HWND(handle as *mut _))
}

/// 메시지가 설정 창의 키보드 이동(Tab 등)에 쓰였으면 참을 돌려줍니다.
pub fn handle_dialog_message(message: &MSG) -> bool {
    match current() {
        // SAFETY: hwnd는 열려 있는 설정 창이고 message는 유효한 메시지입니다.
        Some(hwnd) => unsafe { IsDialogMessageW(hwnd, message) }.as_bool(),
        None => false,
    }
}

/// 설정 창을 엽니다. 이미 열려 있으면 앞으로 가져옵니다.
pub fn open() {
    if let Some(hwnd) = current() {
        // SAFETY: hwnd는 열려 있는 설정 창입니다.
        let _ = unsafe { SetForegroundWindow(hwnd) };
        return;
    }
    if let Err(e) = create() {
        window::notify(
            &format!("설정 창을 열지 못했습니다.\n{e}"),
            windows::Win32::UI::WindowsAndMessaging::MB_ICONERROR,
        );
    }
}

fn create() -> windows::core::Result<()> {
    const STYLE: WINDOW_STYLE = WINDOW_STYLE(WS_CAPTION.0 | WS_SYSMENU.0);
    const EX_STYLE: WINDOW_EX_STYLE = WS_EX_CONTROLPARENT;

    // SAFETY: 창 클래스와 창을 유효한 인자로 만들고, 만든 핸들만 사용합니다.
    unsafe {
        let _ = InitCommonControlsEx(&INITCOMMONCONTROLSEX {
            dwSize: size_of::<INITCOMMONCONTROLSEX>() as u32,
            dwICC: ICC_BAR_CLASSES | ICC_UPDOWN_CLASS,
        });

        let instance: HINSTANCE = GetModuleHandleW(None)?.into();
        let class_name = w!("InfxHwMonitorSettings");
        RegisterClassExW(&WNDCLASSEXW {
            cbSize: size_of::<WNDCLASSEXW>() as u32,
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: class_name,
            hbrBackground: GetSysColorBrush(COLOR_BTNFACE),
            // 트레이 아이콘과 같은 그림인 exe 아이콘을 씁니다.
            hIcon: app_icon(instance, SM_CXICON, SM_CYICON),
            hIconSm: app_icon(instance, SM_CXSMICON, SM_CYSMICON),
            ..Default::default()
        });

        // 창을 만들기 전이라 시스템 DPI로 크기를 정합니다.
        let dpi = GetDpiForSystem();
        let scale = |value: i32| value * dpi as i32 / 96;
        let mut rect = RECT {
            left: 0,
            top: 0,
            right: scale(CLIENT_WIDTH),
            bottom: scale(CLIENT_HEIGHT),
        };
        AdjustWindowRectExForDpi(&mut rect, STYLE, false, EX_STYLE, dpi)?;

        let hwnd = CreateWindowExW(
            EX_STYLE,
            class_name,
            w!("INFX HW Monitor 설정"),
            STYLE,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            rect.right - rect.left,
            rect.bottom - rect.top,
            None,
            None,
            Some(instance),
            None,
        )?;
        WINDOW.set(hwnd.0 as isize);

        // 컨트롤을 만드는 동안 오는 변경 알림(위아래 단추가 입력 칸에 값을 쓰는 경우 등)은
        // 무시합니다. load_controls가 값을 채운 뒤 다시 받기 시작합니다.
        LOADING.set(true);
        create_controls(hwnd, instance)?;
        load_controls(hwnd);
        let _ = ShowWindow(hwnd, SW_SHOW);
        let _ = SetForegroundWindow(hwnd);
    }
    Ok(())
}

/// exe에 들어 있는 프로그램 아이콘을 불러옵니다. 트레이 아이콘과 같은 그림입니다.
/// 불러오지 못하면 빈 핸들을 돌려주고, 창에는 시스템 기본 아이콘이 쓰입니다.
unsafe fn app_icon(
    instance: HINSTANCE,
    width: SYSTEM_METRICS_INDEX,
    height: SYSTEM_METRICS_INDEX,
) -> HICON {
    // SAFETY: build.rs가 넣은 아이콘 리소스(ID 1)를 불러옵니다. LR_SHARED라 따로 지우지 않습니다.
    unsafe {
        LoadImageW(
            Some(instance),
            PCWSTR(std::ptr::without_provenance(ICON_RESOURCE_ID)),
            IMAGE_ICON,
            GetSystemMetrics(width),
            GetSystemMetrics(height),
            LR_SHARED,
        )
    }
    .map(|handle| HICON(handle.0))
    .unwrap_or_default()
}

/// 자식 컨트롤을 만듭니다. 좌표는 96 DPI 기준이며 창의 DPI에 맞춰 늘립니다.
unsafe fn create_controls(hwnd: HWND, instance: HINSTANCE) -> windows::core::Result<()> {
    // SAFETY: 호출자가 hwnd와 instance가 유효함을 보장합니다.
    unsafe {
        let dpi = GetDpiForWindow(hwnd);
        let scale = |value: i32| value * dpi as i32 / 96;
        let font = message_font(dpi);
        FONT.set(font.0 as isize);

        let child = |class: PCWSTR,
                     text: &str,
                     style: u32,
                     ex_style: WINDOW_EX_STYLE,
                     (x, y, w, h): (i32, i32, i32, i32),
                     id: i32|
         -> windows::core::Result<HWND> {
            let control = CreateWindowExW(
                ex_style,
                class,
                &HSTRING::from(text),
                WINDOW_STYLE(WS_CHILD.0 | WS_VISIBLE.0 | style),
                scale(x),
                scale(y),
                scale(w),
                scale(h),
                Some(hwnd),
                Some(HMENU(id as isize as *mut _)),
                Some(instance),
                None,
            )?;
            SendMessageW(
                control,
                WM_SETFONT,
                Some(WPARAM(font.0 as usize)),
                Some(LPARAM(1)),
            );
            Ok(control)
        };
        let none = WINDOW_EX_STYLE::default();
        // 이름표에도 툴팁이 뜨도록 마우스 입력을 받게 합니다(SS_NOTIFY).
        let label =
            |text: &str, rect, id: i32| child(w!("STATIC"), text, SS_NOTIFY, none, rect, id);
        let combo_style = WS_TABSTOP.0 | WS_VSCROLL.0 | CBS_DROPDOWNLIST as u32;
        let slider_style = WS_TABSTOP.0 | TBS_HORZ | TBS_NOTICKS;

        // 표시 스타일
        label("표시 스타일", (16, 20, 110, 20), ID_LABEL_STYLE)?;
        let style = child(
            w!("COMBOBOX"),
            "",
            combo_style,
            none,
            (130, 16, 226, 200),
            ID_STYLE,
        )?;
        for (_, name) in STYLES {
            add_string(style, name);
        }

        // 투명도
        label("투명도", (16, 56, 110, 20), ID_LABEL_OPACITY)?;
        let opacity = child(
            TRACKBAR_CLASSW,
            "",
            slider_style,
            none,
            (124, 52, 180, 28),
            ID_OPACITY,
        )?;
        set_range(opacity, i32::from(OPACITY_MIN), i32::from(OPACITY_MAX));
        child(
            w!("STATIC"),
            "",
            SS_NOTIFY,
            none,
            (310, 56, 46, 20),
            ID_OPACITY_VALUE,
        )?;

        // 글자 크기: 슬라이더 한 칸이 0.5입니다.
        label("글자 크기", (16, 92, 110, 20), ID_LABEL_FONT_SIZE)?;
        let font_size = child(
            TRACKBAR_CLASSW,
            "",
            slider_style,
            none,
            (124, 88, 180, 28),
            ID_FONT_SIZE,
        )?;
        set_range(
            font_size,
            (FONT_SIZE_MIN * 2.0) as i32,
            (FONT_SIZE_MAX * 2.0) as i32,
        );
        child(
            w!("STATIC"),
            "",
            SS_NOTIFY,
            none,
            (310, 92, 46, 20),
            ID_FONT_SIZE_VALUE,
        )?;

        // 글꼴
        label("글꼴", (16, 128, 110, 20), ID_LABEL_FONT_FAMILY)?;
        let family = child(
            w!("COMBOBOX"),
            "",
            combo_style | CBS_SORT as u32,
            none,
            (130, 124, 226, 320),
            ID_FONT_FAMILY,
        )?;
        for name in render::font_families()? {
            add_string(family, &name);
        }

        // 임계치 기준값
        label("임계치 기준값 (%)", (16, 170, 120, 20), ID_LABEL_THRESHOLDS)?;
        label("주의", (150, 170, 60, 20), ID_LABEL_WARNING)?;
        label("위험", (262, 170, 60, 20), ID_LABEL_DANGER)?;
        for (row, name) in THRESHOLD_LABELS.iter().enumerate() {
            let y = 196 + row as i32 * 32;
            label(
                name,
                (16, y + 4, 120, 20),
                ID_LABEL_THRESHOLD_FIRST + row as i32,
            )?;
            for column in 0..2 {
                let id = ID_THRESHOLD_FIRST + (row * 2 + column) as i32;
                let x = 150 + column as i32 * 112;
                child(
                    w!("EDIT"),
                    "",
                    WS_TABSTOP.0 | ES_NUMBER as u32,
                    WS_EX_CLIENTEDGE,
                    (x, y, 94, 24),
                    id,
                )?;
                // 바로 앞에 만든 입력 칸에 붙는 위아래 단추입니다.
                let spin = child(
                    UPDOWN_CLASSW,
                    "",
                    UDS_AUTOBUDDY | UDS_SETBUDDYINT | UDS_ALIGNRIGHT | UDS_ARROWKEYS,
                    none,
                    (0, 0, 0, 0),
                    -1,
                )?;
                SendMessageW(spin, UDM_SETRANGE32, Some(WPARAM(0)), Some(LPARAM(100)));
            }
        }

        child(w!("STATIC"), "", 0, none, (16, 326, 340, 20), ID_ERROR)?;
        child(
            w!("BUTTON"),
            "닫기",
            WS_TABSTOP.0 | BS_DEFPUSHBUTTON as u32,
            none,
            (268, 352, 88, 28),
            IDCANCEL.0,
        )?;

        add_tooltips(hwnd, instance, scale(TIP_MAX_WIDTH))?;
    }
    Ok(())
}

/// 각 항목에 설명 툴팁을 붙입니다. 이름표와 그 값을 바꾸는 컨트롤에 같은 설명이 뜹니다.
unsafe fn add_tooltips(
    hwnd: HWND,
    instance: HINSTANCE,
    max_width: i32,
) -> windows::core::Result<()> {
    let mut tips: Vec<(i32, &str)> = vec![
        (ID_LABEL_STYLE, TIP_STYLE),
        (ID_STYLE, TIP_STYLE),
        (ID_LABEL_OPACITY, TIP_OPACITY),
        (ID_OPACITY, TIP_OPACITY),
        (ID_OPACITY_VALUE, TIP_OPACITY),
        (ID_LABEL_FONT_SIZE, TIP_FONT_SIZE),
        (ID_FONT_SIZE, TIP_FONT_SIZE),
        (ID_FONT_SIZE_VALUE, TIP_FONT_SIZE),
        (ID_LABEL_FONT_FAMILY, TIP_FONT_FAMILY),
        (ID_FONT_FAMILY, TIP_FONT_FAMILY),
        (ID_LABEL_THRESHOLDS, TIP_THRESHOLDS),
        (ID_LABEL_WARNING, TIP_WARNING),
        (ID_LABEL_DANGER, TIP_DANGER),
        (IDCANCEL.0, TIP_CLOSE),
    ];
    for (row, tip) in TIP_THRESHOLD_ROWS.iter().enumerate() {
        let row = row as i32;
        tips.push((ID_LABEL_THRESHOLD_FIRST + row, tip));
        tips.push((ID_THRESHOLD_FIRST + row * 2, tip));
        tips.push((ID_THRESHOLD_FIRST + row * 2 + 1, tip));
    }

    // SAFETY: 호출자가 hwnd와 instance가 유효함을 보장합니다. 툴팁 창은 설정 창이 소유하므로
    // 설정 창과 함께 없어집니다. 툴팁은 받은 문자열을 복사해 두므로 호출 뒤에 버려도 됩니다.
    unsafe {
        let tooltip = CreateWindowExW(
            WS_EX_TOPMOST,
            TOOLTIPS_CLASSW,
            None,
            WINDOW_STYLE(WS_POPUP.0 | TTS_ALWAYSTIP | TTS_NOPREFIX),
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            CW_USEDEFAULT,
            Some(hwnd),
            None,
            Some(instance),
            None,
        )?;
        SendMessageW(
            tooltip,
            TTM_SETMAXTIPWIDTH,
            Some(WPARAM(0)),
            Some(LPARAM(max_width as isize)),
        );
        SendMessageW(
            tooltip,
            TTM_SETDELAYTIME,
            Some(WPARAM(TTDT_AUTOPOP as usize)),
            Some(LPARAM(TIP_SHOW_MS)),
        );
        for (id, tip) in tips {
            let mut text: Vec<u16> = tip.encode_utf16().chain([0]).collect();
            let tool = TTTOOLINFOW {
                cbSize: size_of::<TTTOOLINFOW>() as u32,
                // 컨트롤 창 자체를 대상으로 하고, 마우스 메시지는 툴팁이 직접 가로채 받습니다.
                uFlags: TTF_IDISHWND | TTF_SUBCLASS,
                hwnd,
                uId: control(hwnd, id).0 as usize,
                lpszText: PWSTR(text.as_mut_ptr()),
                ..Default::default()
            };
            SendMessageW(
                tooltip,
                TTM_ADDTOOLW,
                Some(WPARAM(0)),
                Some(LPARAM((&raw const tool) as isize)),
            );
        }
    }
    Ok(())
}

/// 시스템의 메시지 글꼴을 만듭니다.
unsafe fn message_font(dpi: u32) -> HFONT {
    let mut metrics = NONCLIENTMETRICSW {
        cbSize: size_of::<NONCLIENTMETRICSW>() as u32,
        ..Default::default()
    };
    // SAFETY: metrics는 cbSize를 채운 유효한 구조체입니다. 실패하면 0으로 채워진 글꼴 정보로
    // 시스템 기본 글꼴이 만들어집니다.
    unsafe {
        let _ = SystemParametersInfoForDpi(
            SPI_GETNONCLIENTMETRICS.0,
            metrics.cbSize,
            Some((&raw mut metrics).cast()),
            0,
            dpi,
        );
        CreateFontIndirectW(&metrics.lfMessageFont)
    }
}

fn add_string(combo: HWND, text: &str) {
    let text = HSTRING::from(text);
    // SAFETY: combo는 유효한 콤보 상자이고 문자열은 호출 동안 유효합니다.
    unsafe {
        SendMessageW(
            combo,
            CB_ADDSTRING,
            None,
            Some(LPARAM(text.as_ptr() as isize)),
        );
    }
}

fn set_range(slider: HWND, min: i32, max: i32) {
    let range = (max as isize) << 16 | min as isize;
    // SAFETY: slider는 유효한 슬라이더입니다.
    unsafe { SendMessageW(slider, TBM_SETRANGE, Some(WPARAM(1)), Some(LPARAM(range))) };
}

fn control(hwnd: HWND, id: i32) -> HWND {
    // SAFETY: hwnd는 유효한 창입니다. 컨트롤은 create_controls에서 모두 만들었습니다.
    unsafe { GetDlgItem(Some(hwnd), id) }.expect("설정 창의 컨트롤은 창과 함께 만듭니다")
}

fn set_text(hwnd: HWND, id: i32, text: &str) {
    // SAFETY: 컨트롤 핸들과 문자열은 호출 동안 유효합니다.
    let _ = unsafe { SetWindowTextW(control(hwnd, id), &HSTRING::from(text)) };
}

fn get_text(hwnd: HWND, id: i32) -> String {
    let mut buffer = [0u16; 64];
    // SAFETY: 컨트롤 핸들은 유효하고 buffer 길이만큼만 씁니다.
    let length = unsafe { GetWindowTextW(control(hwnd, id), &mut buffer) };
    String::from_utf16_lossy(&buffer[..length as usize])
}

fn send(hwnd: HWND, id: i32, message: u32, wparam: usize, lparam: isize) -> isize {
    // SAFETY: 컨트롤 핸들은 유효합니다.
    unsafe {
        SendMessageW(
            control(hwnd, id),
            message,
            Some(WPARAM(wparam)),
            Some(LPARAM(lparam)),
        )
    }
    .0
}

/// 콤보 상자에서 고른 항목의 문자열을 읽습니다.
fn selected_text(hwnd: HWND, id: i32) -> Option<String> {
    let index = send(hwnd, id, CB_GETCURSEL, 0, 0);
    if index < 0 {
        return None;
    }
    let length = send(hwnd, id, CB_GETLBTEXTLEN, index as usize, 0);
    let mut buffer = vec![0u16; length as usize + 1];
    send(
        hwnd,
        id,
        CB_GETLBTEXT,
        index as usize,
        buffer.as_mut_ptr() as isize,
    );
    Some(String::from_utf16_lossy(&buffer[..length as usize]))
}

fn threshold_list(thresholds: &Thresholds) -> [Threshold; 4] {
    [
        thresholds.cpu,
        thresholds.memory,
        thresholds.gpu,
        thresholds.vram,
    ]
}

/// 현재 설정을 컨트롤에 채웁니다.
fn load_controls(hwnd: HWND) {
    let Some(settings) = window::with(|overlay| overlay.settings().clone()) else {
        return;
    };
    LOADING.set(true);

    let style = STYLES.iter().position(|(s, _)| *s == settings.style);
    send(hwnd, ID_STYLE, CB_SETCURSEL, style.unwrap_or(0), 0);
    send(hwnd, ID_OPACITY, TBM_SETPOS, 1, settings.opacity as isize);
    send(
        hwnd,
        ID_FONT_SIZE,
        TBM_SETPOS,
        1,
        (settings.font_size * 2.0).round() as isize,
    );
    let family = HSTRING::from(&settings.font_family);
    let index = send(
        hwnd,
        ID_FONT_FAMILY,
        CB_FINDSTRINGEXACT,
        usize::MAX,
        family.as_ptr() as isize,
    );
    send(hwnd, ID_FONT_FAMILY, CB_SETCURSEL, index as usize, 0);

    for (row, threshold) in threshold_list(&settings.thresholds).iter().enumerate() {
        let id = ID_THRESHOLD_FIRST + row as i32 * 2;
        set_text(hwnd, id, &format!("{:.0}", threshold.warning));
        set_text(hwnd, id + 1, &format!("{:.0}", threshold.danger));
    }
    show_values(hwnd, &settings);
    show_error(hwnd, false);
    LOADING.set(false);
}

/// 슬라이더 옆의 값 표시를 갱신합니다.
fn show_values(hwnd: HWND, settings: &Settings) {
    set_text(hwnd, ID_OPACITY_VALUE, &format!("{}%", settings.opacity));
    set_text(
        hwnd,
        ID_FONT_SIZE_VALUE,
        &format!("{:.1}", settings.font_size),
    );
}

fn show_error(hwnd: HWND, invalid: bool) {
    INVALID.set(invalid);
    set_text(hwnd, ID_ERROR, if invalid { THRESHOLD_ERROR } else { "" });
}

/// 입력 칸의 문자열로 임계치 기준값을 만듭니다.
/// 숫자가 아니거나 주의 < 위험, 0~100 조건에 맞지 않으면 `None`을 돌려줍니다.
fn parse_thresholds(texts: &[String; THRESHOLD_COUNT]) -> Option<Thresholds> {
    let mut values = [0.0f32; THRESHOLD_COUNT];
    for (value, text) in values.iter_mut().zip(texts) {
        *value = text.trim().parse::<u8>().ok()?.into();
    }
    let pair = |row: usize| Threshold {
        warning: values[row * 2],
        danger: values[row * 2 + 1],
    };
    let thresholds = Thresholds {
        cpu: pair(0),
        memory: pair(1),
        gpu: pair(2),
        vram: pair(3),
    };
    thresholds.is_valid().then_some(thresholds)
}

/// 값이 바뀐 컨트롤 하나를 읽어 설정에 반영합니다.
/// 다른 항목은 건드리지 않으므로, 설정 창이 열린 동안 다른 경로(트레이 메뉴 등)로 바뀐 값을 덮어쓰지 않습니다.
fn apply(hwnd: HWND, id: i32) {
    if LOADING.get() {
        return;
    }
    let change: Box<dyn FnOnce(&mut Settings)> = match id {
        ID_STYLE => {
            let index = send(hwnd, ID_STYLE, CB_GETCURSEL, 0, 0);
            let Some((style, _)) = STYLES.get(index as usize) else {
                return;
            };
            Box::new(|settings| settings.style = *style)
        }
        ID_OPACITY => {
            let opacity = send(hwnd, ID_OPACITY, TBM_GETPOS, 0, 0) as u8;
            Box::new(move |settings| settings.opacity = opacity)
        }
        ID_FONT_SIZE => {
            let font_size = send(hwnd, ID_FONT_SIZE, TBM_GETPOS, 0, 0) as f32 / 2.0;
            Box::new(move |settings| settings.font_size = font_size)
        }
        ID_FONT_FAMILY => {
            let Some(family) = selected_text(hwnd, ID_FONT_FAMILY) else {
                return;
            };
            Box::new(move |settings| settings.font_family = family)
        }
        _ => {
            let texts: [String; THRESHOLD_COUNT] =
                std::array::from_fn(|index| get_text(hwnd, ID_THRESHOLD_FIRST + index as i32));
            let thresholds = parse_thresholds(&texts);
            show_error(hwnd, thresholds.is_none());
            // 올바르지 않은 임계치는 반영하지 않고 이전 값을 유지합니다.
            let Some(thresholds) = thresholds else {
                return;
            };
            Box::new(move |settings| settings.thresholds = thresholds)
        }
    };
    let updated = window::with(|overlay| {
        overlay.update_settings(change);
        overlay.settings().clone()
    });
    if let Some(settings) = updated {
        show_values(hwnd, &settings);
    }
}

extern "system" fn window_proc(
    hwnd: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_COMMAND => {
            let id = (wparam.0 & 0xFFFF) as i32;
            let code = (wparam.0 >> 16) as u32;
            if id == IDCANCEL.0 {
                // 닫기 단추 또는 Esc
                // SAFETY: hwnd는 유효한 창입니다.
                let _ = unsafe { DestroyWindow(hwnd) };
            } else {
                let is_choice = code == CBN_SELCHANGE && (id == ID_STYLE || id == ID_FONT_FAMILY);
                let threshold_ids = ID_THRESHOLD_FIRST..ID_THRESHOLD_FIRST + THRESHOLD_COUNT as i32;
                let is_threshold = code == EN_CHANGE && threshold_ids.contains(&id);
                if is_choice || is_threshold {
                    apply(hwnd, id);
                }
            }
            LRESULT(0)
        }
        // 슬라이더를 움직였습니다.
        WM_HSCROLL => {
            // SAFETY: lParam은 알림을 보낸 슬라이더의 핸들입니다.
            apply(hwnd, unsafe { GetDlgCtrlID(HWND(lparam.0 as *mut _)) });
            LRESULT(0)
        }
        // 다른 경로로 설정이 바뀌었을 수 있으므로 창이 활성화될 때 값을 다시 채웁니다.
        WM_ACTIVATE if (wparam.0 & 0xFFFF) as u32 != WA_INACTIVE => {
            if !INVALID.get() {
                load_controls(hwnd);
            }
            LRESULT(0)
        }
        // 오류 문구는 빨간색으로 표시합니다.
        // SAFETY: lParam은 색을 묻는 컨트롤의 핸들입니다.
        WM_CTLCOLORSTATIC if unsafe { GetDlgCtrlID(HWND(lparam.0 as *mut _)) } == ID_ERROR => {
            let dc = HDC(wparam.0 as *mut _);
            // SAFETY: dc는 시스템이 넘겨준 유효한 DC입니다.
            let brush: HBRUSH = unsafe {
                SetTextColor(dc, COLORREF(0x0000_22CC));
                SetBkMode(dc, TRANSPARENT);
                GetSysColorBrush(COLOR_BTNFACE)
            };
            LRESULT(brush.0 as isize)
        }
        WM_CLOSE => {
            // SAFETY: hwnd는 유효한 창입니다.
            let _ = unsafe { DestroyWindow(hwnd) };
            LRESULT(0)
        }
        WM_DESTROY => {
            WINDOW.set(0);
            INVALID.set(false);
            let font = HFONT(FONT.replace(0) as *mut _);
            // SAFETY: create_controls에서 만든 글꼴을 한 번만 지웁니다.
            let _ = unsafe { DeleteObject(font.into()) };
            LRESULT(0)
        }
        // SAFETY: 받은 인자를 그대로 넘깁니다.
        _ => unsafe { DefWindowProcW(hwnd, message, wparam, lparam) },
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn texts(values: [&str; THRESHOLD_COUNT]) -> [String; THRESHOLD_COUNT] {
        values.map(String::from)
    }

    #[test]
    fn 입력_칸_순서대로_항목별_주의_위험_기준값을_읽는다() {
        let thresholds =
            parse_thresholds(&texts(["10", "20", "30", "40", "50", "60", "70", "80"])).unwrap();
        let t = |warning, danger| Threshold { warning, danger };
        assert_eq!(thresholds.cpu, t(10.0, 20.0));
        assert_eq!(thresholds.memory, t(30.0, 40.0));
        assert_eq!(thresholds.gpu, t(50.0, 60.0));
        assert_eq!(thresholds.vram, t(70.0, 80.0));
    }

    #[test]
    fn 주의가_위험보다_작지_않으면_받지_않는다() {
        let base = ["70", "90", "70", "90", "70", "90", "70", "90"];
        assert!(parse_thresholds(&texts(base)).is_some());

        let mut equal = base;
        equal[4] = "90";
        assert!(parse_thresholds(&texts(equal)).is_none());

        let mut reversed = base;
        reversed[6] = "95";
        assert!(parse_thresholds(&texts(reversed)).is_none());
    }

    #[test]
    fn 숫자가_아니거나_범위를_벗어나면_받지_않는다() {
        let base = ["70", "90", "70", "90", "70", "90", "70", "90"];
        for bad in ["", "abc", "-1", "101", "300", "7.5"] {
            let mut values = base;
            values[1] = bad;
            assert!(parse_thresholds(&texts(values)).is_none(), "{bad:?}");
        }
    }

    #[test]
    fn 경계값_0과_100을_받는다() {
        let values = ["0", "100", "0", "1", "99", "100", "70", "90"];
        assert!(parse_thresholds(&texts(values)).is_some());
    }
}
