//! System tray icon with a small menu (Windows only).
//!
//! On other systems [`Tray::create`] returns `None` and the app runs as a
//! normal window without tray support.

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum TrayEvent {
    Open,
    StopAll,
    Quit,
}

#[cfg(windows)]
mod imp {
    use super::TrayEvent;
    use tray_icon::menu::{Menu, MenuEvent, MenuItem, PredefinedMenuItem};
    use tray_icon::{Icon, MouseButton, MouseButtonState, TrayIcon, TrayIconBuilder, TrayIconEvent};

    pub struct Tray {
        _icon: TrayIcon,
        open_item: MenuItem,
        stop_item: MenuItem,
        quit_item: MenuItem,
    }

    impl Tray {
        pub fn create(icon_rgba: Vec<u8>, width: u32, height: u32) -> Option<Self> {
            let icon = Icon::from_rgba(icon_rgba, width, height).ok()?;
            let menu = Menu::new();
            let open_item = MenuItem::new("BandwidthGuard", true, None);
            let stop_item = MenuItem::new("Stop", false, None);
            let quit_item = MenuItem::new("Quit", true, None);
            let separator = PredefinedMenuItem::separator();
            menu.append_items(&[
                &open_item,
                &stop_item,
                &separator,
                &quit_item,
            ])
            .ok()?;
            let icon = TrayIconBuilder::new()
                .with_menu(Box::new(menu))
                .with_tooltip("BandwidthGuard")
                .with_icon(icon)
                .build()
                .ok()?;
            Some(Self {
                _icon: icon,
                open_item,
                stop_item,
                quit_item,
            })
        }

        pub fn set_tooltip(&self, text: &str) {
            let _ = self._icon.set_tooltip(Some(text));
        }

        pub fn set_stop_enabled(&self, enabled: bool) {
            self.stop_item.set_enabled(enabled);
        }

        pub fn set_texts(&self, open: &str, stop: &str, quit: &str) {
            self.open_item.set_text(open);
            self.stop_item.set_text(stop);
            self.quit_item.set_text(quit);
        }

        pub fn hide(&self) {
            let _ = self._icon.set_visible(false);
        }

        /// Collect menu and icon events that arrived since the last call.
        pub fn poll(&self) -> Vec<TrayEvent> {
            let mut events = Vec::new();
            while let Ok(event) = MenuEvent::receiver().try_recv() {
                let id = event.id();
                if id == self.open_item.id() {
                    events.push(TrayEvent::Open);
                } else if id == self.stop_item.id() {
                    events.push(TrayEvent::StopAll);
                } else if id == self.quit_item.id() {
                    events.push(TrayEvent::Quit);
                }
            }
            while let Ok(event) = TrayIconEvent::receiver().try_recv() {
                if let TrayIconEvent::Click {
                    button: MouseButton::Left,
                    button_state: MouseButtonState::Up,
                    ..
                } = event
                {
                    events.push(TrayEvent::Open);
                }
            }
            events
        }
    }
}

#[cfg(not(windows))]
mod imp {
    use super::TrayEvent;

    pub struct Tray;

    impl Tray {
        pub fn create(_icon_rgba: Vec<u8>, _width: u32, _height: u32) -> Option<Self> {
            None
        }
        pub fn set_tooltip(&self, _text: &str) {}
        pub fn set_stop_enabled(&self, _enabled: bool) {}
        pub fn set_texts(&self, _open: &str, _stop: &str, _quit: &str) {}
        pub fn hide(&self) {}
        pub fn poll(&self) -> Vec<TrayEvent> {
            Vec::new()
        }
    }
}

pub use imp::Tray;
