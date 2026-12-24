//! 시스템 트레이 아이콘과 우클릭 메뉴입니다.

use std::cell::RefCell;
use std::error::Error;

use tray_icon::menu::{CheckMenuItem, Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};
use windows::Win32::UI::WindowsAndMessaging::{GetSystemMetrics, SM_CXSMICON};

use crate::icon;
use crate::overlay::window;
use crate::settings::Settings;
use crate::settings_window;

const TOOLTIP: &str = "INFX HW Monitor";

thread_local! {
    static TRAY: RefCell<Option<Tray>> = const { RefCell::new(None) };
}

struct Tray {
    // 버려지면 트레이에서 아이콘이 사라지므로 프로그램이 끝날 때까지 가지고 있습니다.
    _icon: TrayIcon,
    visible: CheckMenuItem,
    locked: CheckMenuItem,
    click_through: CheckMenuItem,
    settings: MenuItem,
    quit: MenuItem,
}

/// 메뉴에서 고른 동작입니다.
enum Action {
    ToggleVisible,
    ToggleLocked,
    ToggleClickThrough,
    OpenSettings,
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
    let quit = MenuItem::new("종료", true, None);

    let menu = Menu::new();
    menu.append_items(&[
        &visible,
        &locked,
        &click_through,
        &PredefinedMenuItem::separator(),
        &settings_item,
        &PredefinedMenuItem::separator(),
        &quit,
    ])?;

    let icon = TrayIconBuilder::new()
        .with_menu(Box::new(menu))
        // 메뉴는 우클릭으로만 엽니다. 좌클릭은 오버레이 표시/숨김에 씁니다.
        .with_menu_on_left_click(false)
        .with_icon(tray_image(false)?)
        .with_tooltip(TOOLTIP)
        .build()?;

    MenuEvent::set_event_handler(Some(std::sync::Arc::new(on_menu)));
    TrayIconEvent::set_event_handler(Some(on_tray));
    TRAY.set(Some(Tray {
        _icon: icon,
        visible,
        locked,
        click_through,
        settings: settings_item,
        quit,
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
