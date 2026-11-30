//! Which kind of writing an app is for.
//!
//! The cleanup model gets the category beside the app's name, and the user's
//! tone for that category. The table is keyed by bundle id; a browser is
//! "other" unless its window title names a web app from the same list.

use crate::settings::{CleanupTone, CleanupTones};
use serde::{Deserialize, Serialize};
use specta::Type;

#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash, Serialize, Deserialize, Type)]
#[serde(rename_all = "snake_case")]
pub enum AppCategory {
    Personal,
    Work,
    Email,
    Other,
}

impl AppCategory {
    /// The wording the prompt was benchmarked with.
    pub fn prompt_name(self) -> &'static str {
        match self {
            Self::Personal => "personal chat",
            Self::Work => "work chat",
            Self::Email => "email",
            Self::Other => "other",
        }
    }
}

impl CleanupTones {
    pub fn for_category(&self, category: AppCategory) -> CleanupTone {
        match category {
            AppCategory::Personal => self.personal,
            AppCategory::Work => self.work,
            AppCategory::Email => self.email,
            AppCategory::Other => self.other,
        }
    }
}

const PERSONAL_CHAT: &[&str] = &[
    "com.apple.MobileSMS",
    "net.whatsapp.WhatsApp",
    "ru.keepcoder.Telegram",
    "org.telegram.desktop",
    "org.whispersystems.signal-desktop",
    "com.facebook.archon",
    "com.hnc.Discord",
    "com.tencent.xinWeChat",
    "jp.naver.line.mac",
    "com.viber.osx",
];

const WORK_CHAT: &[&str] = &[
    "com.tinyspeck.slackmacgap",
    "com.microsoft.teams",
    "com.microsoft.teams2",
    "us.zoom.xos",
    "com.mattermost.desktop",
    "im.riot.app",
    "Cisco-Systems.Spark",
    "com.electron.lark",
    "com.bytedance.macos.feishu",
];

const EMAIL: &[&str] = &[
    "com.apple.mail",
    "com.microsoft.Outlook",
    "com.readdle.smartemail-Mac",
    "com.superhuman.electron",
    "com.mimestream.Mimestream",
    "org.mozilla.thunderbird",
    "com.freron.MailMate",
    "it.bloop.airmail2",
    "ch.protonmail.desktop",
];

const BROWSERS: &[&str] = &[
    "com.apple.Safari",
    "com.apple.SafariTechnologyPreview",
    "com.google.Chrome",
    "org.chromium.Chromium",
    "org.mozilla.firefox",
    "company.thebrowser.Browser",
    "company.thebrowser.dia",
    "com.brave.Browser",
    "com.microsoft.edgemac",
    "com.vivaldi.Vivaldi",
    "com.operasoftware.Opera",
    "app.zen-browser.zen",
    "com.kagi.kagimacOS",
    "com.duckduckgo.macos.browser",
];

/// Web apps recognised in a browser's window title, as whole words.
const WEB_APPS: &[(&str, AppCategory)] = &[
    ("gmail", AppCategory::Email),
    ("outlook", AppCategory::Email),
    ("proton mail", AppCategory::Email),
    ("fastmail", AppCategory::Email),
    ("yahoo mail", AppCategory::Email),
    ("icloud mail", AppCategory::Email),
    ("whatsapp", AppCategory::Personal),
    ("telegram", AppCategory::Personal),
    ("messenger", AppCategory::Personal),
    ("discord", AppCategory::Personal),
    ("slack", AppCategory::Work),
    ("microsoft teams", AppCategory::Work),
    ("google chat", AppCategory::Work),
];

/// The category of the app with `bundle_id`. Bundle ids compare without case,
/// as macOS treats them.
pub fn category_for(bundle_id: &str, window_title: Option<&str>) -> AppCategory {
    let listed = |list: &[&str]| list.iter().any(|id| id.eq_ignore_ascii_case(bundle_id));
    if listed(PERSONAL_CHAT) {
        AppCategory::Personal
    } else if listed(WORK_CHAT) {
        AppCategory::Work
    } else if listed(EMAIL) {
        AppCategory::Email
    } else if listed(BROWSERS) {
        window_title
            .and_then(web_app_category)
            .unwrap_or(AppCategory::Other)
    } else {
        AppCategory::Other
    }
}

fn web_app_category(title: &str) -> Option<AppCategory> {
    let title = title.to_lowercase();
    WEB_APPS
        .iter()
        .find(|(name, _)| contains_words(&title, name))
        .map(|(_, category)| *category)
}

/// Whether `needle` appears in `haystack` bounded by non-letters, so "slack"
/// does not match "slacking".
fn contains_words(haystack: &str, needle: &str) -> bool {
    haystack.match_indices(needle).any(|(start, matched)| {
        let before = haystack[..start].chars().next_back();
        let after = haystack[start + matched.len()..].chars().next();
        !before.is_some_and(char::is_alphanumeric) && !after.is_some_and(char::is_alphanumeric)
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn native_apps_map_to_their_category() {
        assert_eq!(
            category_for("com.apple.MobileSMS", None),
            AppCategory::Personal
        );
        assert_eq!(
            category_for("net.whatsapp.WhatsApp", None),
            AppCategory::Personal
        );
        assert_eq!(
            category_for("com.tinyspeck.slackmacgap", None),
            AppCategory::Work
        );
        assert_eq!(
            category_for("com.microsoft.teams2", None),
            AppCategory::Work
        );
        assert_eq!(category_for("com.apple.mail", None), AppCategory::Email);
        assert_eq!(
            category_for("com.microsoft.Outlook", None),
            AppCategory::Email
        );
    }

    #[test]
    fn unknown_apps_are_other() {
        assert_eq!(category_for("com.apple.Terminal", None), AppCategory::Other);
        assert_eq!(
            category_for("com.microsoft.VSCode", Some("Gmail.tsx")),
            AppCategory::Other
        );
        assert_eq!(category_for("", None), AppCategory::Other);
    }

    #[test]
    fn bundle_ids_compare_without_case() {
        assert_eq!(category_for("COM.APPLE.MAIL", None), AppCategory::Email);
    }

    #[test]
    fn a_browser_takes_the_category_of_the_web_app_in_its_title() {
        let chrome = "com.google.Chrome";
        assert_eq!(
            category_for(chrome, Some("Inbox (3) - someone@example.com - Gmail")),
            AppCategory::Email
        );
        assert_eq!(
            category_for(chrome, Some("(2) WhatsApp")),
            AppCategory::Personal
        );
        assert_eq!(
            category_for("com.apple.Safari", Some("general (Channel) - Acme - Slack")),
            AppCategory::Work
        );
        assert_eq!(
            category_for(chrome, Some("Rust documentation")),
            AppCategory::Other
        );
        assert_eq!(category_for(chrome, None), AppCategory::Other);
    }

    #[test]
    fn a_web_app_name_must_be_a_whole_word() {
        let chrome = "com.google.Chrome";
        assert_eq!(
            category_for(chrome, Some("Stop slacking off")),
            AppCategory::Other
        );
        assert_eq!(
            category_for(chrome, Some("Telegramas antiguos")),
            AppCategory::Other
        );
    }

    #[test]
    fn default_tones_follow_the_category() {
        let tones = CleanupTones::default();
        assert_eq!(
            tones.for_category(AppCategory::Personal),
            CleanupTone::Casual
        );
        assert_eq!(tones.for_category(AppCategory::Work), CleanupTone::Casual);
        assert_eq!(tones.for_category(AppCategory::Email), CleanupTone::Formal);
        assert_eq!(tones.for_category(AppCategory::Other), CleanupTone::None);
    }
}
