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

/// Terminals and code editors. Corrections there are code, not words worth
/// learning, so the auto-dictionary never follows a paste into them.
const CODE_APPS: &[&str] = &[
    "com.apple.Terminal",
    "com.googlecode.iterm2",
    "dev.warp.Warp-Stable",
    "com.mitchellh.ghostty",
    "net.kovidgoyal.kitty",
    "org.alacritty",
    "io.alacritty",
    "com.github.wez.wezterm",
    "co.zeit.hyper",
    "dev.commandline.waveterm",
    "org.tabby",
    "com.microsoft.VSCode",
    "com.microsoft.VSCodeInsiders",
    "com.vscodium",
    "com.todesktop.230313mzl4w4u92",
    "com.exafunction.windsurf",
    "dev.zed.Zed",
    "dev.zed.Zed-Preview",
    "com.sublimetext.3",
    "com.sublimetext.4",
    "com.apple.dt.Xcode",
    "com.panic.Nova",
    "com.barebones.bbedit",
    "com.google.android.studio",
    "org.vim.MacVim",
    "com.neovide.neovide",
];

/// Bundle id prefixes of whole families of code editors.
const CODE_APP_PREFIXES: &[&str] = &["com.jetbrains."];

/// Apps whose Accessibility focus can't be trusted to say whether a text
/// field has the cursor: Electron and Chromium apps, GPU-drawn terminals and
/// editors, and the ones Willow keeps on its own bypass list. A paste into
/// them always goes ahead.
const UNRELIABLE_FOCUS: &[&str] = &[
    "com.apple.iWork.Pages",
    "com.apple.iWork.Numbers",
    "com.apple.iWork.Keynote",
    "com.microsoft.teams",
    "com.microsoft.teams2",
    "com.microsoft.onenote.mac",
    "com.citrix.receiver.nomas",
    "com.tinyspeck.slackmacgap",
    "com.hnc.Discord",
    "notion.id",
    "md.obsidian",
    "com.figma.Desktop",
    "com.linear",
    "com.spotify.client",
    "ru.keepcoder.Telegram",
    "org.telegram.desktop",
    "org.whispersystems.signal-desktop",
    "com.superhuman.electron",
    "com.electron.lark",
    "com.mattermost.desktop",
];

fn listed_in(list: &[&str], bundle_id: &str) -> bool {
    list.iter().any(|id| id.eq_ignore_ascii_case(bundle_id))
}

/// Whether the app is a terminal or a code editor.
pub fn is_code_app(bundle_id: &str) -> bool {
    listed_in(CODE_APPS, bundle_id)
        || CODE_APP_PREFIXES
            .iter()
            .any(|prefix| bundle_id.starts_with(prefix))
}

/// Whether the app's Accessibility focus is too unreliable to decide that
/// nothing can take a paste: the apps above, every browser and every code
/// app.
pub fn has_unreliable_focus(bundle_id: &str) -> bool {
    listed_in(UNRELIABLE_FOCUS, bundle_id)
        || listed_in(BROWSERS, bundle_id)
        || is_code_app(bundle_id)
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
    fn terminals_and_editors_are_code_apps() {
        assert!(is_code_app("com.apple.Terminal"));
        assert!(is_code_app("com.microsoft.VSCode"));
        assert!(is_code_app("com.jetbrains.rustrover"));
        assert!(!is_code_app("com.apple.TextEdit"));
        assert!(!is_code_app("com.apple.mail"));
    }

    #[test]
    fn electron_apps_browsers_and_editors_bypass_the_focus_check() {
        assert!(has_unreliable_focus("com.tinyspeck.slackmacgap"));
        assert!(has_unreliable_focus("company.thebrowser.Browser"));
        assert!(has_unreliable_focus("dev.zed.Zed"));
        assert!(has_unreliable_focus("com.microsoft.teams2"));
        assert!(!has_unreliable_focus("com.apple.TextEdit"));
        assert!(!has_unreliable_focus("com.apple.finder"));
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
