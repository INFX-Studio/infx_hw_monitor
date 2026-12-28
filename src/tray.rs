//! 시스템 트레이 아이콘과 우클릭 메뉴입니다.

use std::cell::RefCell;
use std::error::Error;
use std::path::Path;

use tray_icon::menu::{CheckMenuItem, ContextMenu, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows::Win32::Foundation::HWND;
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, MB_ICONERROR, SM_CXSMICON};

use crate::icon;
use crate::overlay::window;
use crate::settings::Settings;
use crate::settings_window;
use crate::updater::{self, Update};

const TOOLTIP: &str = "INFX HW Monitor";

thread_local! {
    /// 오버레이 우클릭 메뉴가 떠 있는지 여부입니다.
    static MENU_OPEN: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    /// 인스톨러를 이미 실행했는지 여부입니다. 메뉴 항목과 업데이트 확인 창 양쪽에서 시작할 수
    /// 있으므로, 인스톨러가 두 번 실행되지 않도록 여기서 한 번만 허용합니다.
    static UPDATE_STARTED: std::cell::Cell<bool> = const { std::cell::Cell::new(false) };
    static TRAY: RefCell<Option<Tray>> = const { RefCell::new(None) };
}

struct Tray {
    // 버려지면 트레이에서 아이콘이 사라지므로 프로그램이 끝날 때까지 가지고 있습니다.
    icon: TrayIcon,
    visible: CheckMenuItem,
    locked: CheckMenuItem,
    click_through: CheckMenuItem,
    settings: MenuItem,
    check: MenuItem,
    quit: MenuItem,
    menu: Menu,
    /// 새 버전이 있을 때만 메뉴에 넣는 항목입니다.
    update_item: MenuItem,
    /// 설치할 수 있는 새 버전입니다.
    update: Option<Update>,
}

/// 메뉴에서 업데이트 항목이 들어갈 자리입니다. 업데이트 확인 바로 아래입니다.
const UPDATE_ITEM_POSITION: usize = 6;

/// 메뉴에서 고른 동작입니다.
enum Action {
    ToggleVisible,
    ToggleLocked,
    ToggleClickThrough,
    OpenSettings,
    CheckUpdate,
    Update,
    Quit,
}

/// 트레이 아이콘 그림을 만듭니다. 크기는 시스템의 작은 아이콘 크기를 따릅니다.
fn tray_image(badge: bool) -> Result<Icon, Box<dyn Error>> {
    // SAFETY: 별도 전제 조건이 없습니다.
    let size = unsafe { GetSystemMetrics(SM_CXSMICON) }.max(16) as u32;
    Ok(Icon::from_rgba(icon::rgba(size, badge), size, size)?)
}

/// 트레이 아이콘을 만듭니다. 메시지 루프가 있는 스레드에서 호출합니다.
pub fn create(settings: &Settings) -> Result<(), Box<dyn Error>> {
    let visible = CheckMenuItem::new("오버레이 표시", true, settings.visible, None);
    let locked = CheckMenuItem::new("위치 잠금", true, settings.locked, None);
    let click_through = CheckMenuItem::new("클릭 통과", true, settings.click_through, None);
    let settings_item = MenuItem::new("설정...", true, None);
    let check_item = MenuItem::new("업데이트 확인", true, None);
    let quit = MenuItem::new("종료", true, None);

    let menu = Menu::new();
    menu.append_items(&[
        &visible,
        &locked,
        &click_through,
        &PredefinedMenuItem::separator(),
        &settings_item,
        &check_item,
        &PredefinedMenuItem::separator(),
        &quit,
    ])?;

    let icon = TrayIconBuilder::new()
        .with_menu(Box::new(menu.clone()))
        // 메뉴는 우클릭으로만 엽니다. 좌클릭은 오버레이 표시/숨김에 씁니다.
        .with_menu_on_left_click(false)
        .with_icon(tray_image(false)?)
        .with_tooltip(TOOLTIP)
        .build()?;

    MenuEvent::set_event_handler(Some(std::sync::Arc::new(on_menu)));
    TrayIconEvent::set_event_handler(Some(on_tray));
    TRAY.set(Some(Tray {
        icon,
        visible,
        locked,
        click_through,
        settings: settings_item,
        check: check_item,
        quit,
        menu,
        update_item: MenuItem::new("업데이트", true, None),
        update: None,
    }));
    Ok(())
}

/// 메뉴의 체크 표시를 현재 설정에 맞춥니다.
pub fn sync(settings: &Settings) {
    TRAY.with_borrow(|tray| {
        if let Some(tray) = tray {
            tray.visible.set_checked(settings.visible);
            tray.locked.set_checked(settings.locked);
            tray.click_through.set_checked(settings.click_through);
        }
    });
}

/// 트레이 우클릭 메뉴와 같은 메뉴를 커서 위치에 엽니다. 오버레이를 우클릭했을 때 씁니다.
/// 고른 항목은 트레이 메뉴와 같은 경로(`on_menu`)로 처리됩니다.
pub fn show_menu(hwnd: HWND) {
    // 메뉴가 떠 있는 동안에도 다른 메시지가 처리되므로 TRAY를 빌린 채로 열지 않습니다.
    let Some(menu) = TRAY.with_borrow(|tray| tray.as_ref().map(|tray| tray.menu.clone())) else {
        return;
    };
    // 메뉴가 떠 있는 동안에는 메뉴 라이브러리가 메뉴를 빌리고 있어 항목을 넣거나 뺄 수 없습니다.
    // 그동안 도착한 새 버전 확인 결과는 호출한 쪽이 메뉴가 닫힌 뒤에 반영합니다.
    MENU_OPEN.set(true);
    // SAFETY: hwnd는 유효한 오버레이 창입니다.
    unsafe { menu.show_context_menu_for_hwnd(hwnd.0 as isize, None) };
    MENU_OPEN.set(false);
}

/// `show_menu`로 연 메뉴가 떠 있는지 여부입니다. 떠 있는 동안에는 `set_update`를 부르면 안 됩니다.
pub fn is_menu_open() -> bool {
    MENU_OPEN.get()
}

/// 새 버전 확인 결과를 트레이에 반영합니다.
/// 새 버전이 있으면 아이콘에 표시를 붙이고 메뉴에 `업데이트 (v0.130)` 항목을 넣습니다.
pub fn set_update(update: Option<Update>) -> Result<(), Box<dyn Error>> {
    TRAY.with_borrow_mut(|tray| {
        let Some(tray) = tray else {
            return Ok(());
        };
        if tray.update == update {
            return Ok(());
        }
        match (&tray.update, &update) {
            (None, Some(_)) => tray.menu.insert(&tray.update_item, UPDATE_ITEM_POSITION)?,
            (Some(_), None) => tray.menu.remove(&tray.update_item)?,
            _ => {}
        }
        if let Some(update) = &update {
            tray.update_item
                .set_text(format!("업데이트 ({})", update.version));
        }
        tray.icon.set_icon(Some(tray_image(update.is_some())?))?;
        tray.update = update;
        Ok(())
    })
}

/// 새 버전 인스톨러를 실행합니다. 인스톨러가 이 프로그램을 끝내고 파일을 바꾼 뒤 다시 실행합니다.
fn start_update() {
    let Some(path) = TRAY.with_borrow(|tray| Some(tray.as_ref()?.update.as_ref()?.path.clone()))
    else {
        return;
    };
    launch_update(&path);
}

/// 지정한 인스톨러로 업데이트를 시작합니다. 이미 시작했으면 아무것도 하지 않습니다.
/// 업데이트 확인 창에서는 사용자에게 물어본 바로 그 인스톨러를 넘깁니다.
pub fn launch_update(path: &Path) {
    if UPDATE_STARTED.get() {
        return;
    }
    match updater::launch(path) {
        // 인스톨러가 두 번 실행되지 않도록 항목을 누를 수 없게 합니다.
        Ok(()) => {
            UPDATE_STARTED.set(true);
            TRAY.with_borrow(|tray| {
                if let Some(tray) = tray {
                    tray.update_item.set_enabled(false);
                }
            });
        }
        Err(e) => window::notify(
            &format!("업데이트를 시작하지 못했습니다.\n{}\n{e}", path.display()),
            MB_ICONERROR,
        ),
    }
}

fn on_menu(event: MenuEvent) {
    let action = TRAY.with_borrow(|tray| {
        let tray = tray.as_ref()?;
        let id = &event.id;
        Some(if id == tray.visible.id() {
            Action::ToggleVisible
        } else if id == tray.locked.id() {
            Action::ToggleLocked
        } else if id == tray.click_through.id() {
            Action::ToggleClickThrough
        } else if id == tray.settings.id() {
            Action::OpenSettings
        } else if id == tray.check.id() {
            Action::CheckUpdate
        } else if id == tray.update_item.id() {
            Action::Update
        } else if id == tray.quit.id() {
            Action::Quit
        } else {
            return None;
        })
    });

    match action {
        Some(Action::ToggleVisible) => toggle(|s| s.visible = !s.visible),
        Some(Action::ToggleLocked) => toggle(|s| s.locked = !s.locked),
        Some(Action::ToggleClickThrough) => toggle(|s| s.click_through = !s.click_through),
        Some(Action::OpenSettings) => settings_window::open(),
        Some(Action::CheckUpdate) => window::check_update_now(),
        Some(Action::Update) => start_update(),
        Some(Action::Quit) => window::quit(),
        None => {}
    }
}

fn on_tray(event: TrayIconEvent) {
    if let TrayIconEvent::Click {
        button: MouseButton::Left,
        button_state: MouseButtonState::Up,
        ..
    } = event
    {
        toggle(|s| s.visible = !s.visible);
    }
}

fn toggle(change: impl FnOnce(&mut Settings)) {
    window::with(|overlay| overlay.update_settings(change));
}
