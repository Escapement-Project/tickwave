//! Holding the window still while the desktop asks for reduced motion.

use std::time::Duration;

use egui::{Context, Id};

fn motion_id() -> Id {
    Id::unique("escapement-motion")
}

/// Whether the window may move: false when the desktop asks for reduced motion, and in tests whose
/// pictures would otherwise depend on when they were taken. Off, egui's own animations, its fades
/// and scrolling, finish at once, and [`motion`] tells the window's own to hold still.
pub fn set_motion(ctx: &Context, on: bool) {
    ctx.data_mut(|d| d.insert_temp(motion_id(), on));
    let moving = egui::Style::default();
    ctx.all_styles_mut(|style| {
        if on {
            style.animation_time = moving.animation_time;
            style.scroll_animation = moving.scroll_animation;
        } else {
            style.animation_time = 0.0;
            style.scroll_animation = egui::style::ScrollAnimation::none();
        }
    });
}

/// Whether the window may move, as [`set_motion`] last said; true until it has.
#[must_use]
pub fn motion(ctx: &Context) -> bool {
    ctx.data(|d| d.get_temp::<bool>(motion_id()))
        .unwrap_or(true)
}

/// How often the window reads the desktop's reduced-motion setting again.
const MOTION_EVERY: Duration = Duration::from_secs(2);

/// Holds the window still while the desktop asks for reduced motion: read at start, then again
/// every 2 s on a thread of its own, so a change made while the window runs is followed.
pub fn follow_desktop_motion(ctx: &Context) {
    let mut reads = reader();
    let mut reduced = reads();
    set_motion(ctx, !reduced);
    let ctx = ctx.clone();
    let watcher = std::thread::Builder::new()
        .name("motion".into())
        .spawn(move || {
            loop {
                std::thread::sleep(MOTION_EVERY);
                let now = reads();
                if now != reduced {
                    reduced = now;
                    set_motion(&ctx, !reduced);
                    ctx.request_repaint();
                }
            }
        });
    if let Err(error) = watcher {
        tracing::debug!("not following the desktop's motion setting: {error}");
    }
}

/// The XDG portal's `reduced-motion` setting: 1 when the desktop asks for reduced motion.
#[cfg(target_os = "linux")]
fn portal_reduced_motion(connection: &zbus::blocking::Connection) -> zbus::Result<u32> {
    let reply = connection.call_method(
        Some("org.freedesktop.portal.Desktop"),
        "/org/freedesktop/portal/desktop",
        Some("org.freedesktop.portal.Settings"),
        "ReadOne",
        &("org.freedesktop.appearance", "reduced-motion"),
    )?;
    let value: zbus::zvariant::OwnedValue = reply.body().deserialize()?;
    Ok(u32::try_from(value)?)
}

/// Reads whether the desktop asks for reduced motion, through one session bus connection kept for
/// as long as the window follows the setting. Without a portal, or with one too old to have the
/// setting, the window moves.
#[cfg(target_os = "linux")]
fn reader() -> impl FnMut() -> bool + Send + 'static {
    let connection = zbus::blocking::Connection::session()
        .inspect_err(|error| tracing::debug!("no session bus for the motion setting: {error}"))
        .ok();
    move || match connection.as_ref().map(portal_reduced_motion) {
        Some(Ok(setting)) => setting == 1,
        Some(Err(error)) => {
            tracing::debug!("no reduced-motion setting: {error}");
            false
        }
        None => false,
    }
}

/// Reads whether the desktop asks for reduced motion.
#[cfg(not(target_os = "linux"))]
fn reader() -> impl FnMut() -> bool + Send + 'static {
    desktop_reduces_motion
}

/// Whether Windows' animation setting is off ("Animation effects", or "Show animations in Windows"
/// before Windows 11). If it cannot be read, the window moves.
#[cfg(target_os = "windows")]
fn desktop_reduces_motion() -> bool {
    match windows::UI::ViewManagement::UISettings::new().and_then(|ui| ui.AnimationsEnabled()) {
        Ok(enabled) => !enabled,
        Err(error) => {
            tracing::debug!("no animation setting: {error}");
            false
        }
    }
}

/// Whether "Reduce motion" is on in macOS's accessibility settings.
#[cfg(target_os = "macos")]
fn desktop_reduces_motion() -> bool {
    objc2_app_kit::NSWorkspace::sharedWorkspace().accessibilityDisplayShouldReduceMotion()
}

#[cfg(not(any(target_os = "linux", target_os = "windows", target_os = "macos")))]
fn desktop_reduces_motion() -> bool {
    false
}

#[cfg(test)]
mod tests {
    /// The desktop's reduced-motion setting as the window reads it at start. Needs a session bus.
    #[cfg(target_os = "linux")]
    #[test]
    #[ignore = "reads the desktop's portal"]
    fn reads_the_desktops_motion_setting() {
        let connection = zbus::blocking::Connection::session().expect("a session bus");
        let setting = super::portal_reduced_motion(&connection).expect("the portal answers");
        assert!(setting <= 1, "reduced-motion is 0 or 1, not {setting}");
        println!("reduced-motion: {setting}");
    }
}
