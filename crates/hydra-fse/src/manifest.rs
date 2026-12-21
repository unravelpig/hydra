//! The package's files: the manifest (a template filled in without an XML
//! parser), the logos and the capability descriptor.

use std::path::Path;

/// The package's name. Its family name (`<name>_<publisher hash>`) comes
/// from Windows once registered.
pub const PACKAGE_NAME: &str = "HydraLauncher.GamingHome";
/// Any publisher does for a development registration; it only has to stay
/// the same, since the family name is derived from it.
pub const PUBLISHER: &str = "CN=HydraLauncher";
pub const APPLICATION_ID: &str = "App";
pub const MANIFEST_FILE: &str = "AppxManifest.xml";
const CAPABILITY_FILE: &str = "CustomCapability.SCCD";
/// The logos' folder inside the package root. Not `Assets`: the root may
/// be Hydra's install folder.
const ASSETS_DIR: &str = "FseHome";

const TEMPLATE: &str = include_str!("../assets/AppxManifest.xml");
const CAPABILITY: &[u8] = include_bytes!("../assets/CustomCapability.SCCD");
const LOGOS: [(&str, &[u8]); 3] = [
    ("StoreLogo.png", include_bytes!("../assets/StoreLogo.png")),
    (
        "Square150x150Logo.png",
        include_bytes!("../assets/Square150x150Logo.png"),
    ),
    (
        "Square44x44Logo.png",
        include_bytes!("../assets/Square44x44Logo.png"),
    ),
];

fn escape_xml(value: &str) -> String {
    let mut escaped = String::with_capacity(value.len());
    for character in value.chars() {
        match character {
            '&' => escaped.push_str("&amp;"),
            '<' => escaped.push_str("&lt;"),
            '>' => escaped.push_str("&gt;"),
            '"' => escaped.push_str("&quot;"),
            '\'' => escaped.push_str("&apos;"),
            other => escaped.push(other),
        }
    }
    escaped
}

/// The manifest for an executable named `executable` (relative to the
/// external location) started with `parameters`.
pub fn manifest(executable: &str, parameters: &str) -> String {
    // the executable last: it is the only value that is not a constant
    TEMPLATE
        .replace("%PACKAGE_NAME%", PACKAGE_NAME)
        .replace("%PUBLISHER%", PUBLISHER)
        .replace("%APPLICATION_ID%", APPLICATION_ID)
        .replace("%ASSETS%", ASSETS_DIR)
        .replace("%PARAMETERS%", &escape_xml(parameters))
        .replace("%EXECUTABLE%", &escape_xml(executable))
}

/// Writes the package's files under `root`; the manifest's path.
pub fn write(
    root: &Path,
    executable: &str,
    parameters: &str,
) -> std::io::Result<std::path::PathBuf> {
    let assets = root.join(ASSETS_DIR);
    std::fs::create_dir_all(&assets)?;
    for (name, bytes) in LOGOS {
        std::fs::write(assets.join(name), bytes)?;
    }
    std::fs::write(root.join(CAPABILITY_FILE), CAPABILITY)?;
    let path = root.join(MANIFEST_FILE);
    std::fs::write(&path, manifest(executable, parameters))?;
    Ok(path)
}

/// Removes what [`write`] wrote (best effort: Windows may still hold them).
pub fn remove(root: &Path) {
    let _ = std::fs::remove_file(root.join(MANIFEST_FILE));
    let _ = std::fs::remove_file(root.join(CAPABILITY_FILE));
    let _ = std::fs::remove_dir_all(root.join(ASSETS_DIR));
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn fills_every_placeholder() {
        let text = manifest("Hydra Neo.exe", "--big-picture");
        assert!(!text.contains('%'), "{text}");
        assert!(text.contains(r#"Executable="Hydra Neo.exe""#));
        assert!(text.contains(r#"uap10:Parameters="--big-picture""#));
        assert!(text.contains(r#"Name="windows.gamingApp""#));
    }

    #[test]
    fn escapes_the_executable_name() {
        let text = manifest("A&B \"x\".exe", "");
        assert!(text.contains(r#"Executable="A&amp;B &quot;x&quot;.exe""#));
    }
}
