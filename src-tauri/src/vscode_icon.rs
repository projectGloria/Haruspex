use std::fs;
use std::path::{Path, PathBuf};

use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use pe_core::pe::rebuilder::atomic_write_file;
use serde::Deserialize;

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct Product {
    application_name: String,
    commit: Option<String>,
}

/// Recognize both the older flat app layout and the current versioned one.
pub fn find_vscode_icon(exe: &Path) -> Option<PathBuf> {
    let filename = exe.file_name()?.to_str()?;
    let application_name = match filename.to_ascii_lowercase().as_str() {
        "code.exe" => "code",
        "code - insiders.exe" => "code-insiders",
        _ => return None,
    };
    let directory = exe.parent()?;
    let flat = directory.join("resources/app");
    if let Some(icon) = product_icon(&flat, application_name, None) {
        return Some(icon);
    }

    let mut candidates = fs::read_dir(directory)
        .ok()?
        .filter_map(Result::ok)
        .filter_map(|entry| {
            let version = entry.file_name();
            let version = version.to_str()?;
            if !(7..=40).contains(&version.len()) || !version.bytes().all(|c| c.is_ascii_hexdigit()) {
                return None;
            }
            product_icon(&entry.path().join("resources/app"), application_name, Some(version))
        });
    let icon = candidates.next()?;
    // Avoid guessing when there are several installed versions beside the launcher.
    candidates.next().is_none().then_some(icon)
}

fn product_icon(app: &Path, application_name: &str, version: Option<&str>) -> Option<PathBuf> {
    let product: Product = serde_json::from_slice(&fs::read(app.join("product.json")).ok()?).ok()?;
    if product.application_name != application_name
        || version.is_some_and(|version| {
            !product.commit.as_deref().is_some_and(|commit| commit.starts_with(version))
        })
    {
        return None;
    }
    let icon = app.join("out/media/code-icon.svg");
    icon.is_file().then_some(icon)
}

pub fn apply_vscode_icon(path: &Path, png: &[u8]) -> pe_core::Result<()> {
    let create_backup = !path.with_extension("svg.bak").exists();
    atomic_write_file(path, &wrap_png_in_svg(png), create_backup)
}

pub fn wrap_png_in_svg(png: &[u8]) -> Vec<u8> {
    let image = STANDARD.encode(png);
    format!(
        r#"<svg xmlns="http://www.w3.org/2000/svg" width="64" height="64" viewBox="0 0 64 64"><image href="data:image/png;base64,{image}" width="64" height="64" preserveAspectRatio="xMidYMid meet"/></svg>"#
    ).into_bytes()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn updates_versioned_vscode_icon_and_preserves_original_backup() {
        let temp = tempfile::tempdir().unwrap();
        let exe = temp.path().join("Code.exe");
        let app = temp.path().join("0123456789/resources/app");
        let media = app.join("out/media");
        fs::create_dir_all(&media).unwrap();
        fs::write(
            app.join("product.json"),
            br#"{"applicationName":"code","commit":"0123456789abcdef"}"#,
        )
        .unwrap();
        let icon = media.join("code-icon.svg");
        fs::write(&icon, b"<svg/>").unwrap();
        assert_eq!(find_vscode_icon(&exe), Some(icon.clone()));
        assert!(find_vscode_icon(&exe.with_file_name("other.exe")).is_none());

        let png = include_bytes!("../icons/32x32.png");
        apply_vscode_icon(&icon, png).unwrap();
        let svg = fs::read_to_string(&icon).unwrap();
        assert!(svg.contains(&format!("data:image/png;base64,{}", STANDARD.encode(png))));
        apply_vscode_icon(&icon, png).unwrap();
        assert_eq!(fs::read(icon.with_extension("svg.bak")).unwrap(), b"<svg/>");
    }
}
