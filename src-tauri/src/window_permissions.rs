//! Checks on `capabilities/*.json`: what the windows may ask of the app.
//!
//! The content policy keeps a foreign script from running in a window. These
//! permissions bound what one could do if it ran anyway: a window that can
//! open any link can send data out in the address, and one that can read
//! files can read the dictations.

use serde_json::Value;

fn capabilities() -> Vec<(String, Value)> {
    let dir = concat!(env!("CARGO_MANIFEST_DIR"), "/capabilities");
    let mut found = Vec::new();
    for entry in std::fs::read_dir(dir).expect("read capabilities") {
        let path = entry.expect("read entry").path();
        let text = std::fs::read_to_string(&path).expect("read capability");
        let name = path.file_name().unwrap().to_string_lossy().into_owned();
        found.push((name, serde_json::from_str(&text).expect("parse capability")));
    }
    assert!(!found.is_empty(), "no capability file in {dir}");
    found
}

/// The identifier of a permission, whether it is a bare name or has a scope.
fn identifier(permission: &Value) -> &str {
    permission
        .as_str()
        .or_else(|| permission["identifier"].as_str())
        .expect("a permission has an identifier")
}

#[test]
fn no_window_reaches_a_plugin_the_interface_does_not_use() {
    // Rust uses these plugins; the interface never calls them.
    let unused = [
        "fs:",
        "store:",
        "global-shortcut:",
        "autostart:",
        "clipboard-manager:",
    ];
    for (file, capability) in capabilities() {
        for permission in capability["permissions"].as_array().expect("permissions") {
            let id = identifier(permission);
            assert!(
                !unused.iter().any(|plugin| id.starts_with(plugin)),
                "{file} grants {id}"
            );
        }
    }
}

#[test]
fn a_window_opens_only_the_links_the_app_shows() {
    let mut patterns = Vec::new();
    for (file, capability) in capabilities() {
        for permission in capability["permissions"].as_array().expect("permissions") {
            let id = identifier(permission);
            if !id.starts_with("opener:") {
                continue;
            }
            // `opener:default` allows every http(s) address.
            assert_eq!(id, "opener:allow-open-url", "{file} grants {id}");
            for entry in permission["allow"].as_array().expect("allowed links") {
                let url = entry["url"].as_str().expect("an allowed link is a url");
                // The plugin compares addresses the same way.
                patterns.push(glob::Pattern::new(url).expect("valid pattern"));
            }
        }
    }
    let opens = |url: &str| patterns.iter().any(|pattern| pattern.matches(url));

    // Settings > About, and links in release notes.
    assert!(opens("https://github.com/realed11/cotorra"));
    assert!(opens("https://github.com/realed11/cotorra#models"));
    assert!(opens("https://github.com/realed11/cotorra/issues/new"));
    assert!(opens("https://github.com/realed11/cotorra/releases"));
    assert!(opens("https://github.com/cjpais/Handy"));

    assert!(!opens("https://example.com/?q=dictated+text"));
    assert!(!opens("https://github.com/someone/else"));
    assert!(!opens("https://github.com/realed11/cotorra-other"));
    assert!(!opens("https://github.com.example.com/realed11/cotorra"));
    assert!(!opens("http://github.com/realed11/cotorra"));
    assert!(!opens("mailto:someone@example.com"));
}
