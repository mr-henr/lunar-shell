//! The notification center's list: notifications grouped by app, newest
//! group first, and the bookkeeping of Windows' notification banners that
//! Lunar turns off while its island shows notifications instead.

/// What the grouping needs of a notification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Notice {
    /// The sender: its AppUserModelID, else its name.
    pub app: String,
    /// When it arrived, in any increasing unit (0 when unknown).
    pub created: i64,
}

/// One app's notifications, as indices into the list given to [`group`],
/// newest first.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Group {
    pub app: String,
    pub items: Vec<usize>,
    /// When its newest notification arrived.
    pub newest: i64,
}

/// Groups `notices` by app. Groups come newest first, and so do the
/// notifications in each; notifications with the same time keep their order.
pub fn group(notices: &[Notice]) -> Vec<Group> {
    let mut order: Vec<usize> = (0..notices.len()).collect();
    order.sort_by(|&a, &b| notices[b].created.cmp(&notices[a].created));
    let mut groups: Vec<Group> = Vec::new();
    for i in order {
        let n = &notices[i];
        match groups.iter_mut().find(|g| g.app == n.app) {
            Some(g) => g.items.push(i),
            None => groups.push(Group { app: n.app.clone(), items: vec![i], newest: n.created }),
        }
    }
    groups
}

/// A banner setting Lunar changed, to put back later: the app's key under
/// `Notifications\Settings` and its `ShowBanner` value before (`None` when
/// it had none, which means on).
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Changed {
    pub app: String,
    pub before: Option<u32>,
}

/// Apps among `apps` (with their current `ShowBanner` value) whose banners
/// Lunar should turn off: every one still showing them, including apps
/// Lunar changed before whose banners came back (a record left from an
/// older version). Apps whose banners the person turned off stay untouched
/// and are not recorded, so turning the option off never turns them on.
pub fn to_silence(apps: &[(String, Option<u32>)]) -> Vec<&(String, Option<u32>)> {
    apps.iter().filter(|(_, value)| *value != Some(0)).collect()
}

/// Whether `app` is already in the record (its first `before` is kept).
pub fn recorded(changed: &[Changed], app: &str) -> bool {
    changed.iter().any(|c| c.app.eq_ignore_ascii_case(app))
}

/// The record file: one `app<TAB>before` line per change (`-` for none).
pub fn write_record(changed: &[Changed]) -> String {
    changed.iter().map(|c| format!("{}\t{}\n", c.app, c.before.map_or("-".to_string(), |v| v.to_string()))).collect()
}

pub fn read_record(text: &str) -> Vec<Changed> {
    text.lines()
        .filter_map(|line| {
            let (app, before) = line.split_once('\t')?;
            let app = app.trim();
            if app.is_empty() {
                return None;
            }
            let before = match before.trim() {
                "-" => None,
                v => Some(v.parse().ok()?),
            };
            Some(Changed { app: app.to_string(), before })
        })
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn n(app: &str, created: i64) -> Notice {
        Notice { app: app.into(), created }
    }

    #[test]
    fn groups_newest_first() {
        let list = [n("brave", 10), n("claude", 30), n("brave", 20), n("mail", 5)];
        let g = group(&list);
        let apps: Vec<&str> = g.iter().map(|g| g.app.as_str()).collect();
        assert_eq!(apps, ["claude", "brave", "mail"]);
        assert_eq!(g[1].items, vec![2, 0]);
        assert_eq!(g[1].newest, 20);
        assert!(group(&[]).is_empty());
    }

    #[test]
    fn banners_to_silence_are_those_still_showing() {
        let apps = vec![("A".to_string(), None), ("B".to_string(), Some(0)), ("C".to_string(), Some(1))];
        let picked: Vec<&str> = to_silence(&apps).iter().map(|(a, _)| a.as_str()).collect();
        assert_eq!(picked, ["A", "C"]);
        let changed = vec![Changed { app: "c".into(), before: Some(1) }];
        assert!(recorded(&changed, "C"));
        assert!(!recorded(&changed, "A"));
    }

    #[test]
    fn record_round_trips() {
        let changed = vec![Changed { app: "App!x".into(), before: None }, Changed { app: "B".into(), before: Some(1) }];
        assert_eq!(read_record(&write_record(&changed)), changed);
        assert!(read_record("broken line\n\t1\n").is_empty());
    }
}
