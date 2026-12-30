#![cfg(windows)]

use ffinder_app::extract::{OPCODE_DOCUMENT, WORKER_ARG, WORKER_DEADLINE, run_restricted_worker};
use std::io::{Cursor, Write};
use std::process::{Command, Stdio};
use std::sync::atomic::AtomicBool;
use std::time::Duration;

fn worker_exe() -> std::path::PathBuf {
    std::path::PathBuf::from(env!("CARGO_BIN_EXE_ffinder"))
}

fn make_zip(entries: &[(&str, &[u8])]) -> Vec<u8> {
    let mut cursor = Cursor::new(Vec::new());
    {
        let mut zip = zip::ZipWriter::new(&mut cursor);
        let opts = zip::write::SimpleFileOptions::default();
        for (name, body) in entries {
            zip.start_file(*name, opts).unwrap();
            zip.write_all(body).unwrap();
        }
        zip.finish().unwrap();
    }
    cursor.into_inner()
}

#[test]
fn direct_worker_launch_without_pipe_fails_closed() {
    let status = Command::new(worker_exe())
        .arg(WORKER_ARG)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .status()
        .unwrap();
    assert!(!status.success(), "worker without pipes must fail closed");
}

#[test]
fn restricted_worker_extracts_valid_and_isolates_failures() {
    let cancel = AtomicBool::new(false);
    let exe = worker_exe();
    let encode = |ext: &str, data: &[u8]| {
        let mut out = Vec::new();
        out.push(OPCODE_DOCUMENT);
        out.extend_from_slice(&(ext.len() as u32).to_le_bytes());
        out.extend_from_slice(ext.as_bytes());
        out.extend_from_slice(&(data.len() as u32).to_le_bytes());
        out.extend_from_slice(data);
        out
    };
    let good_docx = make_zip(&[(
        "word/document.xml",
        br#"<w:document><w:p><w:t>needle phrase</w:t></w:p></w:document>"#,
    )]);
    let reply = run_restricted_worker(&exe, &encode("docx", &good_docx), WORKER_DEADLINE, &cancel)
        .expect("restricted worker should succeed");
    assert_eq!(reply[0], 0, "ExtractionStatus::Ok");
    assert!(
        String::from_utf8_lossy(&reply).contains("needle phrase"),
        "expected extracted text in worker reply"
    );

    // Bad input fails gracefully without stopping the next request.
    let bad_reply = run_restricted_worker(
        &exe,
        &encode("pdf", b"broken pdf"),
        WORKER_DEADLINE,
        &cancel,
    )
    .expect("worker handles malformed PDF cleanly");
    assert_eq!(bad_reply[0], 2, "ExtractionStatus::Malformed");

    // Pre-cancelled extraction never spawns or accepts output.
    let pre_cancel = AtomicBool::new(true);
    let err = run_restricted_worker(
        &exe,
        &encode("docx", &good_docx),
        WORKER_DEADLINE,
        &pre_cancel,
    )
    .unwrap_err();
    assert_eq!(err.0, ffinder_gui::ExtractionStatus::TimedOut);

    // Next good input still succeeds cleanly (and zero-timeout hits TimedOut).
    let next_reply =
        run_restricted_worker(&exe, &encode("docx", &good_docx), WORKER_DEADLINE, &cancel)
            .expect("next document succeeds after error and cancel");
    assert_eq!(next_reply[0], 0);
    let timed = run_restricted_worker(&exe, &encode("docx", &good_docx), Duration::ZERO, &cancel);
    assert_eq!(
        timed.unwrap_err().0,
        ffinder_gui::ExtractionStatus::TimedOut
    );
}
