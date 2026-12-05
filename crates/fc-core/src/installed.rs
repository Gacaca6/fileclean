//! Which applications are installed (from the Windows "Uninstall" registry keys),
//! and fuzzy matching of installer names against them.

/// One installed application.
#[derive(Debug, Clone)]
pub struct InstalledApp {
    pub name: String,
    pub version: Option<String>,
    tokens: Vec<String>,
}

/// The set of installed applications, loaded once per scan.
#[derive(Debug, Clone, Default)]
pub struct InstalledApps {
    apps: Vec<InstalledApp>,
}

const STOP_TOKENS: &[&str] = &[
    "setup",
    "install",
    "installer",
    "x64",
    "x86",
    "win64",
    "win32",
    "win",
    "windows",
    "amd64",
    "arm64",
    "user",
    "system",
    "full",
    "offline",
    "online",
    "web",
    "bootstrapper",
    "latest",
    "release",
    "stable",
    "msi",
    "exe",
    "the",
    "for",
    "and",
    "edition",
    "64bit",
    "32bit",
    "bit",
];

/// Split a product or file name into comparable tokens.
/// `"VSCodeUserSetup-x64-1.95.3"` → `["vs", "code"]`.
pub fn normalize_tokens(s: &str) -> Vec<String> {
    // Break CamelCase: "VSCodeUser" → "VS Code User".
    let chars: Vec<char> = s.chars().collect();
    let mut spaced = String::with_capacity(s.len() + 8);
    for (i, &ch) in chars.iter().enumerate() {
        if i > 0 && ch.is_uppercase() {
            let prev = chars[i - 1];
            let next_lower = chars.get(i + 1).is_some_and(|c| c.is_lowercase());
            if prev.is_lowercase() || prev.is_ascii_digit() || (prev.is_uppercase() && next_lower) {
                spaced.push(' ');
            }
        }
        spaced.push(ch);
    }
    spaced
        .to_lowercase()
        .split(|c: char| !c.is_alphanumeric())
        .filter(|t| t.len() > 1)
        .filter(|t| !t.chars().all(|c| c.is_ascii_digit()))
        .filter(|t| !(t.starts_with('v') && t[1..].chars().all(|c| c.is_ascii_digit())))
        .filter(|t| !STOP_TOKENS.contains(t))
        .map(str::to_string)
        .collect()
}

impl InstalledApps {
    pub fn from_list(list: Vec<(String, Option<String>)>) -> Self {
        let apps = list
            .into_iter()
            .map(|(name, version)| InstalledApp {
                tokens: normalize_tokens(&name),
                name,
                version,
            })
            .filter(|a| !a.tokens.is_empty())
            .collect();
        Self { apps }
    }

    /// Reads the registry on Windows; empty elsewhere.
    pub fn load_system() -> Self {
        Self::from_list(crate::sys::installed_programs())
    }

    pub fn len(&self) -> usize {
        self.apps.len()
    }

    pub fn is_empty(&self) -> bool {
        self.apps.is_empty()
    }

    /// Best installed app whose name contains every token of `query`.
    pub fn find(&self, query: &str) -> Option<&InstalledApp> {
        let q = normalize_tokens(query);
        if q.is_empty() {
            return None;
        }
        // A lone short token ("go", "qt") matches too much, so it only
        // counts when an installed app has exactly that name ("Git").
        if q.len() == 1 && q[0].len() < 4 {
            return self.apps.iter().find(|app| app.tokens == q);
        }
        self.apps
            .iter()
            .filter(|app| q.iter().all(|t| app.tokens.contains(t)))
            .min_by_key(|app| app.tokens.len())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn apps() -> InstalledApps {
        InstalledApps::from_list(vec![
            (
                "Microsoft Visual Studio Code (User)".into(),
                Some("1.95.3".into()),
            ),
            ("Google Chrome".into(), Some("131.0".into())),
            ("Node.js".into(), Some("20.10.0".into())),
            ("Git".into(), Some("2.47".into())),
        ])
    }

    #[test]
    fn tokens() {
        assert_eq!(
            normalize_tokens("VSCodeUserSetup-x64-1.95.3"),
            vec!["vs", "code"]
        );
        assert_eq!(normalize_tokens("node-v20.10.0-x64"), vec!["node"]);
        assert_eq!(normalize_tokens("ChromeSetup"), vec!["chrome"]);
    }

    #[test]
    fn matches_product_names() {
        let a = apps();
        assert_eq!(
            a.find("Google Chrome").map(|x| x.name.as_str()),
            Some("Google Chrome")
        );
        assert_eq!(
            a.find("ChromeSetup.exe").map(|x| x.name.as_str()),
            Some("Google Chrome")
        );
        assert_eq!(
            a.find("node-v20.10.0-x64.msi").map(|x| x.name.as_str()),
            Some("Node.js")
        );
        assert_eq!(
            a.find("Microsoft Visual Studio Code")
                .map(|x| x.name.as_str()),
            Some("Microsoft Visual Studio Code (User)")
        );
    }

    #[test]
    fn does_not_overmatch() {
        let a = apps();
        assert!(a.find("GoogleDriveSetup.exe").is_none());
        assert!(
            a.find("Go").is_none(),
            "short single tokens only match an app with exactly that name"
        );
        assert_eq!(
            a.find("Git-2.47.0-64-bit.exe").map(|x| x.name.as_str()),
            Some("Git"),
            "an exact one-word name still matches"
        );
        assert!(a.find("setup.exe").is_none());
    }
}
