use std::fs;
use std::process::Command;

use pe_core::codecs::manifest::parse_manifest;
use pe_core::codecs::version::parse_version_info;
use pe_core::fixtures::{build_minimal_pe, build_minimal_rsrc_section};
use pe_core::pe::{PeDocument, ResourceId, ResourceKey};

#[test]
fn cli_end_to_end_inspect_patch_extract_and_scan() {
    let dir = tempfile::tempdir().unwrap();
    let exe_path = dir.path().join("sample_app.exe");
    let extract_dir = dir.path().join("extracted");

    // 4 KB overlay with magic bytes
    let mut overlay = vec![0x77u8; 4096];
    overlay[..8].copy_from_slice(b"CLI_OVL!");
    let rsrc = build_minimal_rsrc_section(0x2000, b"HELLO_CLI");
    let pe = build_minimal_pe(true, &rsrc, &overlay);
    fs::write(&exe_path, &pe).unwrap();

    // Copy 32x32.png from src-tauri/icons/32x32.png as test icon
    let png_path = dir.path().join("icon.png");
    let manifest_dir = std::path::Path::new(env!("CARGO_MANIFEST_DIR"));
    fs::copy(manifest_dir.join("icons/32x32.png"), &png_path).unwrap();

    let bin = env!("CARGO_BIN_EXE_ResForge");

    // 1. inspect --json
    let out = Command::new(bin)
        .args(["inspect", exe_path.to_str().unwrap(), "--json"])
        .output()
        .unwrap();
    assert!(out.status.success(), "inspect failed: {}", String::from_utf8_lossy(&out.stderr));
    let inspect_json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(inspect_json["diagnostics"]["overlay_size"], 4096);

    // 2. replace-icon
    let out = Command::new(bin)
        .args([
            "replace-icon",
            exe_path.to_str().unwrap(),
            "--icon",
            png_path.to_str().unwrap(),
            "--mipmaps",
            "--no-backup",
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "replace-icon failed: {}", String::from_utf8_lossy(&out.stderr));

    // 3. set-manifest
    let out = Command::new(bin)
        .args([
            "set-manifest",
            exe_path.to_str().unwrap(),
            "--uac",
            "requireAdministrator",
            "--dpi",
            "PerMonitorV2",
            "--long-path",
            "--no-backup",
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "set-manifest failed: {}", String::from_utf8_lossy(&out.stderr));

    // 4. set-version
    let out = Command::new(bin)
        .args([
            "set-version",
            exe_path.to_str().unwrap(),
            "--file-version",
            "3.1.4.1",
            "--product-version",
            "3.1.0.0",
            "--set",
            "ProductName=ResForgeCLI",
            "--no-backup",
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "set-version failed: {}", String::from_utf8_lossy(&out.stderr));

    // 5. extract icons
    let out = Command::new(bin)
        .args([
            "extract",
            exe_path.to_str().unwrap(),
            "--out",
            extract_dir.to_str().unwrap(),
            "--category",
            "icons",
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "extract failed: {}", String::from_utf8_lossy(&out.stderr));
    let extracted_ico = extract_dir.join("sample_app_RT_GROUP_ICON_1_1033.ico");
    assert!(extracted_ico.exists(), "Expected extracted ICO at {}", extracted_ico.display());

    // 6. scan --json
    let out = Command::new(bin)
        .args([
            "scan",
            dir.path().to_str().unwrap(),
            "--category",
            "icons",
            "--json",
        ])
        .output()
        .unwrap();
    assert!(out.status.success(), "scan failed: {}", String::from_utf8_lossy(&out.stderr));
    let scan_json: serde_json::Value = serde_json::from_slice(&out.stdout).unwrap();
    assert!(scan_json["stats"]["assets_found"].as_u64().unwrap() >= 1);

    // 7. Verify patched PE integrity & overlay preservation
    let patched = PeDocument::open(&exe_path).unwrap();
    assert!(patched.diagnostics.checksum_valid);
    assert_eq!(patched.overlay_bytes(), overlay.as_slice());

    let man = parse_manifest(
        &patched.resources[&ResourceKey {
            type_id: ResourceId::Id(24),
            name_id: ResourceId::Id(1),
            lang_id: 1033,
        }]
        .data,
    )
    .unwrap();
    assert_eq!(man.execution_level, "requireAdministrator");
    assert!(man.long_path_aware);

    let ver = parse_version_info(
        &patched.resources[&ResourceKey {
            type_id: ResourceId::Id(16),
            name_id: ResourceId::Id(1),
            lang_id: 1033,
        }]
        .data,
    )
    .unwrap();
    assert_eq!(ver.file_version, [3, 1, 4, 1]);
    assert_eq!(ver.strings[0].value, "ResForgeCLI");
}
