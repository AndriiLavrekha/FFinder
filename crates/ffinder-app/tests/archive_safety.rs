//! Isolated filesystem safety integration tests for C4 archive creation and extraction.

#[cfg(windows)]
mod windows_tests {
    use ffinder_app::archives::{
        MAX_JOB_EXPANDED_BYTES, MemberSpec, create_archive_local, extract_archive_local_with_exe,
        safe_cleanup_staging_tree, validate_write_plan, verify_staging_tree_manifest,
    };
    use ffinder_gui::FileStamp;
    use std::collections::{BTreeMap, BTreeSet};
    use std::fs;
    use std::io::{Cursor, Write};
    use std::path::Path;
    use std::sync::atomic::AtomicBool;

    fn worker_exe() -> &'static Path {
        Path::new(env!("CARGO_BIN_EXE_ffinder"))
    }

    fn make_raw_zip(entries: &[(&str, &[u8], u16, u16, u32)]) -> Vec<u8> {
        let mut out = Vec::new();
        let mut cd = Vec::new();
        for (name, body, flags, version_made_by, external_attrs) in entries {
            let local_off = out.len() as u32;
            let crc = crc32fast::hash(body);
            let name_b = name.as_bytes();
            let sz = body.len() as u32;
            out.extend_from_slice(b"PK\x03\x04");
            out.extend_from_slice(&20u16.to_le_bytes());
            out.extend_from_slice(&flags.to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(&0u32.to_le_bytes());
            out.extend_from_slice(&crc.to_le_bytes());
            out.extend_from_slice(&sz.to_le_bytes());
            out.extend_from_slice(&sz.to_le_bytes());
            out.extend_from_slice(&(name_b.len() as u16).to_le_bytes());
            out.extend_from_slice(&0u16.to_le_bytes());
            out.extend_from_slice(name_b);
            out.extend_from_slice(body);

            cd.extend_from_slice(b"PK\x01\x02");
            cd.extend_from_slice(&version_made_by.to_le_bytes());
            cd.extend_from_slice(&20u16.to_le_bytes());
            cd.extend_from_slice(&flags.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u32.to_le_bytes());
            cd.extend_from_slice(&crc.to_le_bytes());
            cd.extend_from_slice(&sz.to_le_bytes());
            cd.extend_from_slice(&sz.to_le_bytes());
            cd.extend_from_slice(&(name_b.len() as u16).to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&0u16.to_le_bytes());
            cd.extend_from_slice(&external_attrs.to_le_bytes());
            cd.extend_from_slice(&local_off.to_le_bytes());
            cd.extend_from_slice(name_b);
        }
        let cd_off = out.len() as u32;
        let cd_size = cd.len() as u32;
        out.extend_from_slice(&cd);
        out.extend_from_slice(b"PK\x05\x06");
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&(entries.len() as u16).to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_off.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    fn spec(ordinal: u32, name: &str, is_dir: bool, is_special: bool) -> MemberSpec {
        MemberSpec {
            ordinal,
            name: name.to_owned(),
            is_dir,
            is_symlink_or_special: is_special,
            unsupported_reason: None,
        }
    }

    #[test]
    fn unsafe_member_rejects_the_entire_write_plan() {
        // Positive control: valid directory marker + child regular file passes.
        let valid = [
            spec(0, "docs/", true, false),
            spec(1, "docs/readme.txt", false, false),
        ];
        assert!(validate_write_plan(&valid).is_ok());

        let bad_names = [
            "/rooted.txt",
            "\\lead.txt",
            "C:rel.txt",
            "C:\\abs.txt",
            "\\\\server\\share\\a.txt",
            "../escape.txt",
            "a/../b.txt",
            "a\\b.txt",
            "a//b.txt",
            "a:stream",
            "CON",
            "NUL.txt",
            "COM1",
            "traildot.",
            "trailspace ",
            "a/./b.txt",
        ];
        for bad in bad_names {
            let plan = [spec(0, "ok.txt", false, false), spec(1, bad, false, false)];
            assert!(
                validate_write_plan(&plan).is_err(),
                "expected rejection for unsafe member {bad:?}"
            );
        }

        // Case-equivalent collision, duplicate names, file/dir conflict, symlink.
        assert!(
            validate_write_plan(&[
                spec(0, "Docs/a.txt", false, false),
                spec(1, "docs/A.TXT", false, false),
            ])
            .is_err()
        );
        assert!(
            validate_write_plan(&[
                spec(0, "a.txt", false, false),
                spec(1, "a.txt", false, false),
            ])
            .is_err()
        );
        assert!(
            validate_write_plan(&[
                spec(0, "node", false, false),
                spec(1, "node/child.txt", false, false),
            ])
            .is_err()
        );
        assert!(
            validate_write_plan(&[spec(0, "node/", true, false), spec(1, "node", false, false),])
                .is_err()
        );
        assert!(
            validate_write_plan(&[spec(0, "link", false, true)]).is_err(),
            "symlink/special rejected"
        );

        let dir = tempfile::tempdir().unwrap();
        let zip_path = dir.path().join("bad.zip");
        let zip_bytes = make_raw_zip(&[
            ("ok.txt", b"safe", 0x0800, 0x0014, 0x20),
            ("../evil.txt", b"nope", 0x0800, 0x0014, 0x20),
        ]);
        fs::write(&zip_path, &zip_bytes).unwrap();
        let dest = dir.path().join("out");
        assert!(
            extract_archive_local_with_exe(
                worker_exe(),
                zip_path.to_str().unwrap(),
                None,
                &[0, 1],
                dest.to_str().unwrap(),
                MAX_JOB_EXPANDED_BYTES,
                &AtomicBool::new(false),
            )
            .is_err()
        );
        assert!(!dest.exists());

        // Mismatched local vs central name rejected cleanly.
        let mut mismatch = make_raw_zip(&[("ok.txt", b"hi", 0x0800, 0x0014, 0x20)]);
        mismatch[30] = b'x';
        let mm_path = dir.path().join("mismatch.zip");
        fs::write(&mm_path, &mismatch).unwrap();
        assert!(
            extract_archive_local_with_exe(
                worker_exe(),
                mm_path.to_str().unwrap(),
                None,
                &[0],
                dest.to_str().unwrap(),
                MAX_JOB_EXPANDED_BYTES,
                &AtomicBool::new(false),
            )
            .is_err()
        );
        assert!(!dest.exists());

        // Junction parent rejected cleanly.
        let real = dir.path().join("real");
        let junc = dir.path().join("junc");
        fs::create_dir(&real).unwrap();
        let made = std::process::Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([&junc, &real])
            .output()
            .unwrap();
        assert!(made.status.success());
        let good_zip = dir.path().join("good.zip");
        fs::write(
            &good_zip,
            make_raw_zip(&[("ok.txt", b"hi", 0x0800, 0x0014, 0x20)]),
        )
        .unwrap();
        assert!(
            extract_archive_local_with_exe(
                worker_exe(),
                good_zip.to_str().unwrap(),
                None,
                &[0],
                junc.join("out").to_str().unwrap(),
                MAX_JOB_EXPANDED_BYTES,
                &AtomicBool::new(false),
            )
            .is_err()
        );
        assert!(!real.join("out").exists());
    }

    #[test]
    fn cancel_and_full_disk_do_not_publish() {
        let dir = tempfile::tempdir().unwrap();
        let src = dir.path().join("src.txt");
        fs::write(&src, b"hello archive").unwrap();
        let out_zip = dir.path().join("cancelled.zip");
        assert!(
            create_archive_local(
                &[(src.to_str().unwrap().to_owned(), "src.txt".to_owned())],
                out_zip.to_str().unwrap(),
                &AtomicBool::new(true),
            )
            .is_err()
        );
        assert!(!out_zip.exists());

        // Budget exhaustion leaves no published folder.
        let good_zip = dir.path().join("good.zip");
        let mut cursor = Cursor::new(Vec::new());
        {
            let mut z = zip::ZipWriter::new(&mut cursor);
            z.start_file("a.txt", zip::write::SimpleFileOptions::default())
                .unwrap();
            z.write_all(b"0123456789abcdef").unwrap();
            z.finish().unwrap();
        }
        fs::write(&good_zip, cursor.into_inner()).unwrap();
        let dest = dir.path().join("extracted");
        assert!(
            extract_archive_local_with_exe(
                worker_exe(),
                good_zip.to_str().unwrap(),
                None,
                &[0],
                dest.to_str().unwrap(),
                4,
                &AtomicBool::new(false),
            )
            .is_err()
        );
        assert!(!dest.exists());

        // Truncated CD fails closed.
        let raw_good = fs::read(&good_zip).unwrap();
        let trunc_zip = dir.path().join("trunc.zip");
        fs::write(&trunc_zip, &raw_good[..raw_good.len() / 2]).unwrap();
        assert!(
            extract_archive_local_with_exe(
                worker_exe(),
                trunc_zip.to_str().unwrap(),
                None,
                &[0],
                dest.to_str().unwrap(),
                MAX_JOB_EXPANDED_BYTES,
                &AtomicBool::new(false),
            )
            .is_err()
        );
        assert!(!dest.exists());

        // CRC mismatch fails closed and cleans staging.
        let mut bad_crc = make_raw_zip(&[("a.txt", b"abcdef", 0x0800, 0x0014, 0x20)]);
        bad_crc[35] ^= 0xFF;
        let bad_zip = dir.path().join("bad_crc.zip");
        fs::write(&bad_zip, &bad_crc).unwrap();
        assert!(
            extract_archive_local_with_exe(
                worker_exe(),
                bad_zip.to_str().unwrap(),
                None,
                &[0],
                dest.to_str().unwrap(),
                MAX_JOB_EXPANDED_BYTES,
                &AtomicBool::new(false),
            )
            .is_err()
        );
        assert!(!dest.exists());

        // Stale expected container identity is rejected.
        let wrong_stamp = FileStamp {
            volume: 999,
            id: [7; 16],
            created: 1,
            modified: 1,
            size: 10,
            directory: false,
        };
        assert!(
            extract_archive_local_with_exe(
                worker_exe(),
                good_zip.to_str().unwrap(),
                Some(wrong_stamp),
                &[0],
                dest.to_str().unwrap(),
                MAX_JOB_EXPANDED_BYTES,
                &AtomicBool::new(false),
            )
            .is_err()
        );
        assert!(!dest.exists());

        // Concurrent/pre-existing destination is never overwritten.
        fs::create_dir(&dest).unwrap();
        fs::write(dest.join("keep.txt"), b"stay").unwrap();
        assert!(
            extract_archive_local_with_exe(
                worker_exe(),
                good_zip.to_str().unwrap(),
                None,
                &[0],
                dest.to_str().unwrap(),
                MAX_JOB_EXPANDED_BYTES,
                &AtomicBool::new(false),
            )
            .is_err()
        );
        assert_eq!(fs::read(dest.join("keep.txt")).unwrap(), b"stay");

        // Extra file injected into staging fails manifest verification.
        let stage = dir.path().join("stage_check");
        fs::create_dir(&stage).unwrap();
        fs::write(stage.join("expected.txt"), b"123").unwrap();
        fs::write(stage.join("injected.txt"), b"x").unwrap();
        let exp_files = BTreeMap::from([("expected.txt".to_owned(), 3u64)]);
        assert!(verify_staging_tree_manifest(&stage, &exp_files, &BTreeSet::new()).is_err());

        // Ownership-checked cleanup refuses deletion if root identity changed.
        let err = safe_cleanup_staging_tree(&stage, wrong_stamp, &[], &[]).unwrap_err();
        assert!(err.contains("manual recovery"));
        assert!(stage.join("injected.txt").exists());
    }

    #[test]
    fn round_trip_unicode_comma_repeated_basenames_and_zone_identifier() {
        let dir = tempfile::tempdir().unwrap();
        let a_dir = dir.path().join("one, folder");
        let b_dir = dir.path().join("日本語");
        fs::create_dir(&a_dir).unwrap();
        fs::create_dir(&b_dir).unwrap();
        let a_file = a_dir.join("note.txt");
        let b_file = b_dir.join("note.txt");
        fs::write(&a_file, b"alpha body").unwrap();
        fs::write(&b_file, b"beta body unicode").unwrap();

        let archive_path = dir.path().join("bundle, 2026.zip");
        create_archive_local(
            &[
                (
                    a_file.to_str().unwrap().to_owned(),
                    "one, folder/note.txt".to_owned(),
                ),
                (
                    b_file.to_str().unwrap().to_owned(),
                    "日本語/note.txt".to_owned(),
                ),
            ],
            archive_path.to_str().unwrap(),
            &AtomicBool::new(false),
        )
        .unwrap();
        assert!(archive_path.exists());

        // Attach :Zone.Identifier origin restriction to the archive.
        let zone_path = format!("{}:Zone.Identifier", archive_path.to_str().unwrap());
        let zone_data = b"[ZoneTransfer]\r\nZoneId=3\r\n";
        fs::write(&zone_path, zone_data).unwrap();

        let dest = dir.path().join("unpacked");
        extract_archive_local_with_exe(
            worker_exe(),
            archive_path.to_str().unwrap(),
            None,
            &[0, 1],
            dest.to_str().unwrap(),
            MAX_JOB_EXPANDED_BYTES,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(
            fs::read(dest.join("one, folder/note.txt")).unwrap(),
            b"alpha body"
        );
        assert_eq!(
            fs::read(dest.join("日本語/note.txt")).unwrap(),
            b"beta body unicode"
        );
        let out_zone_a = format!(
            "{}:Zone.Identifier",
            dest.join("one, folder/note.txt").to_str().unwrap()
        );
        let out_zone_b = format!(
            "{}:Zone.Identifier",
            dest.join("日本語/note.txt").to_str().unwrap()
        );
        assert_eq!(fs::read(&out_zone_a).unwrap(), zone_data);
        assert_eq!(fs::read(&out_zone_b).unwrap(), zone_data);

        // .jar destination is rejected for archive creation (read-only).
        let jar_out = dir.path().join("readonly.jar");
        assert!(
            create_archive_local(
                &[(a_file.to_str().unwrap().to_owned(), "note.txt".to_owned())],
                jar_out.to_str().unwrap(),
                &AtomicBool::new(false),
            )
            .is_err()
        );
        assert!(!jar_out.exists());

        // Mixed-case shared parent folder and out-of-order explicit dir marker extract cleanly.
        let mixed_zip = dir.path().join("mixed.zip");
        fs::write(
            &mixed_zip,
            make_raw_zip(&[
                ("Docs/a.txt", b"first", 0x0800, 0x0014, 0x20),
                ("docs/b.txt", b"second", 0x0800, 0x0014, 0x20),
                ("docs/", b"", 0x0800, 0x0014, 0x10),
            ]),
        )
        .unwrap();
        let mixed_dest = dir.path().join("mixed_out");
        extract_archive_local_with_exe(
            worker_exe(),
            mixed_zip.to_str().unwrap(),
            None,
            &[0, 1, 2],
            mixed_dest.to_str().unwrap(),
            MAX_JOB_EXPANDED_BYTES,
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(fs::read(mixed_dest.join("Docs/a.txt")).unwrap(), b"first");
        assert_eq!(fs::read(mixed_dest.join("Docs/b.txt")).unwrap(), b"second");

        // macOS/Darwin (made_os = 19) POSIX symlink entry is rejected cleanly.
        let darwin_zip = dir.path().join("darwin_link.zip");
        fs::write(
            &darwin_zip,
            make_raw_zip(&[("evil", b"/etc/hosts", 0x0800, 0x1314, 0o120_777u32 << 16)]),
        )
        .unwrap();
        let darwin_dest = dir.path().join("darwin_out");
        assert!(
            extract_archive_local_with_exe(
                worker_exe(),
                darwin_zip.to_str().unwrap(),
                None,
                &[0],
                darwin_dest.to_str().unwrap(),
                MAX_JOB_EXPANDED_BYTES,
                &AtomicBool::new(false),
            )
            .is_err()
        );
        assert!(!darwin_dest.exists());
    }
}
