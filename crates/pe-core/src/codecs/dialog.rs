use serde::{Deserialize, Serialize};

use crate::error::{PeError, Result};
use crate::pe::{read_u16_le, read_u32_le};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DialogControl {
    pub id: u32,
    pub class_name: String,
    pub text: String,
    pub x: i16,
    pub y: i16,
    pub width: i16,
    pub height: i16,
    pub style: u32,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct DialogTemplate {
    pub is_extended: bool,
    pub x: i16,
    pub y: i16,
    pub width: i16,
    pub height: i16,
    pub style: u32,
    pub ex_style: u32,
    pub title: String,
    pub font: Option<(u16, String)>,
    pub controls: Vec<DialogControl>,
    pub rc_text: String,
}

fn align4(v: usize) -> usize {
    (v + 3) & !3
}

fn read_utf16z_pos(data: &[u8], mut pos: usize) -> Result<(String, usize)> {
    let mut units = Vec::new();
    while pos + 2 <= data.len() {
        let u = read_u16_le(data, pos)?;
        pos += 2;
        if u == 0 {
            return Ok((String::from_utf16_lossy(&units), pos));
        }
        units.push(u);
    }
    Err(PeError::Codec("Unterminated UTF-16 string in RT_DIALOG".into()))
}

fn read_sz_or_ord(data: &[u8], pos: usize) -> Result<(String, usize)> {
    if pos + 2 > data.len() {
        return Err(PeError::Codec("Truncated sz_Or_Ord in RT_DIALOG".into()));
    }
    let first = read_u16_le(data, pos)?;
    if first == 0x0000 {
        Ok((String::new(), pos + 2))
    } else if first == 0xFFFF {
        let ord = read_u16_le(data, pos + 2)?;
        Ok((format!("#{ord}"), pos + 4))
    } else {
        read_utf16z_pos(data, pos)
    }
}

fn decode_control_class(raw: &str) -> String {
    match raw {
        "#128" | "#0x0080" => "BUTTON".into(),
        "#129" | "#0x0081" => "EDIT".into(),
        "#130" | "#0x0082" => "STATIC".into(),
        "#131" | "#0x0083" => "LISTBOX".into(),
        "#132" | "#0x0084" => "SCROLLBAR".into(),
        "#133" | "#0x0085" => "COMBOBOX".into(),
        other => other.to_string(),
    }
}

pub fn parse_dialog(data: &[u8]) -> Result<DialogTemplate> {
    if data.len() < 18 {
        return Err(PeError::Codec("RT_DIALOG smaller than 18 bytes".into()));
    }
    let w0 = read_u16_le(data, 0)?;
    let w1 = read_u16_le(data, 2)?;
    let is_extended = w0 == 1 && w1 == 0xFFFF;

    let (style, ex_style, cdit, x, y, width, height, mut pos) = if is_extended {
        if data.len() < 26 {
            return Err(PeError::Codec("DLGTEMPLATEEX smaller than 26 bytes".into()));
        }
        let ex_style = read_u32_le(data, 8)?;
        let style = read_u32_le(data, 12)?;
        let cdit = read_u16_le(data, 16)? as usize;
        let x = read_u16_le(data, 18)? as i16;
        let y = read_u16_le(data, 20)? as i16;
        let cx = read_u16_le(data, 22)? as i16;
        let cy = read_u16_le(data, 24)? as i16;
        (style, ex_style, cdit, x, y, cx, cy, 26usize)
    } else {
        let style = read_u32_le(data, 0)?;
        let ex_style = read_u32_le(data, 4)?;
        let cdit = read_u16_le(data, 8)? as usize;
        let x = read_u16_le(data, 10)? as i16;
        let y = read_u16_le(data, 12)? as i16;
        let cx = read_u16_le(data, 14)? as i16;
        let cy = read_u16_le(data, 16)? as i16;
        (style, ex_style, cdit, x, y, cx, cy, 18usize)
    };

    let (_menu, next_pos) = read_sz_or_ord(data, pos)?;
    let (_class, next_pos) = read_sz_or_ord(data, next_pos)?;
    let (title, next_pos) = read_utf16z_pos(data, next_pos)?;
    pos = next_pos;

    // DS_SETFONT = 0x40
    let mut font = None;
    if (style & 0x40) != 0 && pos + 2 <= data.len() {
        let pt = read_u16_le(data, pos)?;
        pos += 2;
        if is_extended && pos + 4 <= data.len() {
            pos += 4; // weight (u16) + italic (u8) + charset (u8)
        }
        if let Ok((face, np)) = read_utf16z_pos(data, pos) {
            font = Some((pt, face));
            pos = np;
        }
    }

    let mut controls = Vec::new();
    for _ in 0..cdit {
        pos = align4(pos);
        if is_extended {
            if pos + 24 > data.len() {
                break;
            }
            let c_style = read_u32_le(data, pos + 8)?;
            let cx = read_u16_le(data, pos + 12)? as i16;
            let cy = read_u16_le(data, pos + 14)? as i16;
            let cw = read_u16_le(data, pos + 16)? as i16;
            let ch = read_u16_le(data, pos + 18)? as i16;
            let cid = read_u32_le(data, pos + 20)?;
            pos += 24;
            let (raw_cls, np) = read_sz_or_ord(data, pos)?;
            let (ctext, np) = read_sz_or_ord(data, np)?;
            pos = np;
            if pos + 2 <= data.len() {
                let extra = read_u16_le(data, pos)? as usize;
                pos = (pos + 2 + extra).min(data.len());
            }
            controls.push(DialogControl {
                id: cid,
                class_name: decode_control_class(&raw_cls),
                text: ctext,
                x: cx,
                y: cy,
                width: cw,
                height: ch,
                style: c_style,
            });
        } else {
            if pos + 18 > data.len() {
                break;
            }
            let c_style = read_u32_le(data, pos)?;
            let cx = read_u16_le(data, pos + 8)? as i16;
            let cy = read_u16_le(data, pos + 10)? as i16;
            let cw = read_u16_le(data, pos + 12)? as i16;
            let ch = read_u16_le(data, pos + 14)? as i16;
            let cid = read_u16_le(data, pos + 16)? as u32;
            pos += 18;
            let (raw_cls, np) = read_sz_or_ord(data, pos)?;
            let (ctext, np) = read_sz_or_ord(data, np)?;
            pos = np;
            if pos + 2 <= data.len() {
                let extra = read_u16_le(data, pos)? as usize;
                pos = (pos + 2 + extra).min(data.len());
            }
            controls.push(DialogControl {
                id: cid,
                class_name: decode_control_class(&raw_cls),
                text: ctext,
                x: cx,
                y: cy,
                width: cw,
                height: ch,
                style: c_style,
            });
        }
    }

    let mut rc = format!(
        "{} {x}, {y}, {width}, {height}\nSTYLE 0x{style:08X}\nCAPTION \"{}\"\n",
        if is_extended { "DIALOGEX" } else { "DIALOG" },
        title.replace('"', "\"\"")
    );
    if let Some((pt, ref face)) = font {
        rc.push_str(&format!("FONT {pt}, \"{face}\"\n"));
    }
    rc.push_str("BEGIN\n");
    for c in &controls {
        rc.push_str(&format!(
            "  CONTROL \"{}\", {}, \"{}\", 0x{:08X}, {}, {}, {}, {}\n",
            c.text.replace('"', "\"\""),
            c.id,
            c.class_name,
            c.style,
            c.x,
            c.y,
            c.width,
            c.height
        ));
    }
    rc.push_str("END\n");

    Ok(DialogTemplate {
        is_extended,
        x,
        y,
        width,
        height,
        style,
        ex_style,
        title,
        font,
        controls,
        rc_text: rc,
    })
}

pub fn parse_menu_to_rc(data: &[u8]) -> Result<String> {
    if data.len() < 4 {
        return Err(PeError::Codec("RT_MENU smaller than 4 bytes".into()));
    }
    let version = read_u16_le(data, 0)?;
    let offset = read_u16_le(data, 2)? as usize;
    let mut pos = 4 + offset;
    let mut lines = vec![format!("MENU (version={version})"), "BEGIN".into()];

    if version == 0 {
        while pos + 4 <= data.len() {
            let flags = read_u16_le(data, pos)?;
            pos += 2;
            let is_popup = (flags & 0x0010) != 0;
            let is_end = (flags & 0x0080) != 0;
            let id = if !is_popup {
                let v = read_u16_le(data, pos)?;
                pos += 2;
                Some(v)
            } else {
                None
            };
            let (text, np) = read_utf16z_pos(data, pos)?;
            pos = np;
            if is_popup {
                lines.push(format!("  POPUP \"{}\"", text.replace('"', "\"\"")));
            } else if text.is_empty() && id == Some(0) {
                lines.push("  MENUITEM SEPARATOR".into());
            } else {
                lines.push(format!(
                    "  MENUITEM \"{}\", {}",
                    text.replace('"', "\"\""),
                    id.unwrap_or(0)
                ));
            }
            if is_end && !is_popup {
                // End of current menu level
            }
        }
    } else {
        lines.push("  // Extended MENUEX binary".into());
    }
    lines.push("END".into());
    Ok(lines.join("\n"))
}

pub fn parse_accelerator_to_rc(data: &[u8]) -> Result<String> {
    let mut lines = vec!["ACCELERATORS".to_string(), "BEGIN".to_string()];
    let mut pos = 0usize;
    while pos + 8 <= data.len() {
        let f_virt = read_u16_le(data, pos)?;
        let key = read_u16_le(data, pos + 2)?;
        let cmd = read_u16_le(data, pos + 4)?;
        pos += 8;

        let mut mods = Vec::new();
        if (f_virt & 0x04) != 0 {
            mods.push("SHIFT");
        }
        if (f_virt & 0x08) != 0 {
            mods.push("CONTROL");
        }
        if (f_virt & 0x10) != 0 {
            mods.push("ALT");
        }
        if (f_virt & 0x01) != 0 {
            mods.push("VIRTKEY");
        } else {
            mods.push("ASCII");
        }
        let key_str = if (32..=126).contains(&key) {
            format!("\"{}\"", (key as u8) as char)
        } else {
            format!("0x{key:02X}")
        };
        lines.push(format!("  {key_str}, {cmd}, {}", mods.join(", ")));
        if (f_virt & 0x80) != 0 {
            break;
        }
    }
    lines.push("END".into());
    Ok(lines.join("\n"))
}
