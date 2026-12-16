pub mod codecs;
pub mod error;
pub mod fixtures;
pub mod pe;
pub mod scanner;

pub use error::{PeError, Result};
pub use pe::{
    DataDirectoryInfo, FileKind, PeDiagnostics, PeDocument, ResourceEntry, ResourceId,
    ResourceKey, SectionInfo,
};

#[cfg(test)]
mod tests {
    use std::io::Cursor;

    use image::{ImageFormat, Rgba, RgbaImage};

    use super::*;
    use crate::codecs::bitmap::{bmp_to_rt_bitmap, rt_bitmap_to_bmp};
    use crate::codecs::cursor::{cur_file_to_rt_frames, group_cursor_to_cur};
    use crate::codecs::icon::{
        build_all_icon_replacements, group_icon_to_ico, icon_frame_to_png,
        replace_group_icon_from_bytes, rgba_to_icon_dib,
    };
    use crate::codecs::lcid::lcid_name;
    use crate::codecs::manifest::{apply_manifest_toggles, parse_manifest};
    use crate::codecs::string_table::{parse_string_table, serialize_string_table, StringTableItem};
    use crate::codecs::version::{
        parse_version_info, serialize_version_info, VersionInfo, VersionStringEntry,
    };
    use crate::fixtures::{build_minimal_pe, build_minimal_rsrc_section};
    use crate::pe::rebuilder::{atomic_write_file, rebuild_pe, SaveOptions};

    fn make_test_png(size: u32) -> Vec<u8> {
        let mut img = RgbaImage::new(size, size);
        for y in 0..size {
            for x in 0..size {
                img.put_pixel(x, y, Rgba([0x22, 0xD3, 0xEE, 0xFF]));
            }
        }
        let mut buf = Cursor::new(Vec::new());
        img.write_to(&mut buf, ImageFormat::Png).unwrap();
        buf.into_inner()
    }

    #[test]
    fn replaces_all_icon_groups_and_direct_frames_in_a_saved_pe() {
        let rsrc = build_minimal_rsrc_section(0x2000, b"unrelated resource");
        let overlay = b"trailing overlay";
        let mut doc = PeDocument::from_bytes(build_minimal_pe(true, &rsrc, overlay)).unwrap();
        // Simulate a PE with a superseded .rsrc ahead of the active resource directory.
        let section_table = doc.header_offsets.as_ref().unwrap().section_table_offset;
        doc.raw_bytes[section_table..section_table + 8].copy_from_slice(b".rsrc\0\0\0");
        let mut doc = PeDocument::from_bytes(doc.raw_bytes).unwrap();
        let unrelated = doc.resources.values().next().unwrap().clone();
        let groups = [
            ResourceKey {
                type_id: ResourceId::Id(14),
                name_id: ResourceId::Id(1),
                lang_id: 1033,
            },
            ResourceKey {
                type_id: ResourceId::Id(14),
                name_id: ResourceId::Name("WINDOW_ICON".into()),
                lang_id: 1033,
            },
            ResourceKey {
                type_id: ResourceId::Id(14),
                name_id: ResourceId::Name("WINDOW_ICON".into()),
                lang_id: 1031,
            },
        ];
        for key in &groups {
            replace_group_icon_from_bytes(&mut doc.resources, key, &make_test_png(48), false)
                .unwrap();
        }

        let direct_key = ResourceKey {
            type_id: ResourceId::Id(3),
            name_id: ResourceId::Id(500),
            lang_id: 1041,
        };
        let mut direct = unrelated.clone();
        direct.key = direct_key.clone();
        direct.data = rgba_to_icon_dib(&RgbaImage::from_pixel(16, 16, Rgba([0, 0, 0, 255])));
        direct.size = direct.data.len();
        doc.resources.insert(direct_key.clone(), direct);

        let (edits, count) =
            build_all_icon_replacements(&doc.resources, &make_test_png(64)).unwrap();
        assert_eq!(count, groups.len());
        doc.resources.extend(edits);
        let saved = rebuild_pe(&doc, &SaveOptions::default()).unwrap();
        let saved = PeDocument::from_bytes(saved).unwrap();
        assert!(saved.diagnostics.checksum_valid);
        assert_eq!(saved.diagnostics.sections.len(), doc.diagnostics.sections.len());
        assert_eq!(saved.overlay_bytes(), overlay);
        assert_eq!(saved.resources[&unrelated.key].data, unrelated.data);

        let first_group = &saved.resources[&groups[0]].data;
        assert_eq!(*first_group, saved.resources[&groups[1]].data);
        let (ico, _) = group_icon_to_ico(first_group, groups[0].lang_id, &saved.resources).unwrap();
        for key in &groups {
            let (exported, frames) =
                group_icon_to_ico(&saved.resources[key].data, key.lang_id, &saved.resources).unwrap();
            assert_eq!(exported, ico);
            assert_eq!(frames.len(), 7);
        }
        let direct_png = icon_frame_to_png(&saved.resources[&direct_key].data).unwrap();
        let direct = image::load_from_memory(&direct_png).unwrap().to_rgba8();
        assert_eq!(direct.dimensions(), (16, 16));
        assert_eq!(direct.get_pixel(0, 0), &Rgba([0x22, 0xD3, 0xEE, 0xFF]));

        let (repeated, _) = build_all_icon_replacements(&saved.resources, &ico).unwrap();
        for (key, entry) in repeated {
            assert_eq!(saved.resources[&key].data, entry.data);
        }
    }

    #[test]
    fn adds_a_default_icon_group_to_a_pe_without_icons() {
        let mut doc = PeDocument::from_bytes(build_minimal_pe(true, &[], &[])).unwrap();
        assert!(build_all_icon_replacements(&doc.resources, &[0, 0, 1, 0, 0, 0]).is_err());
        assert!(doc.resources.is_empty());

        let (edits, count) = build_all_icon_replacements(&doc.resources, &make_test_png(32)).unwrap();
        assert_eq!(count, 1);
        doc.resources.extend(edits);
        let rebuilt = rebuild_pe(&doc, &SaveOptions::default()).unwrap();
        let rebuilt = PeDocument::from_bytes(rebuilt).unwrap();
        let key = ResourceKey {
            type_id: ResourceId::Id(14),
            name_id: ResourceId::Id(1),
            lang_id: 0,
        };
        let (_, frames) =
            group_icon_to_ico(&rebuilt.resources[&key].data, 0, &rebuilt.resources).unwrap();
        assert_eq!(frames.len(), 7);
    }

    #[test]
    fn parse_pe32_and_pe32_plus_with_overlay_and_resources() {
        for is_64 in [false, true] {
            let rsrc = build_minimal_rsrc_section(0x2000, b"HELLO_RESFORGE");
            let overlay = vec![0xABu8; 4096];
            let pe = build_minimal_pe(is_64, &rsrc, &overlay);
            let doc = PeDocument::from_bytes(pe).expect("valid PE should parse");

            assert_eq!(
                doc.diagnostics.file_kind,
                if is_64 { FileKind::Pe32Plus } else { FileKind::Pe32 }
            );
            assert!(doc.diagnostics.checksum_valid);
            assert_eq!(doc.diagnostics.overlay_size, 4096);
            assert_eq!(doc.overlay_bytes(), overlay.as_slice());
            assert_eq!(doc.resources.len(), 1);
        }
    }

    #[test]
    fn reject_truncated_and_malformed_inputs_without_panic() {
        assert!(PeDocument::from_bytes(vec![]).is_err());
        assert!(PeDocument::from_bytes(vec![0x4D, 0x5A, 0x00, 0x00]).is_err());
        assert!(PeDocument::from_bytes(b"NOT_A_PE_FILE_AT_ALL".to_vec()).is_err());

        let mut rsrc = build_minimal_rsrc_section(0x2000, b"DATA");
        rsrc[20..24].copy_from_slice(&0x8000_0000u32.to_le_bytes());
        let pe = build_minimal_pe(true, &rsrc, &[]);
        let err = PeDocument::from_bytes(pe).unwrap_err();
        assert!(matches!(err, PeError::MalformedResourceTree(_)));
    }

    #[test]
    fn phase2_roundtrip_pe32_and_pe32_plus_with_4kb_overlay() {
        let dir = tempfile::tempdir().unwrap();
        for is_64 in [false, true] {
            // 4 KB overlay with magic markers at start and end
            let mut overlay = vec![0x55u8; 4096];
            overlay[..8].copy_from_slice(b"OVLSTART");
            overlay[4088..].copy_from_slice(b"OVL_END!");

            let rsrc = build_minimal_rsrc_section(0x2000, b"INITIAL_DATA");
            let pe = build_minimal_pe(is_64, &rsrc, &overlay);
            let mut doc = PeDocument::from_bytes(pe).unwrap();
            let orig_text_slice = doc.raw_bytes[0x200..0x400].to_vec();

            // 1. Add / Replace RT_GROUP_ICON from PNG with mipmaps
            let png = make_test_png(64);
            let icon_group_key = ResourceKey {
                type_id: ResourceId::Id(14),
                name_id: ResourceId::Id(1),
                lang_id: 1033,
            };
            replace_group_icon_from_bytes(&mut doc.resources, &icon_group_key, &png, true)
                .unwrap();

            // 2. Add / Edit RT_VERSION
            let ver = VersionInfo {
                file_version: [2, 4, 1, 9],
                product_version: [2, 4, 0, 0],
                file_flags_mask: 0x3F,
                file_flags: 0,
                file_os: 0x40004,
                file_type: 1,
                file_subtype: 0,
                strings: vec![
                    VersionStringEntry {
                        table_key: "040904b0".into(),
                        key: "CompanyName".into(),
                        value: "ResForge Labs".into(),
                    },
                    VersionStringEntry {
                        table_key: "040904b0".into(),
                        key: "FileDescription".into(),
                        value: "ResForge Test Binary".into(),
                    },
                ],
                translations: vec![(0x0409, 0x04B0)],
            };
            let ver_bytes = serialize_version_info(&ver);
            let ver_key = ResourceKey {
                type_id: ResourceId::Id(16),
                name_id: ResourceId::Id(1),
                lang_id: 1033,
            };
            doc.resources.insert(
                ver_key.clone(),
                ResourceEntry {
                    key: ver_key.clone(),
                    type_label: "RT_VERSION".into(),
                    name_label: "1".into(),
                    lang_label: lcid_name(1033).into(),
                    data_rva: 0,
                    file_offset: 0,
                    size: ver_bytes.len(),
                    codepage: 0,
                    data: ver_bytes,
                },
            );

            // 3. Add / Edit RT_MANIFEST
            let manifest_xml =
                apply_manifest_toggles(None, "highestAvailable", "PerMonitorV2", true).unwrap();
            let man_key = ResourceKey {
                type_id: ResourceId::Id(24),
                name_id: ResourceId::Id(1),
                lang_id: 1033,
            };
            doc.resources.insert(
                man_key.clone(),
                ResourceEntry {
                    key: man_key.clone(),
                    type_label: "RT_MANIFEST".into(),
                    name_label: "1".into(),
                    lang_label: lcid_name(1033).into(),
                    data_rva: 0,
                    file_offset: 0,
                    size: manifest_xml.len(),
                    codepage: 0,
                    data: manifest_xml.into_bytes(),
                },
            );

            // 4. Add RT_STRING, then delete an entry by replacing with empty text
            let mut str_items = vec![
                StringTableItem {
                    id: 0,
                    text: "KeepMe".into(),
                },
                StringTableItem {
                    id: 1,
                    text: "DeleteMe".into(),
                },
            ];
            str_items[1].text.clear();
            let str_bytes = serialize_string_table(&str_items);
            let str_key = ResourceKey {
                type_id: ResourceId::Id(6),
                name_id: ResourceId::Id(1),
                lang_id: 1033,
            };
            doc.resources.insert(
                str_key.clone(),
                ResourceEntry {
                    key: str_key.clone(),
                    type_label: "RT_STRING".into(),
                    name_label: "1".into(),
                    lang_label: lcid_name(1033).into(),
                    data_rva: 0,
                    file_offset: 0,
                    size: str_bytes.len(),
                    codepage: 0,
                    data: str_bytes,
                },
            );

            // 5. Add new named RT_RCDATA resource
            let rc_key = ResourceKey {
                type_id: ResourceId::Id(10),
                name_id: ResourceId::Name("CUSTOM_PAYLOAD".into()),
                lang_id: 1033,
            };
            doc.resources.insert(
                rc_key.clone(),
                ResourceEntry {
                    key: rc_key.clone(),
                    type_label: "RT_RCDATA".into(),
                    name_label: "CUSTOM_PAYLOAD".into(),
                    lang_label: lcid_name(1033).into(),
                    data_rva: 0,
                    file_offset: 0,
                    size: 12,
                    codepage: 0,
                    data: b"NEW_RCDATA_!".to_vec(),
                },
            );

            // Rebuild & atomic save
            let rebuilt = rebuild_pe(&doc, &SaveOptions::default()).unwrap();
            let out_path = dir
                .path()
                .join(if is_64 { "test64.exe" } else { "test32.exe" });
            atomic_write_file(&out_path, &rebuilt, true).unwrap();

            // Re-parse and verify invariants
            let doc2 = PeDocument::open(&out_path).unwrap();
            assert!(doc2.diagnostics.checksum_valid);
            assert_eq!(doc2.diagnostics.overlay_size, 4096);
            assert_eq!(doc2.overlay_bytes(), overlay.as_slice());
            assert_eq!(&doc2.raw_bytes[0x200..0x400], orig_text_slice.as_slice());

            // Verify RT_VERSION decoded identically
            let ver2 = parse_version_info(&doc2.resources[&ver_key].data).unwrap();
            assert_eq!(ver2.file_version, [2, 4, 1, 9]);
            assert_eq!(ver2.strings[0].value, "ResForge Labs");

            // Verify RT_MANIFEST decoded identically
            let man2 = parse_manifest(&doc2.resources[&man_key].data).unwrap();
            assert!(man2.is_valid_xml);
            assert_eq!(man2.execution_level, "highestAvailable");
            assert_eq!(man2.dpi_awareness, "PerMonitorV2");
            assert!(man2.long_path_aware);

            // Verify RT_STRING
            let strs2 = parse_string_table(1, &doc2.resources[&str_key].data).unwrap();
            assert_eq!(strs2[0].text, "KeepMe");
            assert_eq!(strs2[1].text, "");

            // Verify named RT_RCDATA
            assert_eq!(doc2.resources[&rc_key].data, b"NEW_RCDATA_!");

            // Verify exported .ico passes `ico::IconDir` strict decoder validation
            let (ico_bytes, metas) = group_icon_to_ico(
                &doc2.resources[&icon_group_key].data,
                1033,
                &doc2.resources,
            )
            .unwrap();
            assert_eq!(metas.len(), 7);
            let icon_dir = ico::IconDir::read(Cursor::new(&ico_bytes)).unwrap();
            assert_eq!(icon_dir.entries().len(), 7);
        }
    }

    #[test]
    fn export_bmp_and_cur_pass_strict_decoders() {
        // BMP round-trip
        let mut img = RgbaImage::new(16, 16);
        img.put_pixel(0, 0, Rgba([255, 0, 0, 255]));
        let mut bmp_buf = Cursor::new(Vec::new());
        img.write_to(&mut bmp_buf, ImageFormat::Bmp).unwrap();
        let rt_bmp = bmp_to_rt_bitmap(&bmp_buf.into_inner()).unwrap();
        let exported_bmp = rt_bitmap_to_bmp(&rt_bmp).unwrap();
        let decoded_bmp = image::load_from_memory_with_format(&exported_bmp, ImageFormat::Bmp).unwrap();
        assert_eq!(decoded_bmp.width(), 16);

        // CUR round-trip with 4-byte hotspot header
        let dib = rgba_to_icon_dib(&img);
        let mut cur = Vec::new();
        cur.extend_from_slice(&0u16.to_le_bytes());
        cur.extend_from_slice(&2u16.to_le_bytes());
        cur.extend_from_slice(&1u16.to_le_bytes());
        cur.push(16);
        cur.push(16);
        cur.push(0);
        cur.push(0);
        cur.extend_from_slice(&5u16.to_le_bytes()); // hotspot_x = 5
        cur.extend_from_slice(&9u16.to_le_bytes()); // hotspot_y = 9
        cur.extend_from_slice(&(dib.len() as u32).to_le_bytes());
        cur.extend_from_slice(&22u32.to_le_bytes());
        cur.extend_from_slice(&dib);

        let rt_frames = cur_file_to_rt_frames(&cur).unwrap();
        assert_eq!(rt_frames[0].0, 5);
        assert_eq!(rt_frames[0].1, 9);

        let mut resources = std::collections::BTreeMap::new();
        let ck = ResourceKey {
            type_id: ResourceId::Id(1),
            name_id: ResourceId::Id(1),
            lang_id: 1033,
        };
        resources.insert(
            ck.clone(),
            ResourceEntry {
                key: ck,
                type_label: "RT_CURSOR".into(),
                name_label: "1".into(),
                lang_label: "en-US".into(),
                data_rva: 0,
                file_offset: 0,
                size: rt_frames[0].5.len(),
                codepage: 0,
                data: rt_frames[0].5.clone(),
            },
        );
        let mut grp = vec![0, 0, 2, 0, 1, 0];
        grp.extend_from_slice(&[16, 32, 0, 0, 1, 0, 32, 0]);
        grp.extend_from_slice(&(rt_frames[0].5.len() as u32).to_le_bytes());
        grp.extend_from_slice(&1u16.to_le_bytes());
        let (exported_cur, metas) = group_cursor_to_cur(&grp, 1033, &resources).unwrap();
        assert_eq!(metas[0].hotspot_x, 5);
        assert_eq!(metas[0].hotspot_y, 9);
        assert_eq!(&exported_cur[0..4], &[0, 0, 2, 0]);
    }

    #[test]
    fn edge_cases_zero_resource_high_entropy_dotnet_and_missing_file() {
        // 1. Missing file returns structured Io error
        assert!(matches!(PeDocument::open("Z:\\nonexistent_resforge_file.exe"), Err(PeError::Io(_))));

        // 2. Zero-resource PE32+
        let zero_pe = build_minimal_pe(true, &[], &[]);
        let doc = PeDocument::from_bytes(zero_pe).unwrap();
        assert_eq!(doc.resources.len(), 0);
        assert!(!doc.diagnostics.is_dotnet);

        // 3. High-entropy packed section flagging (> 7.2) + .NET CLI DataDirectory[14]
        let rsrc_he = build_minimal_rsrc_section(0x2000, b"DOTNET_RES");
        let mut pe = build_minimal_pe(true, &rsrc_he, &[]);
        // Fill .text raw bytes (0x200..0x400) with uniform 0..=255 distribution (entropy = 8.0)
        for (i, b) in pe[0x200..0x400].iter_mut().enumerate() {
            *b = (i % 256) as u8;
        }
        // Set DataDirectory[14] (COM descriptor) in PE32+ (data_dir_off = 0x80 + 4 + 20 + 112 = 0x108)
        let dd14 = 0x108 + 14 * 8;
        pe[dd14..dd14 + 4].copy_from_slice(&0x1000u32.to_le_bytes());
        pe[dd14 + 4..dd14 + 8].copy_from_slice(&72u32.to_le_bytes());
        let doc_hd = PeDocument::from_bytes(pe).unwrap();
        assert!(doc_hd.diagnostics.is_dotnet);
        assert!(!doc_hd.diagnostics.high_entropy_sections.is_empty());
    }
}
