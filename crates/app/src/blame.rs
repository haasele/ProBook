//! Inline "who changed this line" note after the caret's line, like Zed's git blame.
use crate::theme::c;
use eframe::egui::{self, Align2, FontId, text::CCursor};
use serde_json::Value;

/// "3 days ago" style age. Pure so it can be tested.
pub fn ago(now: u64, then: u64) -> String {
    let s = now.saturating_sub(then);
    let (n, unit) = match s {
        0..=59 => return "just now".into(),
        60..=3599 => (s / 60, "minute"),
        3600..=86_399 => (s / 3600, "hour"),
        86_400..=604_799 => (s / 86_400, "day"),
        604_800..=2_629_799 => (s / 604_800, "week"),
        2_629_800..=31_557_599 => (s / 2_629_800, "month"),
        _ => (s / 31_557_600, "year"),
    };
    format!("{n} {unit}{} ago", if n == 1 { "" } else { "s" })
}

fn now() -> u64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .map_or(0, |d| d.as_secs())
}

/// Draws the blame text right of the end of the caret's line. `lines` comes from the backend
/// (author, unix time, summary, short hash per line); `dirty` means the file has unsaved edits.
pub fn paint(
    ui: &egui::Ui,
    output: &egui::text_edit::TextEditOutput,
    text: &str,
    cursor: usize,
    lines: &[Value],
    dirty: bool,
) {
    if lines.is_empty() {
        return;
    }
    let mut start = 0;
    for (n, l) in text.split('\n').enumerate() {
        let len = l.chars().count();
        if cursor <= start + len {
            let end = start + len;
            let label = match lines.get(n) {
                _ if dirty => "You, uncommitted".to_string(),
                Some(row) if row[0].as_str().is_some_and(|a| !a.is_empty()) => format!(
                    "{}, {}",
                    row[0].as_str().unwrap_or_default(),
                    ago(now(), row[1].as_u64().unwrap_or(0))
                ),
                Some(_) => "You, uncommitted".to_string(),
                None => return,
            };
            let rect = output
                .galley
                .pos_from_cursor(CCursor::new(end))
                .translate(output.galley_pos.to_vec2());
            let font = FontId::new(
                (crate::settings::code_size() * 0.9).max(11.0),
                egui::FontFamily::Proportional,
            );
            let x = rect.right() + 32.0;
            let clip = ui.clip_rect();
            if x < clip.right() - 80.0 {
                let painter = ui.painter().with_clip_rect(clip);
                painter.text(
                    egui::pos2(x, rect.center().y),
                    Align2::LEFT_CENTER,
                    label,
                    font,
                    c::outline(),
                );
            }
            return;
        }
        start += len + 1;
    }
}

#[cfg(test)]
mod tests {
    use super::ago;

    #[test]
    fn ages() {
        assert_eq!(ago(100, 100), "just now");
        assert_eq!(ago(3700, 0), "1 hour ago");
        assert_eq!(ago(86_400 * 8, 0), "1 week ago");
        assert_eq!(ago(86_400 * 3, 0), "3 days ago");
        assert_eq!(ago(31_557_600 * 2, 0), "2 years ago");
    }
}
