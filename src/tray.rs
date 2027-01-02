//! The tray icon and its menu.

use std::sync::Arc;

use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

use crate::events::{Event, emit};
use crate::paint;
use crate::status::Status;

pub struct Tray {
    icon: TrayIcon,
    status: MenuItem,
}

impl Tray {
    pub fn new() -> Result<Tray, String> {
        let status = MenuItem::new("Echo", false, None);
        let settings = MenuItem::new("Settings", true, None);
        let quit = MenuItem::new("Quit", true, None);
        let menu = Menu::with_items(&[&status, &PredefinedMenuItem::separator(), &settings, &quit]).map_err(|e| e.to_string())?;
        let icon = TrayIconBuilder::new()
            .with_menu(Box::new(menu))
            .with_menu_on_left_click(false)
            .with_icon(image(&Status::Starting))
            .build()
            .map_err(|e| format!("Cannot create the tray icon: {e}"))?;

        let quit = quit.id().clone();
        MenuEvent::set_event_handler(Some(Arc::new(move |e: MenuEvent| emit(if e.id == quit { Event::Quit } else { Event::Show }))));
        TrayIconEvent::set_event_handler(Some(|e| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = e {
                emit(Event::Show);
            }
        }));
        Ok(Tray { icon, status })
    }

    pub fn show(&self, s: &Status, hotkey: &str, language: &str) {
        let mut label = s.label(hotkey);
        if *s == Status::Ready {
            label = format!("{language}. {label}");
        }
        // Failing to update the icon (Explorer restarting, say) is no reason to stop dictation.
        let _ = self.icon.set_icon(Some(image(s)));
        let _ = self.icon.set_tooltip(Some(format!("Echo: {label}").chars().take(120).collect::<String>())); // at most 127
        self.status.set_text(label);
    }
}

fn image(s: &Status) -> Icon {
    let color = match s {
        Status::Ready => paint::FOREST,
        Status::Recording | Status::HandsFree => paint::EMBER,
        Status::Transcribing => paint::LAVENDER,
        Status::Starting | Status::Error(_) => paint::FOG,
    };
    Icon::from_rgba(paint::badge(color), paint::BADGE, paint::BADGE).expect("the buffer has this size")
}
