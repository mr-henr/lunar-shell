//! The notification center's list: notifications grouped by app, newest
//! group first, and the bookkeeping of Windows' notification banners that
//! Lunar turns off while its island shows notifications instead. Also where
//! a click on a notification leads.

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

/// How a notification says its click must be answered (`activationType`).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum LaunchKind {
    /// The app comes forward and receives the notification's text.
    Foreground,
    /// The app answers without showing anything.
    Background,
    /// The notification's text is an address (a page, `ms-settings:`...).
    Protocol,
}

/// What a notification hands back to its app when clicked: the `launch` and
/// `activationType` of its `<toast>` element. It names the tab, the
/// conversation or the page the notification is about.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Launch {
    pub args: String,
    pub kind: LaunchKind,
}

impl Launch {
    pub fn new(args: &str, activation_type: &str) -> Self {
        let kind = match activation_type.to_ascii_lowercase().as_str() {
            "protocol" => LaunchKind::Protocol,
            "background" => LaunchKind::Background,
            _ => LaunchKind::Foreground,
        };
        Self { args: args.to_string(), kind }
    }
}

/// How Lunar answers a click on a notification.
#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Route {
    /// Open this address.
    Address(String),
    /// Hand this text to the app's notification callback, as Windows does.
    Callback(String),
    /// Start the Store app with this text.
    StoreApp(String),
    /// Bring the app's window forward, or open the app: the notification
    /// does not say where it leads, or only Windows can tell the app.
    Window,
}

/// Picks the [`Route`] of a click. `callback`: the app registered a
/// notification callback. `store_app`: it is a UWP app, which takes text
/// when it starts.
pub fn route(launch: Option<&Launch>, callback: bool, store_app: bool) -> Route {
    let Some(launch) = launch else { return Route::Window };
    match launch.kind {
        LaunchKind::Protocol if is_address(&launch.args) => Route::Address(launch.args.trim().to_string()),
        LaunchKind::Protocol => Route::Window,
        // Without text the callback is still told: the app may answer every
        // click the same way.
        _ if callback => Route::Callback(launch.args.clone()),
        LaunchKind::Foreground if store_app && !launch.args.is_empty() => Route::StoreApp(launch.args.clone()),
        _ => Route::Window,
    }
}

/// Whether `text` starts with a scheme (`https:`, `ms-settings:`). One
/// letter is a drive, so a file path is not an address.
fn is_address(text: &str) -> bool {
    text.trim().split_once(':').is_some_and(|(scheme, _)| {
        scheme.len() > 1
            && scheme.starts_with(|c: char| c.is_ascii_alphabetic())
            && scheme.chars().all(|c| c.is_ascii_alphanumeric() || matches!(c, '+' | '-' | '.'))
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn clicks_go_where_the_notification_leads() {
        let chat = Launch::new("0|0|Default|0|https://web.whatsapp.com/|p#chat", "");
        assert_eq!(route(Some(&chat), true, false), Route::Callback(chat.args.clone()));
        assert_eq!(route(Some(&chat), false, false), Route::Window);
        assert_eq!(route(None, true, true), Route::Window);

        let page = Launch::new("ms-settings:windowsupdate", "Protocol");
        assert_eq!(route(Some(&page), true, false), Route::Address(page.args.clone()));
        for path in [r"C:\Windows\notepad.exe", "notepad.exe", "", "a b:c"] {
            assert_eq!(route(Some(&Launch::new(path, "protocol")), true, false), Route::Window, "{path}");
        }

        let store = Launch::new("action=view&id=5", "foreground");
        assert_eq!(route(Some(&store), false, true), Route::StoreApp(store.args.clone()));
        assert_eq!(route(Some(&Launch::new("", "")), false, true), Route::Window);
        assert_eq!(route(Some(&Launch::new("", "")), true, false), Route::Callback(String::new()));
        // A Store app's background task cannot be started from outside.
        assert_eq!(route(Some(&Launch::new("x", "background")), false, true), Route::Window);
        assert_eq!(route(Some(&Launch::new("x", "background")), true, false), Route::Callback("x".into()));
    }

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
