// SPDX-License-Identifier: MIT
//! Running a window: the shared deadline, the window errors and screenshots for the README.

use eframe::egui::{self};
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, LazyLock, Mutex};
use std::time::{Duration, SystemTime, UNIX_EPOCH};

/// Seconds for the whole load; the skill runs the program with a 600 s Bash timeout.
pub(crate) const POPUP_TIMEOUT: u64 = 540;

/// Why a window could not be shown.
#[derive(Debug, thiserror::Error)]
pub(crate) enum PopupError {
    /// No `DISPLAY` or `WAYLAND_DISPLAY`: the caller falls back to the saved choices.
    #[error("no display")]
    #[cfg_attr(
        not(all(unix, not(target_os = "macos"))),
        expect(dead_code, reason = "only X11/Wayland builds can lack a display")
    )]
    NoDisplay,
    /// The window system or the graphics stack refused to start.
    #[error("{0}")]
    Window(#[from] eframe::Error),
}

/// Why a screenshot was not saved.
#[derive(Debug, thiserror::Error)]
pub(super) enum ScreenshotError {
    #[error("{0}")]
    Io(#[from] std::io::Error),
    #[error("{0}")]
    Encode(#[from] png::EncodingError),
}

/// Ok when a window can be shown at all.
#[cfg(all(unix, not(target_os = "macos")))]
pub(super) fn have_display() -> Result<(), PopupError> {
    let set = |k: &str| std::env::var_os(k).is_some_and(|v| !v.is_empty());
    if !set("DISPLAY") && !set("WAYLAND_DISPLAY") {
        return Err(PopupError::NoDisplay);
    }
    Ok(())
}

/// Windows and macOS always have a display.
#[cfg(not(all(unix, not(target_os = "macos"))))]
#[expect(clippy::unnecessary_wraps, reason = "same signature as the X11/Wayland check")]
pub(super) fn have_display() -> Result<(), PopupError> {
    Ok(())
}

/// Seconds since the epoch at which every popup of this load gives up. A restarted run
/// (after the first-use window) is handed the value in `RESEARCHER_DEADLINE`, see
/// [`deadline_secs`]; the process environment itself is never changed.
pub(super) static DEADLINE: LazyLock<u64> = LazyLock::new(|| {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());

    std::env::var("RESEARCHER_DEADLINE")
        .ok()
        .and_then(|v| v.parse::<u64>().ok())
        .filter(|d| *d > now && *d <= now + POPUP_TIMEOUT)
        .unwrap_or(now + POPUP_TIMEOUT)
});

/// The deadline as epoch seconds, to hand to a restarted run through `Command::env`.
pub(crate) fn deadline_secs() -> u64 {
    *DEADLINE
}

/// Time left until the deadline (fixes the deadline on first use).
pub(crate) fn remaining() -> Duration {
    let now = SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs());
    Duration::from_secs(DEADLINE.saturating_sub(now))
}

/// Put the window's answer in `slot` (the first answer stays) and ask the window to close.
pub(super) fn hand_back<T>(slot: &Mutex<Option<T>>, closing: &mut bool, ctx: &egui::Context, value: T) {
    let mut slot = slot.lock().unwrap_or_else(std::sync::PoisonError::into_inner);
    if slot.is_none() {
        *slot = Some(value);
    }
    drop(slot);
    *closing = true;
    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
}

pub(super) fn run(title: &str, size: [f32; 2], app: Box<dyn eframe::App>) -> Result<(), PopupError> {
    have_display()?;
    let left = remaining();
    let options = eframe::NativeOptions {
        viewport: egui::ViewportBuilder::default().with_title(title).with_app_id("researcher").with_inner_size(size),
        ..Default::default()
    };
    // A last guard: if the window never answers (a stuck compositor), stop well inside the
    // skill's 600 s limit instead of being killed without a word.
    let closed = Arc::new(AtomicBool::new(false));
    let flag = Arc::clone(&closed);
    std::thread::spawn(move || watchdog(left + Duration::from_secs(20), &flag));
    let shown = eframe::run_native(
        "researcher",
        options,
        Box::new(|cc| {
            cc.egui_ctx.set_theme(egui::Theme::Dark);
            Ok(app)
        }),
    );
    closed.store(true, Ordering::SeqCst); // answered: the load (or a restarted run) may take its time
    shown?;
    Ok(())
}

/// Wait `wait`, then end the program with TIMEOUT unless the window has closed by then.
fn watchdog(wait: Duration, closed: &AtomicBool) {
    std::thread::sleep(wait);
    if closed.load(Ordering::SeqCst) {
        return;
    }
    println!("TIMEOUT: popup closed after {POPUP_TIMEOUT} s without a choice, nothing loaded");
    std::process::exit(4);
}

/// `RESEARCHER_SCREENSHOT=FILE.png`: save the window as a PNG after it has settled, then close
/// it as Cancel (nothing loaded, nothing saved). Used by tools/screenshots.sh for the README.
pub(super) struct Shot {
    pub(super) path: PathBuf,
    pub(super) frames: u32,
    pub(super) requested: bool,
    pub(super) done: Arc<AtomicBool>,
}

impl Shot {
    pub(super) fn from_env() -> Option<Shot> {
        let path = std::env::var_os("RESEARCHER_SCREENSHOT").filter(|p| !p.is_empty()).map(PathBuf::from)?;
        Some(Shot { path, frames: 0, requested: false, done: Arc::new(AtomicBool::new(false)) })
    }
}

/// Drives a screenshot; true once the picture is written.
pub(super) fn shot_taken(shot: &mut Option<Shot>, ctx: &egui::Context) -> bool {
    let Some(s) = shot else { return false };
    s.frames += 1;
    if !s.requested && s.frames >= 20 {
        s.requested = true;
        let (path, done) = (s.path.clone(), Arc::clone(&s.done));
        ctx.request_screenshot(move |img| {
            if let Err(e) = save_png(&path, &img) {
                eprintln!("screenshot {}: {e}", path.display());
            }
            done.store(true, Ordering::SeqCst);
        });
        ctx.request_repaint();
    }
    s.done.load(Ordering::SeqCst)
}

pub(super) fn save_png(path: &Path, img: &egui::ColorImage) -> Result<(), ScreenshotError> {
    let [w, h] = img.size;
    let file = std::fs::File::create(path)?;
    let mut enc = png::Encoder::new(std::io::BufWriter::new(file), w as u32, h as u32);
    enc.set_color(png::ColorType::Rgba);
    enc.set_depth(png::BitDepth::Eight);
    let data: Vec<u8> = img.pixels.iter().flat_map(eframe::egui::Color32::to_array).collect();
    enc.write_header().and_then(|mut wr| wr.write_image_data(&data))?;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A window that has closed is never timed out afterwards (this would exit the test run).
    #[test]
    fn the_watchdog_stays_quiet_once_the_window_closed() {
        watchdog(Duration::ZERO, &AtomicBool::new(true));
    }
}
