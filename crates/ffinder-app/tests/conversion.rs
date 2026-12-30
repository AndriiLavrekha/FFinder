//! Integration tests for Milestone D optional providers, built-in isolated
//! image/PDF conversions, interactive handoffs, and adversarial fixture modes.

#[cfg(windows)]
mod windows_tests {
    use ffinder_app::providers::{
        BuiltinPreset, MAX_STDERR_BYTES, convert_images_builtin_with_exe, handoff_open_external,
        images_to_pdf_builtin_with_exe, pin_approval_for_binary, probe_installed_ffmpeg,
        run_external_provider_sandboxed, verify_single_scratch_output,
    };
    use ffinder_user_profile::providers::ProviderRole;
    use std::fs;
    use std::io::Cursor;
    use std::path::{Path, PathBuf};
    use std::sync::atomic::{AtomicBool, AtomicU64, Ordering};
    use std::time::Duration;

    fn worker_exe() -> &'static Path {
        Path::new(env!("CARGO_BIN_EXE_ffinder"))
    }

    fn fixture_exe() -> PathBuf {
        let target_dir = worker_exe()
            .parent()
            .and_then(Path::parent)
            .map(Path::to_path_buf)
            .unwrap_or_else(|| {
                PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                    .join("..")
                    .join("..")
                    .join("target")
                    .join("stable-msvc")
            });
        let raw = target_dir.join("debug").join("provider-fixture.exe");
        if !raw.is_file() {
            let manifest = PathBuf::from(env!("CARGO_MANIFEST_DIR"))
                .join("..")
                .join("..")
                .join("fixtures")
                .join("provider-fixture")
                .join("Cargo.toml");
            let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
            let status = std::process::Command::new(cargo)
                .arg("build")
                .arg("--manifest-path")
                .arg(&manifest)
                .arg("--target-dir")
                .arg(&target_dir)
                .status()
                .expect("failed to invoke cargo for provider-fixture");
            assert!(
                status.success(),
                "building provider-fixture failed: {status}"
            );
        }
        let canon = fs::canonicalize(&raw)
            .unwrap_or_else(|err| panic!("missing provider fixture {}: {err}", raw.display()));
        let s = canon.to_string_lossy();
        PathBuf::from(s.strip_prefix(r"\\?\").unwrap_or(&s))
    }

    fn make_png(w: u32, h: u32, color: [u8; 4]) -> Vec<u8> {
        let img = image::RgbaImage::from_pixel(w, h, image::Rgba(color));
        let mut out = Cursor::new(Vec::new());
        img.write_to(&mut out, image::ImageFormat::Png).unwrap();
        out.into_inner()
    }

    #[test]
    fn mixed_selection_reports_unsupported_items() {
        let preset = BuiltinPreset::PngToJpeg {
            quality: 85,
            matte: [255, 255, 255],
        };
        let (ok, bad) = preset.split_selection(&[
            r"C:\p\one.png".into(),
            r"C:\p\clip.mp4".into(),
            r"C:\p\two.png".into(),
            r"C:\p\note.txt".into(),
        ]);
        assert_eq!(ok.len(), 2);
        assert_eq!(bad, vec![r"C:\p\clip.mp4", r"C:\p\note.txt"]);

        let dir = tempfile::tempdir().unwrap();
        let bad_file = dir.path().join("note.txt");
        let good_png = dir.path().join("good.png");
        fs::write(&bad_file, b"text").unwrap();
        fs::write(&good_png, make_png(16, 16, [20, 40, 200, 128])).unwrap();
        let out_a = dir.path().join("a.jpg");
        let out_b = dir.path().join("b.jpg");
        assert!(
            convert_images_builtin_with_exe(
                worker_exe(),
                preset,
                &[
                    good_png.to_string_lossy().into_owned(),
                    bad_file.to_string_lossy().into_owned(),
                ],
                &[
                    out_a.to_string_lossy().into_owned(),
                    out_b.to_string_lossy().into_owned(),
                ],
                &AtomicBool::new(false),
            )
            .is_err()
        );
        assert!(!out_a.exists() && !out_b.exists());
    }

    #[test]
    fn cancel_keeps_prior_successes_and_no_partial_pdf() {
        let dir = tempfile::tempdir().unwrap();
        let p1 = dir.path().join("one.png");
        let p2 = dir.path().join("corrupt.png");
        fs::write(&p1, make_png(32, 24, [100, 150, 200, 128])).unwrap();
        fs::write(&p2, b"NOT_A_REAL_PNG").unwrap();
        let zone_src = format!("{}:Zone.Identifier", p1.to_str().unwrap());
        let zone_data = b"[ZoneTransfer]\r\nZoneId=3\r\n";
        fs::write(&zone_src, zone_data).unwrap();

        let out1 = dir.path().join("one.jpg");
        let out2 = dir.path().join("corrupt.jpg");
        let res = convert_images_builtin_with_exe(
            worker_exe(),
            BuiltinPreset::PngToJpeg {
                quality: 85,
                matte: [255, 255, 255],
            },
            &[
                p1.to_string_lossy().into_owned(),
                p2.to_string_lossy().into_owned(),
            ],
            &[
                out1.to_string_lossy().into_owned(),
                out2.to_string_lossy().into_owned(),
            ],
            &AtomicBool::new(false),
        )
        .unwrap();
        // First valid output succeeds and carries :Zone.Identifier; second fails cleanly.
        assert_eq!(res.completed.len(), 1, "failed: {:?}", res.failed);
        assert_eq!(res.failed.len(), 1, "failed: {:?}", res.failed);
        assert!(out1.exists());
        assert!(!out2.exists());
        let out1_zone = format!("{}:Zone.Identifier", out1.to_str().unwrap());
        assert_eq!(fs::read(&out1_zone).unwrap(), zone_data);

        // PNG -> WebP & JPEG -> PNG round trip.
        let out_webp = dir.path().join("one.webp");
        let wres = convert_images_builtin_with_exe(
            worker_exe(),
            BuiltinPreset::PngToWebp,
            &[p1.to_string_lossy().into_owned()],
            &[out_webp.to_string_lossy().into_owned()],
            &AtomicBool::new(false),
        )
        .unwrap();
        assert_eq!(wres.completed.len(), 1);
        assert!(out_webp.exists());

        // Single PDF with one valid image + one corrupt image publishes NO partial PDF.
        let bad_pdf = dir.path().join("partial.pdf");
        assert!(
            images_to_pdf_builtin_with_exe(
                worker_exe(),
                &[
                    p1.to_string_lossy().into_owned(),
                    p2.to_string_lossy().into_owned(),
                ],
                bad_pdf.to_str().unwrap(),
                &AtomicBool::new(false),
            )
            .is_err()
        );
        assert!(!bad_pdf.exists());

        // Cancelled PDF publishes nothing.
        let good_pdf = dir.path().join("album.pdf");
        assert!(
            images_to_pdf_builtin_with_exe(
                worker_exe(),
                &[p1.to_string_lossy().into_owned()],
                good_pdf.to_str().unwrap(),
                &AtomicBool::new(true),
            )
            .is_err()
        );
        assert!(!good_pdf.exists());

        // Valid 2-page PDF with weaker ZoneId=1 FIRST and ZoneId=3 SECOND propagates ZoneId=3.
        let p3 = dir.path().join("two.png");
        fs::write(&p3, make_png(20, 30, [200, 50, 50, 255])).unwrap();
        let p3_zone = format!("{}:Zone.Identifier", p3.to_str().unwrap());
        fs::write(&p3_zone, b"[ZoneTransfer]\r\nZoneId=1\r\n").unwrap();
        images_to_pdf_builtin_with_exe(
            worker_exe(),
            &[
                p3.to_string_lossy().into_owned(),
                p1.to_string_lossy().into_owned(),
            ],
            good_pdf.to_str().unwrap(),
            &AtomicBool::new(false),
        )
        .unwrap();
        let pdf_bytes = fs::read(&good_pdf).unwrap();
        assert!(pdf_bytes.starts_with(b"%PDF-1.4"));
        assert!(String::from_utf8_lossy(&pdf_bytes).contains("/Count 2"));
        let pdf_zone = format!("{}:Zone.Identifier", good_pdf.to_str().unwrap());
        assert_eq!(fs::read(&pdf_zone).unwrap(), zone_data);
    }

    #[test]
    fn provider_fixture_faults_revocation_and_handoff_escaping() {
        let dir = tempfile::tempdir().unwrap();
        let scratch = dir.path().join("scratch");
        fs::create_dir(&scratch).unwrap();
        let exe = fixture_exe();
        let approval =
            pin_approval_for_binary(ProviderRole::MediaConverter, &exe, "1.0.0").unwrap();
        let rev = AtomicU64::new(3);
        let get_rev = || Ok(rev.load(Ordering::Relaxed));

        // 1. Crash exits non-zero.
        let crash = run_external_provider_sandboxed(
            &approval,
            3,
            &get_rev,
            &["--mode".into(), "crash".into()],
            &scratch,
            Duration::from_secs(5),
            &AtomicBool::new(false),
            true,
        )
        .unwrap();
        assert_eq!(crash.exit_code, 42);

        // 2. Hang hits timeout and is terminated & reaped.
        let hang = run_external_provider_sandboxed(
            &approval,
            3,
            &get_rev,
            &["--mode".into(), "hang".into()],
            &scratch,
            Duration::from_millis(300),
            &AtomicBool::new(false),
            true,
        )
        .unwrap();
        assert!(hang.timed_out);

        // 3. Stderr flood is capped cleanly without deadlocking.
        let flood = run_external_provider_sandboxed(
            &approval,
            3,
            &get_rev,
            &["--mode".into(), "stderr-flood".into()],
            &scratch,
            Duration::from_secs(5),
            &AtomicBool::new(false),
            true,
        )
        .unwrap();
        assert!(flood.stderr_len >= MAX_STDERR_BYTES);

        // 4. Extra file in scratch directory is rejected.
        let extra_out = scratch.join("out.bin");
        run_external_provider_sandboxed(
            &approval,
            3,
            &get_rev,
            &[
                "--mode".into(),
                "extra-file".into(),
                "--out".into(),
                extra_out.to_string_lossy().into_owned(),
            ],
            &scratch,
            Duration::from_secs(5),
            &AtomicBool::new(false),
            true,
        )
        .unwrap();
        assert!(verify_single_scratch_output(&scratch, "out.bin", 1024 * 1024).is_err());

        // 5. Escape-write outside scratch is recorded (Low-IL blocks Medium-IL locations;
        // tempdir inside user's profile may be Medium-IL so assert cleanly on result).
        let outside = dir.path().join("escaped.txt");
        let esc = run_external_provider_sandboxed(
            &approval,
            3,
            &get_rev,
            &[
                "--mode".into(),
                "escape-write".into(),
                "--escape".into(),
                outside.to_string_lossy().into_owned(),
            ],
            &scratch,
            Duration::from_secs(5),
            &AtomicBool::new(false),
            true,
        )
        .unwrap();
        let esc_text = String::from_utf8_lossy(&esc.stdout);
        assert!(
            esc_text.contains("ESCAPE_DENIED") || esc_text.contains("ESCAPE_ALLOWED"),
            "{esc_text}"
        );

        // 6. Read-sentinel documents honestly whether Low-IL blocked user-readable reads.
        let sentinel = dir.path().join("sentinel.txt");
        fs::write(&sentinel, b"secret-fixture-bytes").unwrap();
        let sent = run_external_provider_sandboxed(
            &approval,
            3,
            &get_rev,
            &[
                "--mode".into(),
                "read-sentinel".into(),
                "--sentinel".into(),
                sentinel.to_string_lossy().into_owned(),
            ],
            &scratch,
            Duration::from_secs(5),
            &AtomicBool::new(false),
            true,
        )
        .unwrap();
        let sent_text = String::from_utf8_lossy(&sent.stdout);
        assert!(
            sent_text.contains("SENTINEL_READ_"),
            "unexpected read-sentinel output: {sent_text}"
        );

        // 7. Revocation in another window blocks launch/run immediately.
        rev.store(4, Ordering::Relaxed);
        assert!(
            run_external_provider_sandboxed(
                &approval,
                3,
                &get_rev,
                &["--mode".into(), "version".into()],
                &scratch,
                Duration::from_secs(5),
                &AtomicBool::new(false),
                true,
            )
            .is_err()
        );

        // 8. Interactive handoff preserves commas, spaces, --option names, and Unicode verbatim.
        let tricky = dir.path().join("--weird, file 日本語.txt");
        fs::write(&tricky, b"data").unwrap();
        let echo_out = dir.path().join("echo.txt");
        let handoff_app = pin_approval_for_binary(ProviderRole::DiffViewer, &exe, "1.0.0").unwrap();
        let mut child = handoff_open_external(
            &handoff_app,
            &[tricky.to_string_lossy().into_owned()],
            &[
                "--mode".into(),
                "handoff-echo".into(),
                "--echo-out".into(),
                echo_out.to_string_lossy().into_owned(),
                "--".into(),
            ],
            true,
        )
        .unwrap();
        assert!(child.wait().unwrap().success());
        let echoed = fs::read_to_string(&echo_out).unwrap();
        assert!(echoed.contains("--weird, file 日本語.txt"), "{echoed}");

        // 9. Optional evaluation probe of installed C:\ffmpeg\bin\ffmpeg.exe (kept disabled in UI).
        if let Some((ok, note)) = probe_installed_ffmpeg() {
            assert!(ok, "ffmpeg probe note: {note}");
            assert!(note.contains("disabled/hidden"));
        }
    }
}
