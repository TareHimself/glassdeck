//! The tray icon. Closing the window hides the app there, unless it's set to quit, and its previews
//! stop drawing until it's shown again, as they do while it's minimized. The keyboard never notices;
//! glassdeckd runs it either way.

use std::sync::atomic::{AtomicBool, Ordering};

use tauri::menu::{Menu, MenuItem};
use tauri::tray::{MouseButton, MouseButtonState, TrayIconBuilder, TrayIconEvent};
use tauri::{AppHandle, Manager};

use crate::{canvas_preview, preview, quit, texts, widget_layer};

const OPEN: &str = "open";
const QUIT: &str = "quit";

pub fn install(app: &AppHandle) -> tauri::Result<()> {
    let menu = Menu::with_items(app, &[&MenuItem::with_id(app, OPEN, texts::OPEN, true, None::<&str>)?, &MenuItem::with_id(app, QUIT, texts::QUIT, true, None::<&str>)?])?;
    let mut tray = TrayIconBuilder::new()
        .tooltip(texts::APP)
        .menu(&menu)
        .show_menu_on_left_click(false)
        .on_menu_event(|app, event| match event.id().as_ref() {
            OPEN => show(app),
            QUIT => quit::ask(app),
            _ => {}
        })
        .on_tray_icon_event(|tray, event| {
            if let TrayIconEvent::Click { button: MouseButton::Left, button_state: MouseButtonState::Up, .. } = event {
                show(tray.app_handle());
            }
        });
    if let Some(icon) = app.default_window_icon() {
        tray = tray.icon(icon.clone());
    }
    tray.build(app)?;
    Ok(())
}

/// Brings the window back, from the tray or a second launch, and lets the previews draw again.
pub fn show(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else {
        return eprintln!("there's no main window to show");
    };
    if let Err(e) = window.show().and_then(|()| window.unminimize()).and_then(|()| window.set_focus()) {
        eprintln!("showing the window: {e}");
    }
    set_previews_visible(app, true);
}

/// Hides the window to the tray; the previews stop drawing.
pub fn hide(app: &AppHandle) {
    let Some(window) = app.get_webview_window("main") else { return };
    if let Err(e) = window.hide() {
        eprintln!("hiding the window: {e}");
    }
    set_previews_visible(app, false);
}

/// Whether the window was minimized when it last changed size.
#[derive(Default)]
pub struct Minimized(AtomicBool);

/// Minimizing stops the previews as hiding to the tray does, and restoring starts them again.
pub fn follow_minimized(app: &AppHandle, minimized: bool) {
    if app.state::<Minimized>().0.swap(minimized, Ordering::Relaxed) != minimized {
        set_previews_visible(app, !minimized);
    }
}

fn set_previews_visible(app: &AppHandle, visible: bool) {
    app.state::<preview::Preview>().send(preview::Command::Visible(visible));
    app.state::<canvas_preview::CanvasPreview>().send(canvas_preview::Command::Visible(visible));
    app.state::<widget_layer::WidgetLayer>().send(widget_layer::Command::Visible(visible));
    set_page_visible(app, visible);
}

/// WebView2 doesn't see its window hidden or minimized. Told, the page's `document.hidden` follows, so the
/// keyboard look pauses, and the page stops drawing.
fn set_page_visible(app: &AppHandle, visible: bool) {
    let Some(window) = app.get_webview_window("main") else { return };
    let told = window.with_webview(move |webview| {
        if let Err(e) = unsafe { webview.controller().SetIsVisible(visible) } {
            eprintln!("telling the page it's shown ({visible}): {e}");
        }
    });
    if let Err(e) = told {
        eprintln!("reaching the page to say it's shown ({visible}): {e}");
    }
}
