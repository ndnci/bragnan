//! What the app does for the program in front, for the person who pressed its keys (ADR-0206): it types what they said,
//! and reads what they selected. On Wayland no program may do either for another, and macOS forgets that permission at
//! each update of an app that is not signed.

use tauri::AppHandle;

/// Whether this system lets the app type in another program and read what is selected there.
pub fn possible() -> bool {
    cfg!(windows) || (cfg!(target_os = "linux") && std::env::var_os("WAYLAND_DISPLAY").is_none())
}

/// What is selected is not read further: the message box takes no more.
const MOST: usize = 8_000;

fn kept(text: &str) -> Option<String> {
    let text: String = text.trim().chars().take(MOST).collect();
    (!text.is_empty()).then_some(text)
}

#[cfg(any(target_os = "linux", windows))]
pub fn write(text: &str) -> Result<(), String> {
    use enigo::{Enigo, Keyboard as _, Settings};
    let mut keyboard = Enigo::new(&Settings::default()).map_err(|e| e.to_string())?;
    let letters: Vec<char> = text.chars().collect();
    for piece in letters.chunks(20) {
        keyboard
            .text(&piece.iter().collect::<String>())
            .map_err(|e| e.to_string())?;
    }
    Ok(())
}

#[cfg(not(any(target_os = "linux", windows)))]
pub fn write(_: &str) -> Result<(), String> {
    Err("not on this system".to_owned())
}

/// What the person selected last, in any program.
#[cfg(target_os = "linux")]
pub async fn selected(app: &AppHandle) -> Option<String> {
    if !possible() {
        return None;
    }
    let (tells, told) = tokio::sync::oneshot::channel();
    app.run_on_main_thread(move || {
        gtk::Clipboard::get(&gtk::gdk::SELECTION_PRIMARY).request_text(move |_, text| {
            tells.send(text.and_then(kept)).ok();
        });
    })
    .ok()?;
    // The program that has it may not answer.
    let answer = tokio::time::timeout(std::time::Duration::from_secs(2), told).await;
    answer.ok()?.ok()?
}

#[cfg(windows)]
pub async fn selected(_: &AppHandle) -> Option<String> {
    use uiautomation::UIAutomation;
    use uiautomation::patterns::UITextPattern;

    let read = || -> uiautomation::Result<String> {
        let automation = UIAutomation::new()?;
        let walker = automation.get_control_view_walker()?;
        let mut at = automation.get_focused_element()?;
        // A page or a document knows its selection, not always the part of it that has the keyboard.
        for _ in 0..8 {
            if let Ok(ranges) = at.get_pattern::<UITextPattern>().and_then(|p| p.get_selection()) {
                let texts: Vec<String> = ranges
                    .iter()
                    .filter_map(|r| r.get_text(i32::try_from(MOST).unwrap_or(i32::MAX)).ok())
                    .collect();
                if texts.iter().any(|t| !t.trim().is_empty()) {
                    return Ok(texts.join("\n"));
                }
            }
            at = walker.get_parent(&at)?;
        }
        Ok(String::new())
    };
    let read = tauri::async_runtime::spawn_blocking(read).await;
    kept(&read.ok()?.ok()?)
}

#[cfg(not(any(target_os = "linux", windows)))]
pub async fn selected(_: &AppHandle) -> Option<String> {
    kept("")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_selection_is_words_and_not_a_whole_book() {
        assert_eq!(kept("  \n"), None);
        assert_eq!(kept(" a b\n").as_deref(), Some("a b"));
        assert_eq!(kept(&"é".repeat(MOST + 5)).map(|t| t.chars().count()), Some(MOST));
    }
}
