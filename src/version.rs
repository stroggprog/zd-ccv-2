//! Single source of truth for the application version (PLAN.md, Versioning).

/// The application version: `major.minor.build`.
///
/// - `major` and `minor` change only when the user instructs it.
/// - `build` increments by one every time the project is built, as part
///   of the same commit, so HEAD always matches the shipped binary's
///   version.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Version {
    pub major: u32,
    pub minor: u32,
    pub build: u32,
}

impl Version {
    pub const CURRENT: Version = Version {
        major: 2,
        minor: 0,
        build: 25,
    };

    pub fn as_string(self) -> String {
        format!("{}.{}.{}", self.major, self.minor, self.build)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn cargo_manifest_version_stays_in_sync() {
        let manifest = include_str!("../Cargo.toml");
        let version = manifest_package_version(manifest)
            .expect("Cargo.toml must declare a version in [package]");
        assert_eq!(version, Version::CURRENT.as_string());
    }

    /// Reads the `[package]` `version` key. Other sections (e.g.
    /// dependencies) may have their own `version` keys; only the
    /// `[package]` section counts.
    fn manifest_package_version(manifest: &str) -> Option<String> {
        let mut in_package = false;
        for line in manifest.lines() {
            let line = line.trim();
            if line.starts_with('[') {
                in_package = line == "[package]";
                continue;
            }
            if in_package {
                if let Some(rest) = line.strip_prefix("version") {
                    let rest = rest.trim_start();
                    if let Some(rest) = rest.strip_prefix('=') {
                        let value = rest.trim().trim_matches('"');
                        return Some(value.to_string());
                    }
                }
            }
        }
        None
    }
}
