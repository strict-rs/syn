use crate::workspace_path;
use anyhow::{Context as _, Result};
use semver::Version;
use std::fs;
use toml::Table;

pub fn get() -> Result<Version> {
    let syn_cargo_toml = workspace_path::get("Cargo.toml");
    let content = fs::read_to_string(syn_cargo_toml)?;
    package_version(&toml::from_str(&content)?)
}

fn package_version(manifest: &Table) -> Result<Version> {
    let declared = manifest
        .get("package")
        .context("[package] not found in Cargo.toml")?
        .get("version")
        .context("package version not found in Cargo.toml")?;
    let version = if declared.get("workspace").and_then(toml::Value::as_bool) == Some(true) {
        manifest
            .get("workspace")
            .and_then(|workspace| workspace.get("package"))
            .and_then(|package| package.get("version"))
            .context("inherited workspace.package.version not found in Cargo.toml")?
    } else {
        declared
    };
    version
        .as_str()
        .context("expected a version string or version.workspace = true")?
        .parse()
        .context("failed to parse package version")
}

#[cfg(test)]
mod tests {
    use super::package_version;
    use anyhow::{Result, ensure};
    use semver::Version;

    #[test]
    fn uses_the_workspace_version_only_when_inherited() -> Result<()> {
        let direct =
            toml::from_str("package.version = '1.2.3'\nworkspace.package.version = '4.5.6'")?;
        let inherited = toml::from_str(
            "package.version = { workspace = true }\nworkspace.package.version = '4.5.6'",
        )?;
        ensure!(package_version(&direct)? == Version::new(1, 2, 3));
        ensure!(package_version(&inherited)? == Version::new(4, 5, 6));
        Ok(())
    }

    #[test]
    fn rejects_missing_or_invalid_version_declarations() -> Result<()> {
        for input in [
            "package.version.workspace = true",
            "package.version.workspace = false\nworkspace.package.version = '1.2.3'",
            "package.version.workspace = true\nworkspace.package.version = 'invalid'",
            "workspace.package.version = '1.2.3'",
        ] {
            let manifest = toml::from_str(input)?;
            ensure!(package_version(&manifest).is_err(), "{input}");
        }
        Ok(())
    }
}
