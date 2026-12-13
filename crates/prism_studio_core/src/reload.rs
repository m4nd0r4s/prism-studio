//! The reload report (S12): what a hot reload did, read from the line `bevy_gobo` logs
//! (`reloaded: reloaded · 3 behaviours · 5 instances · ... · 2 tasks restarted · 4.1 ms`) or
//! `reload rejected, the old scripts keep running:` followed by the first error.
//!
//! The log is the only channel the game offers (S7 deliberately added no hook), so this parses
//! the text of `ReloadReport`'s `Display`; an unknown segment is kept in `extra` rather than lost.

/// What one reload changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ReloadReport {
    pub behaviours: usize,
    pub instances: usize,
    pub systems: usize,
    pub fields_migrated: usize,
    pub defaults: usize,
    pub dropped: usize,
    /// `Ship.speed: 3` segments: the exports whose default changed, with the instances that followed.
    pub export_defaults: Vec<String>,
    pub tasks_restarted: usize,
    pub tasks_aborted: usize,
    pub tasks_finishing_old: usize,
    /// Tenths of a millisecond.
    pub ms_x10: u64,
    /// The game refused the change: the old code keeps running. The first error, with its place.
    pub rejected: Option<String>,
    /// Segments this parser does not know.
    pub extra: Vec<String>,
}

fn lead(seg: &str) -> Option<usize> {
    seg.split_whitespace().next()?.parse().ok()
}

/// Reads the message of a `bevy_gobo` reload log line; `None` for any other message.
pub fn parse(message: &str) -> Option<ReloadReport> {
    if message.starts_with("reload rejected") {
        let why = message
            .lines()
            .skip(1)
            .find(|l| !l.trim().is_empty())
            .unwrap_or("see the console")
            .trim()
            .to_string();
        return Some(ReloadReport {
            rejected: Some(why),
            ..Default::default()
        });
    }
    let body = message.strip_prefix("reloaded:")?.trim();
    let mut r = ReloadReport::default();
    for seg in body.split(" · ") {
        let seg = seg.trim();
        let n = lead(seg).unwrap_or(0);
        if seg == "reloaded" {
        } else if seg.ends_with(" behaviours") || seg.ends_with(" behaviour") {
            r.behaviours = n;
        } else if seg.ends_with(" instances") || seg.ends_with(" instance") {
            r.instances = n;
        } else if seg.ends_with(" systems") || seg.ends_with(" system") {
            r.systems = n;
        } else if seg.ends_with("fields migrated") {
            r.fields_migrated = n;
        } else if seg.ends_with(" defaults") {
            r.defaults = n;
        } else if seg.ends_with(" dropped") {
            r.dropped = n;
        } else if seg.contains("export defaults changed") {
            if let (Some(a), Some(b)) = (seg.find('('), seg.rfind(')')) {
                r.export_defaults = seg[a + 1..b].split(", ").map(str::to_string).collect();
            }
        } else if seg.ends_with("tasks restarted") {
            r.tasks_restarted = n;
        } else if seg.ends_with(" aborted") {
            r.tasks_aborted = n;
        } else if seg.ends_with("finishing on old code") {
            r.tasks_finishing_old = n;
        } else if let Some(ms) = seg.strip_suffix(" ms").and_then(|s| s.parse::<f64>().ok()) {
            r.ms_x10 = (ms * 10.0).round() as u64;
        } else {
            r.extra.push(seg.to_string());
        }
    }
    Some(r)
}

impl ReloadReport {
    /// One line for a toast or the console: only what is not zero.
    pub fn summary(&self) -> String {
        if let Some(why) = &self.rejected {
            return format!("kept the old code: {why}");
        }
        let mut parts = Vec::new();
        let mut add = |n: usize, what: &str| {
            if n > 0 {
                parts.push(format!("{n} {what}"));
            }
        };
        add(self.instances, "instances");
        add(self.tasks_restarted, "tasks restarted");
        add(self.tasks_aborted, "tasks aborted");
        add(self.tasks_finishing_old, "tasks finishing on the old code");
        add(self.fields_migrated, "fields migrated");
        add(self.defaults, "new defaults");
        add(self.dropped, "fields dropped");
        if !self.export_defaults.is_empty() {
            parts.push(format!(
                "exports changed: {}",
                self.export_defaults.join(", ")
            ));
        }
        if parts.is_empty() {
            parts.push("nothing to carry over".into());
        }
        parts.join(" · ")
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_reload_line_is_read_into_counts() {
        let r = parse("reloaded: reloaded · 3 behaviours · 5 instances · 2 systems · 1 fields migrated · 2 defaults · 0 dropped · 1 export defaults changed (Ship.speed: 3) · 2 tasks restarted · 1 aborted · 0 finishing on old code · 4.1 ms").unwrap();
        assert_eq!((r.behaviours, r.instances, r.systems), (3, 5, 2));
        assert_eq!((r.fields_migrated, r.defaults, r.dropped), (1, 2, 0));
        assert_eq!(r.export_defaults, vec!["Ship.speed: 3".to_string()]);
        assert_eq!((r.tasks_restarted, r.tasks_aborted), (2, 1));
        assert_eq!(r.ms_x10, 41);
        assert!(r.extra.is_empty() && r.rejected.is_none());
        assert_eq!(
            r.summary(),
            "5 instances · 2 tasks restarted · 1 tasks aborted · 1 fields migrated · 2 new defaults · exports changed: Ship.speed: 3"
        );
    }

    #[test]
    fn a_rejection_keeps_the_first_error_and_says_the_old_code_runs() {
        let r = parse("reload rejected, the old scripts keep running:\nship.gobo:12:5: unknown name `speeed`\nmore").unwrap();
        assert_eq!(
            r.rejected.as_deref(),
            Some("ship.gobo:12:5: unknown name `speeed`")
        );
        assert!(r.summary().starts_with("kept the old code"));
        assert!(parse("scripts changed on disk").is_none());
    }
}
