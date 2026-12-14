// Ausplit - Copyright (c) 2026 Panth Patel
// SPDX-License-Identifier: PolyForm-Noncommercial-1.0.0
// https://github.com/panthpatel12/Ausplit
// ausplit-canary: ausplit-vcse87kn637p

use tray_icon::menu::{Menu, MenuEvent, MenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

pub enum TrayAction {
    ToggleMiniMixer,
    OpenMain,
    Quit,
}

pub struct TrayController {
    _tray: TrayIcon,
    open_item_id: tray_icon::menu::MenuId,
    quit_item_id: tray_icon::menu::MenuId,
}

impl TrayController {
    pub fn new() -> Result<Self, String> {
        let icon = build_ausplit_icon()?;
        let menu = Menu::new();
        let open_item = MenuItem::new("Open Ausplit", true, None);
        let quit_item = MenuItem::new("Quit", true, None);
        let open_item_id = open_item.id().clone();
        let quit_item_id = quit_item.id().clone();

        menu.append(&open_item)
            .map_err(|e| format!("Failed to append Open menu item: {e}"))?;
        menu.append(&quit_item)
            .map_err(|e| format!("Failed to append Quit menu item: {e}"))?;

        let tray = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_tooltip("Ausplit")
            .with_icon(icon)
            .with_menu_on_left_click(false)
            .build()
            .map_err(|e| format!("Failed to create tray icon: {e}"))?;

        Ok(Self {
            _tray: tray,
            open_item_id,
            quit_item_id,
        })
    }

    pub fn poll_actions(&self) -> Vec<TrayAction> {
        let mut actions = Vec::new();
        while let Ok(ev) = TrayIconEvent::receiver().try_recv() {
            if let TrayIconEvent::Click {
                button: MouseButton::Left,
                button_state: MouseButtonState::Up,
                ..
            } = ev
            {
                actions.push(TrayAction::ToggleMiniMixer);
            }
        }
        while let Ok(ev) = MenuEvent::receiver().try_recv() {
            if ev.id == self.open_item_id {
                actions.push(TrayAction::OpenMain);
            } else if ev.id == self.quit_item_id {
                actions.push(TrayAction::Quit);
            }
        }
        actions
    }
}

/// Generates a 32x32 RGBA Ausplit icon (#0B0E14 background + #22D3EE cyan equalizer bars).
pub fn build_ausplit_icon() -> Result<Icon, String> {
    let rgba = generate_icon_rgba(32);
    Icon::from_rgba(rgba, 32, 32).map_err(|e| format!("Failed to build tray icon: {e}"))
}

pub fn generate_icon_rgba(size: u32) -> Vec<u8> {
    let mut data = vec![0u8; (size * size * 4) as usize];
    for y in 0..size {
        for x in 0..size {
            let idx = ((y * size + x) * 4) as usize;
            // Background #0B0E14
            let mut r = 0x0Bu8;
            let mut g = 0x0Eu8;
            let mut b = 0x14u8;
            let a = 0xFFu8;

            // 3 cyan equalizer bars (#22D3EE)
            let in_bar1 = (6..=10).contains(&x) && (12..=24).contains(&y);
            let in_bar2 = (14..=18).contains(&x) && (7..=24).contains(&y);
            let in_bar3 = (22..=26).contains(&x) && (15..=24).contains(&y);

            if in_bar1 || in_bar2 || in_bar3 {
                r = 0x22;
                g = 0xD3;
                b = 0xEE;
            }

            data[idx] = r;
            data[idx + 1] = g;
            data[idx + 2] = b;
            data[idx + 3] = a;
        }
    }
    data
}
