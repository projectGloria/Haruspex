use serde::{Deserialize, Serialize};

use crate::error::{PeError, Result};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ManifestInfo {
    pub xml: String,
    pub is_valid_xml: bool,
    pub validation_error: Option<String>,
    pub execution_level: String,
    pub dpi_awareness: String,
    pub long_path_aware: bool,
}

pub fn parse_manifest(data: &[u8]) -> Result<ManifestInfo> {
    let raw = if data.starts_with(&[0xEF, 0xBB, 0xBF]) {
        &data[3..]
    } else {
        data
    };
    let xml = String::from_utf8(raw.to_vec())
        .map_err(|e| PeError::Codec(format!("Manifest is not valid UTF-8: {e}")))?;

    let (is_valid_xml, validation_error, parsed_doc) = match roxmltree::Document::parse(&xml) {
        Ok(doc) => (true, None, Some(doc)),
        Err(e) => (false, Some(e.to_string()), None),
    };

    let mut execution_level = "asInvoker".to_string();
    let mut dpi_awareness = "None".to_string();
    let mut long_path_aware = false;

    if let Some(doc) = parsed_doc {
        for node in doc.descendants() {
            if node.is_element() {
                match node.tag_name().name() {
                    "requestedExecutionLevel" => {
                        if let Some(lvl) = node.attribute("level") {
                            execution_level = lvl.to_string();
                        }
                    }
                    "dpiAwareness" => {
                        if let Some(t) = node.text() {
                            dpi_awareness = t.trim().to_string();
                        }
                    }
                    "dpiAware" if dpi_awareness == "None" => {
                        if let Some(t) = node.text() {
                            let val = t.trim();
                            dpi_awareness = if val.eq_ignore_ascii_case("true/pm") {
                                "PerMonitor".to_string()
                            } else if val.eq_ignore_ascii_case("true") {
                                "System".to_string()
                            } else {
                                val.to_string()
                            };
                        }
                    }
                    "longPathAware" => {
                        if let Some(t) = node.text() {
                            long_path_aware = t.trim().eq_ignore_ascii_case("true");
                        }
                    }
                    _ => {}
                }
            }
        }
    }

    Ok(ManifestInfo {
        xml,
        is_valid_xml,
        validation_error,
        execution_level,
        dpi_awareness,
        long_path_aware,
    })
}

pub fn validate_manifest_xml(xml: &str) -> Result<()> {
    roxmltree::Document::parse(xml)
        .map_err(|e| PeError::Codec(format!("Invalid manifest XML: {e}")))?;
    Ok(())
}

/// Applies structured UAC / DPI / LongPath toggles to an existing manifest XML (or builds a clean default).
pub fn apply_manifest_toggles(
    base_xml: Option<&str>,
    execution_level: &str,
    dpi_awareness: &str,
    long_path_aware: bool,
) -> Result<String> {
    let level = match execution_level {
        "asInvoker" | "highestAvailable" | "requireAdministrator" => execution_level,
        other => {
            return Err(PeError::Codec(format!(
                "Invalid execution level: {other}"
            )));
        }
    };

    let mut xml = base_xml
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty())
        .unwrap_or_else(|| {
            r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?>
<assembly xmlns="urn:schemas-microsoft-com:asm.v1" manifestVersion="1.0">
  <trustInfo xmlns="urn:schemas-microsoft-com:asm.v3">
    <security>
      <requestedPrivileges>
        <requestedExecutionLevel level="asInvoker" uiAccess="false"/>
      </requestedPrivileges>
    </security>
  </trustInfo>
</assembly>"#
                .to_string()
        });

    // Update or inject requestedExecutionLevel
    for candidate in ["asInvoker", "highestAvailable", "requireAdministrator"] {
        let needle = format!("level=\"{candidate}\"");
        if xml.contains(&needle) {
            xml = xml.replace(&needle, &format!("level=\"{level}\""));
        }
    }

    // Update or inject windowsSettings block for dpiAwareness / longPathAware
    let dpi_tag = match dpi_awareness {
        "PerMonitorV2" => "<dpiAwareness xmlns=\"http://schemas.microsoft.com/SMI/2016/WindowsSettings\">PerMonitorV2</dpiAwareness>",
        "PerMonitor" => "<dpiAware xmlns=\"http://schemas.microsoft.com/SMI/2005/WindowsSettings\">true/pm</dpiAware>",
        "System" => "<dpiAware xmlns=\"http://schemas.microsoft.com/SMI/2005/WindowsSettings\">true</dpiAware>",
        _ => "",
    };
    let lp_tag = if long_path_aware {
        "<longPathAware xmlns=\"http://schemas.microsoft.com/SMI/2016/WindowsSettings\">true</longPathAware>"
    } else {
        ""
    };

    // Strip previous simple tags if re-generating windowsSettings
    if xml.contains("<windowsSettings>") && xml.contains("</windowsSettings>") {
        if let (Some(s), Some(e)) = (xml.find("<windowsSettings>"), xml.find("</windowsSettings>")) {
            let end = e + "</windowsSettings>".len();
            let replacement = if dpi_tag.is_empty() && lp_tag.is_empty() {
                String::new()
            } else {
                format!("<windowsSettings>\n      {dpi_tag}\n      {lp_tag}\n    </windowsSettings>")
            };
            xml.replace_range(s..end, &replacement);
        }
    } else if (!dpi_tag.is_empty() || !lp_tag.is_empty()) && xml.contains("</assembly>") {
        let block = format!(
            "  <application xmlns=\"urn:schemas-microsoft-com:asm.v3\">\n    <windowsSettings>\n      {dpi_tag}\n      {lp_tag}\n    </windowsSettings>\n  </application>\n</assembly>"
        );
        xml = xml.replacen("</assembly>", &block, 1);
    }

    validate_manifest_xml(&xml)?;
    Ok(xml)
}
