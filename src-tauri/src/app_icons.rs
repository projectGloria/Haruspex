use std::collections::BTreeSet;
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::sync::Arc;

use dom_query::Document;
use pe_core::codecs::icon::PNG_MAGIC;
use pe_core::pe::rebuilder::atomic_write_file;
use serde::Deserialize;

use crate::vscode_icon::{find_vscode_icon, wrap_png_in_svg};

const MAX_ICON_BYTES: usize = 8 * 1024 * 1024;

#[derive(Clone, PartialEq, Eq)]
pub struct AppIconEdit {
    pub relative_path: PathBuf,
    original: Arc<[u8]>,
    replacement: Arc<[u8]>,
}

#[derive(Deserialize)]
struct WebManifest {
    icons: Vec<WebManifestIcon>,
}

#[derive(Deserialize)]
struct WebManifestIcon {
    src: String,
}

pub fn find_app_icons(exe: &Path) -> BTreeSet<PathBuf> {
    let Some(root) = exe.parent().and_then(|path| path.canonicalize().ok()) else {
        return BTreeSet::new();
    };
    let mut icons = BTreeSet::new();
    if let Some(path) = find_vscode_icon(exe) {
        add_candidate(&root, &path, &mut icons);
    }

    for folder in [
        "resources/app",
        "resources/app.asar.unpacked",
        "wwwroot",
        "www",
        "app",
        "",
    ] {
        let bundle = root.join(folder);
        if folder.is_empty() && !bundle.join("package.json").is_file() {
            continue;
        }
        let Some(bundle) = canonical_inside(&root, &bundle) else {
            continue;
        };
        for page in [
            "index.html",
            "dist/index.html",
            "out/index.html",
            "renderer/index.html",
        ] {
            let Some(entry) = canonical_inside(&bundle, &bundle.join(page)) else {
                continue;
            };
            find_page_icons(&root, &entry, &bundle, &mut icons);
        }
    }
    icons
}

fn find_page_icons(root: &Path, entry: &Path, bundle: &Path, icons: &mut BTreeSet<PathBuf>) {
    let Ok(html) = read_bounded(entry, 2 * 1024 * 1024) else {
        return;
    };
    let document = Document::from(String::from_utf8_lossy(&html).as_ref());
    let Some(entry_dir) = entry.parent() else {
        return;
    };
    let base = match document.select("base[href]").attr("href") {
        Some(href) => {
            match local_reference(bundle, entry_dir, href.as_ref()).filter(|path| path.is_dir()) {
                Some(base) => base,
                None => return,
            }
        }
        None => entry_dir.to_path_buf(),
    };
    for link in document.select("link[rel][href]").iter() {
        let (Some(rel), Some(href)) = (link.attr("rel"), link.attr("href")) else {
            continue;
        };
        let Some(path) = local_reference(bundle, &base, href.as_ref()) else {
            continue;
        };
        let rel = rel.trim().to_ascii_lowercase();
        if rel
            .split_ascii_whitespace()
            .any(|kind| kind == "icon" || kind == "apple-touch-icon")
        {
            add_candidate(root, &path, icons);
        } else if rel == "manifest" {
            if let (Some(directory), Ok(data)) = (path.parent(), read_bounded(&path, 1024 * 1024)) {
                if let Ok(manifest) = serde_json::from_slice::<WebManifest>(&data) {
                    for icon in manifest.icons {
                        if let Some(path) = local_reference(bundle, directory, &icon.src) {
                            add_candidate(root, &path, icons);
                        }
                    }
                }
            }
        }
    }

    let markers = [
        "app-icon",
        "app-logo",
        "titlebar-icon",
        "window-appicon",
        "window-icon",
    ];
    for image in document.select("img[src]").iter() {
        let has_marker = ["id", "class"].iter().any(|attr| {
            image.attr(attr).is_some_and(|value| {
                value
                    .split_ascii_whitespace()
                    .any(|marker| markers.contains(&marker))
            })
        });
        if has_marker && image.attr("srcset").is_none() && !image.parent().is("picture") {
            if let Some(path) = image
                .attr("src")
                .and_then(|src| local_reference(bundle, &base, src.as_ref()))
            {
                add_candidate(root, &path, icons);
            }
        }
    }
}

fn local_reference(bundle: &Path, base: &Path, url: &str) -> Option<PathBuf> {
    let path = url.trim().split(['?', '#']).next()?;
    if path.is_empty() || path.starts_with("//") || path.contains([':', '\\', '%']) {
        return None;
    }
    let candidate = match path.strip_prefix('/') {
        Some(path) => bundle.join(path),
        None => base.join(path),
    };
    canonical_inside(bundle, &candidate)
}

fn canonical_inside(root: &Path, path: &Path) -> Option<PathBuf> {
    let path = path.canonicalize().ok()?;
    path.starts_with(root).then_some(path)
}

fn add_candidate(root: &Path, path: &Path, icons: &mut BTreeSet<PathBuf>) {
    if let Some(path) = canonical_inside(root, path) {
        if path.is_file() && matches!(extension(&path).as_deref(), Some("ico" | "png" | "svg")) {
            if let Ok(relative) = path.strip_prefix(root) {
                icons.insert(relative.to_path_buf());
            }
        }
    }
}

pub fn stage_app_icons(
    exe: &Path,
    selected: &[PathBuf],
    png: &[u8],
    ico: &[u8],
) -> Result<Vec<AppIconEdit>, String> {
    let found = find_app_icons(exe);
    let root = exe
        .parent()
        .ok_or("The EXE has no parent directory")?
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let png: Arc<[u8]> = png.into();
    let ico: Arc<[u8]> = ico.into();
    let svg: Arc<[u8]> = wrap_png_in_svg(&png).into();
    let mut edits = Vec::new();
    for relative in selected.iter().collect::<BTreeSet<_>>() {
        let path = root.join(relative);
        if !found.contains(relative)
            || canonical_inside(&root, &path).as_deref() != Some(path.as_path())
        {
            return Err(format!(
                "App icon detection changed. Review {} again.",
                relative.display()
            ));
        }
        let original = read_bounded(&path, MAX_ICON_BYTES)
            .map_err(|e| format!("Could not read {}. {e}", relative.display()))?;
        let replacement = match extension(relative).as_deref() {
            Some("png") if original.starts_with(&PNG_MAGIC) => Arc::clone(&png),
            Some("ico") if original.starts_with(&[0, 0, 1, 0]) => Arc::clone(&ico),
            Some("svg") if original.windows(4).any(|bytes| bytes == b"<svg") => Arc::clone(&svg),
            _ => return Err(format!("Unsupported icon data in {}.", relative.display())),
        };
        if original.as_slice() != replacement.as_ref() {
            edits.push(AppIconEdit {
                relative_path: relative.clone(),
                original: original.into(),
                replacement,
            });
        }
    }
    Ok(edits)
}

/// Apply the companion files before committing the EXE, rolling them back
/// if any write fails. Reject assets that changed since they were staged.
pub fn save_with_app_icons(
    exe: &Path,
    edits: &[AppIconEdit],
    create_backup: bool,
    save_exe: impl FnOnce() -> Result<(), String>,
) -> Result<(), String> {
    if edits.is_empty() {
        return save_exe();
    }
    let root = exe
        .parent()
        .ok_or("The EXE has no parent directory")?
        .canonicalize()
        .map_err(|e| e.to_string())?;
    let found = find_app_icons(exe);
    let mut files = Vec::new();
    for edit in edits {
        let path = root.join(&edit.relative_path);
        if !found.contains(&edit.relative_path)
            || canonical_inside(&root, &path).as_deref() != Some(path.as_path())
            || read_bounded(&path, MAX_ICON_BYTES).as_deref().ok() != Some(edit.original.as_ref())
        {
            return Err(format!(
                "{} changed on disk. Stage the icon replacement again.",
                edit.relative_path.display()
            ));
        }
        files.push((path, edit));
    }

    let mut written = 0;
    let result = (|| {
        for (path, edit) in &files {
            let backup =
                path.with_extension(format!("{}.bak", extension(path).unwrap_or_default()));
            atomic_write_file(path, &edit.replacement, create_backup && !backup.exists())
                .map_err(|e| format!("Could not save {}. {e}", edit.relative_path.display()))?;
            written += 1;
        }
        save_exe()
    })();
    if let Err(mut error) = result {
        for (path, edit) in files[..written].iter().rev() {
            if fs::read(path).as_deref().ok() != Some(edit.replacement.as_ref()) {
                error.push_str(&format!(
                    " {} was edited again during save and could not be restored.",
                    edit.relative_path.display()
                ));
            } else if let Err(rollback) = atomic_write_file(path, &edit.original, false) {
                error.push_str(&format!(
                    " Could not restore {}. {rollback}",
                    edit.relative_path.display()
                ));
            }
        }
        return Err(error);
    }
    Ok(())
}

fn extension(path: &Path) -> Option<String> {
    Some(path.extension()?.to_str()?.to_ascii_lowercase())
}

fn read_bounded(path: &Path, limit: usize) -> std::io::Result<Vec<u8>> {
    let mut bytes = Vec::new();
    fs::File::open(path)?
        .take(limit as u64 + 1)
        .read_to_end(&mut bytes)?;
    if bytes.len() > limit {
        return Err(std::io::Error::new(
            std::io::ErrorKind::InvalidData,
            "File exceeds the icon scan size limit",
        ));
    }
    Ok(bytes)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_linked_icons_and_rolls_back_a_failed_exe_save() {
        let temp = tempfile::tempdir().unwrap();
        let install = temp.path().join("install");
        let bundle = install.join("resources/app");
        let assets = bundle.join("assets");
        fs::create_dir_all(&assets).unwrap();
        let exe = install.join("Example.exe");
        fs::write(&exe, b"example").unwrap();
        fs::write(
            bundle.join("index.html"),
            r#"<base href="/"><link href="assets/favicon.ico" rel="shortcut icon">
               <link rel="manifest" href="manifest.json">
               <link rel="icon" href="../../outside.png">
               <link rel="icon" href="https://example.com/logo.png">
               <img class="titlebar-icon" src="assets/title.svg?version=2">
               <img src="assets/banner.png">"#,
        )
        .unwrap();
        fs::write(
            bundle.join("manifest.json"),
            br#"{"icons":[{"src":"/assets/app.png"},{"src":"assets/title.svg"}]}"#,
        )
        .unwrap();
        let png = include_bytes!("../icons/32x32.png");
        let original_png = include_bytes!("../icons/128x128.png");
        let ico = include_bytes!("../icons/icon.ico");
        fs::write(assets.join("app.png"), original_png).unwrap();
        fs::write(assets.join("banner.png"), original_png).unwrap();
        fs::write(install.join("outside.png"), original_png).unwrap();
        fs::write(assets.join("favicon.ico"), ico).unwrap();
        fs::write(assets.join("title.svg"), b"<svg/>").unwrap();

        let detected: Vec<_> = find_app_icons(&exe).into_iter().collect();
        assert_eq!(
            detected,
            ["app.png", "favicon.ico", "title.svg"]
                .map(|name| { Path::new("resources").join("app").join("assets").join(name) }),
        );
        assert!(stage_app_icons(&exe, &[PathBuf::from("outside.png")], png, ico).is_err());
        let edits = stage_app_icons(&exe, &detected, png, ico).unwrap();
        assert_eq!(edits.len(), 2);
        assert_eq!(fs::read(assets.join("app.png")).unwrap(), original_png);

        let result = save_with_app_icons(&exe, &edits, true, || {
            assert_eq!(fs::read(assets.join("app.png")).unwrap(), png);
            assert_eq!(
                fs::read(assets.join("title.svg")).unwrap(),
                wrap_png_in_svg(png)
            );
            Err("simulated EXE write error".into())
        });
        assert_eq!(result.unwrap_err(), "simulated EXE write error");
        assert_eq!(fs::read(assets.join("app.png")).unwrap(), original_png);
        assert_eq!(fs::read(assets.join("title.svg")).unwrap(), b"<svg/>");
        assert_eq!(fs::read(assets.join("app.png.bak")).unwrap(), original_png);

        save_with_app_icons(&exe, &edits, true, || Ok(())).unwrap();
        assert_eq!(fs::read(assets.join("app.png")).unwrap(), png);
        assert_eq!(fs::read(assets.join("banner.png")).unwrap(), original_png);
        assert!(save_with_app_icons(&exe, &edits, true, || Ok(())).is_err());
    }
}
