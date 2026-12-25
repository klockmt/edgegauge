//! The agent's log: one JSON object per line on standard error, which journald keeps and dates.

use std::fmt::Display;

fn line(level: &str, event: &str, detail: &dyn Display) -> String {
    let detail = detail.to_string();
    serde_json::json!({"level": level, "event": event, "detail": detail}).to_string()
}

pub fn info(event: &str, detail: &dyn Display) {
    eprintln!("{}", line("info", event, detail));
}

pub fn error(event: &str, detail: &dyn Display) {
    eprintln!("{}", line("error", event, detail));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn writes_one_object_per_line() {
        let text = line("error", "history_unavailable", &"no \"dir\"\nhere");
        assert!(!text.contains('\n'), "{text}");
        let object: serde_json::Value = serde_json::from_str(&text).unwrap();
        assert_eq!(object["level"], "error");
        assert_eq!(object["detail"], "no \"dir\"\nhere");
        info("test", &1);
        error("test", &2);
    }
}
