//! Real child-process integration test for `ffinder.exe mcp` over stdio pipes.
//! Uses strictly disposable temp fixtures; never touches real user files,
//! `%LOCALAPPDATA%\FFinder`, or the user's own background service.

#[cfg(windows)]
mod common;

#[cfg(windows)]
mod windows_tests {
    use super::common::Host;
    use ffinder_ipc::{IpcRequest, IpcResponse, NamedPipeName};
    use serde_json::{Value, json};
    use std::fs;
    use std::io::{BufRead, BufReader, Write};
    use std::path::Path;
    use std::process::{Child, ChildStdin, ChildStdout, Command, Stdio};

    fn exe() -> &'static Path {
        Path::new(env!("CARGO_BIN_EXE_ffinder"))
    }

    fn strip_verbatim(p: &Path) -> String {
        let canon = fs::canonicalize(p).unwrap();
        let s = canon.to_string_lossy();
        s.strip_prefix(r"\\?\").unwrap_or(&s).to_owned()
    }

    fn make_minimal_pdf(text: &str) -> Vec<u8> {
        let stream = format!("BT /F1 12 Tf 10 10 Td ({text}) Tj ET\n");
        let mut pdf = Vec::new();
        let mut off = [0usize; 5];
        pdf.extend_from_slice(b"%PDF-1.4\n");
        off[1] = pdf.len();
        pdf.extend_from_slice(b"1 0 obj\n<< /Type /Catalog /Pages 2 0 R >>\nendobj\n");
        off[2] = pdf.len();
        pdf.extend_from_slice(b"2 0 obj\n<< /Type /Pages /Kids [ 3 0 R ] /Count 1 >>\nendobj\n");
        off[3] = pdf.len();
        pdf.extend_from_slice(
            b"3 0 obj\n<< /Type /Page /Parent 2 0 R /MediaBox [0 0 200 200] /Contents 4 0 R >>\nendobj\n",
        );
        off[4] = pdf.len();
        pdf.extend_from_slice(
            format!(
                "4 0 obj\n<< /Length {} >>\nstream\n{stream}endstream\nendobj\n",
                stream.len()
            )
            .as_bytes(),
        );
        let xref = pdf.len();
        pdf.extend_from_slice(b"xref\n0 5\n0000000000 65535 f \n");
        for o in &off[1..] {
            pdf.extend_from_slice(format!("{o:010} 00000 n \n").as_bytes());
        }
        pdf.extend_from_slice(
            format!("trailer\n<< /Size 5 /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n").as_bytes(),
        );
        pdf
    }

    fn make_minimal_zip(member: &str, data: &[u8]) -> Vec<u8> {
        let mut out = Vec::new();
        let name = member.as_bytes();
        let crc = crc32fast::hash(data);
        let len = data.len() as u32;
        // Local file header
        out.extend_from_slice(&0x0403_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0x0800u16.to_le_bytes()); // UTF-8
        out.extend_from_slice(&0u16.to_le_bytes()); // Stored
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(name);
        out.extend_from_slice(data);
        // Central directory header
        let cd_off = out.len() as u32;
        out.extend_from_slice(&0x0201_4b50u32.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&20u16.to_le_bytes());
        out.extend_from_slice(&0x0800u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&crc.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&len.to_le_bytes());
        out.extend_from_slice(&(name.len() as u16).to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(&0u32.to_le_bytes());
        out.extend_from_slice(name);
        let cd_size = out.len() as u32 - cd_off;
        // End of central directory
        out.extend_from_slice(&0x0605_4b50u32.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&1u16.to_le_bytes());
        out.extend_from_slice(&cd_size.to_le_bytes());
        out.extend_from_slice(&cd_off.to_le_bytes());
        out.extend_from_slice(&0u16.to_le_bytes());
        out
    }

    fn spawn_mcp(args: &[&str]) -> (Child, ChildStdin, BufReader<ChildStdout>) {
        let mut child = Command::new(exe())
            .arg("mcp")
            .args(args)
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::piped())
            .spawn()
            .unwrap();
        let stdin = child.stdin.take().unwrap();
        let stdout = BufReader::new(child.stdout.take().unwrap());
        (child, stdin, stdout)
    }

    fn call(stdin: &mut ChildStdin, stdout: &mut BufReader<ChildStdout>, msg: Value) -> Value {
        let mut line = serde_json::to_string(&msg).unwrap();
        line.push('\n');
        stdin.write_all(line.as_bytes()).unwrap();
        stdin.flush().unwrap();
        let mut reply = String::new();
        let n = stdout.read_line(&mut reply).unwrap();
        assert!(n > 0, "unexpected EOF from ffinder mcp");
        serde_json::from_str(&reply).unwrap()
    }

    #[test]
    fn invalid_roots_fail_fast_with_empty_stdout() {
        let dir = tempfile::tempdir().unwrap();
        let missing = dir.path().join("does-not-exist");
        let out = Command::new(exe())
            .args(["mcp", "--root", missing.to_str().unwrap()])
            .output()
            .unwrap();
        assert_eq!(out.status.code(), Some(2));
        assert!(out.stdout.is_empty());

        // Junction root must be rejected.
        let real = dir.path().join("real");
        let junc = dir.path().join("junc");
        fs::create_dir(&real).unwrap();
        let made = Command::new("cmd")
            .args(["/c", "mklink", "/J"])
            .args([&junc, &real])
            .output()
            .unwrap();
        assert!(made.status.success());
        let j_out = Command::new(exe())
            .args(["mcp", "--root", junc.to_str().unwrap()])
            .output()
            .unwrap();
        assert_eq!(j_out.status.code(), Some(2));
        assert!(j_out.stdout.is_empty());

        // Private FFinder data path must be rejected (without reading/writing it).
        if let Ok(local) = std::env::var("LOCALAPPDATA") {
            let priv_dir = Path::new(&local).join("FFinder");
            if priv_dir.is_dir() {
                let p_out = Command::new(exe())
                    .args(["mcp", "--root", priv_dir.to_str().unwrap()])
                    .output()
                    .unwrap();
                assert_eq!(p_out.status.code(), Some(2));
                assert!(p_out.stdout.is_empty());
            }
        }
    }

    #[test]
    fn real_mcp_stdio_round_trip_content_pdf_archive_and_scope() {
        let dir = tempfile::tempdir().unwrap();
        let in_root = dir.path().join("in");
        let out_root = dir.path().join("out");
        fs::create_dir(&in_root).unwrap();
        fs::create_dir(&out_root).unwrap();

        let txt = in_root.join("notes.txt");
        fs::write(&txt, "first line\nffinder mcp marker\n").unwrap();
        let pdf = in_root.join("memo.pdf");
        fs::write(&pdf, make_minimal_pdf("ffinder pdf marker")).unwrap();
        let zip_in = in_root.join("pack.zip");
        fs::write(&zip_in, make_minimal_zip("hello.txt", b"world")).unwrap();

        let out_txt = out_root.join("secret.txt");
        fs::write(&out_txt, "ffinder mcp marker outside").unwrap();
        let out_zip = out_root.join("secret.zip");
        fs::write(&out_zip, make_minimal_zip("nope.txt", b"nope")).unwrap();

        let in_root_s = strip_verbatim(&in_root);
        let txt_s = strip_verbatim(&txt);
        let pdf_s = strip_verbatim(&pdf);
        let zip_in_s = strip_verbatim(&zip_in);
        let out_txt_s = strip_verbatim(&out_txt);
        let out_zip_s = strip_verbatim(&out_zip);

        // Use a non-existent pipe name so tests never touch a real running service.
        let (mut child, mut stdin, mut stdout) = spawn_mcp(&[
            "--root",
            &in_root_s,
            "--allow-content",
            "--allow-archives",
            "--pipe",
            "ffinder-mcp-test-nonexistent-pipe",
        ]);

        let init = call(
            &mut stdin,
            &mut stdout,
            json!({"jsonrpc":"2.0","id":1,"method":"initialize","params":{"protocolVersion":"2025-06-18"}}),
        );
        assert_eq!(init["result"]["protocolVersion"], "2025-06-18");
        assert_eq!(init["result"]["serverInfo"]["name"], "ffinder");
        assert_eq!(
            init["result"]["serverInfo"]["version"],
            ffinder_app::VERSION
        );

        // Notification emits no reply.
        stdin
            .write_all(b"{\"jsonrpc\":\"2.0\",\"method\":\"notifications/initialized\"}\n")
            .unwrap();
        stdin.flush().unwrap();

        let ping = call(
            &mut stdin,
            &mut stdout,
            json!({"jsonrpc":"2.0","id":2,"method":"ping"}),
        );
        assert_eq!(ping["id"], 2);

        let list = call(
            &mut stdin,
            &mut stdout,
            json!({"jsonrpc":"2.0","id":3,"method":"tools/list"}),
        );
        let names: Vec<&str> = list["result"]["tools"]
            .as_array()
            .unwrap()
            .iter()
            .map(|t| t["name"].as_str().unwrap())
            .collect();
        assert_eq!(
            names,
            vec![
                "index_status",
                "list_roots",
                "search_files",
                "search_content",
                "inspect_archive"
            ]
        );

        // Disabled tag tool fails closed.
        let tag_err = call(
            &mut stdin,
            &mut stdout,
            json!({"jsonrpc":"2.0","id":4,"method":"tools/call","params":{"name":"list_tags","arguments":{}}}),
        );
        assert_eq!(tag_err["result"]["isError"], true);

        // Offline service returns actionable error (never auto-spawns service).
        let status_err = call(
            &mut stdin,
            &mut stdout,
            json!({"jsonrpc":"2.0","id":5,"method":"tools/call","params":{"name":"index_status","arguments":{}}}),
        );
        assert_eq!(status_err["result"]["isError"], true);

        // In-root plain text + Low-IL PDF extraction work.
        let content_ok = call(
            &mut stdin,
            &mut stdout,
            json!({"jsonrpc":"2.0","id":6,"method":"tools/call","params":{"name":"search_content","arguments":{"needle":"marker","paths":[txt_s, pdf_s]}}}),
        );
        assert_eq!(content_ok["result"]["isError"], false, "{content_ok}");
        let hits = content_ok["result"]["structuredContent"]["hits"]
            .as_array()
            .unwrap();
        assert_eq!(hits.len(), 2, "expected text + pdf hits: {content_ok}");

        // Out-of-root file denied.
        let content_out = call(
            &mut stdin,
            &mut stdout,
            json!({"jsonrpc":"2.0","id":7,"method":"tools/call","params":{"name":"search_content","arguments":{"needle":"marker","paths":[out_txt_s]}}}),
        );
        assert_eq!(content_out["result"]["isError"], true);

        // In-root ZIP inspected via Low-IL streaming worker without creating files.
        let arch_ok = call(
            &mut stdin,
            &mut stdout,
            json!({"jsonrpc":"2.0","id":8,"method":"tools/call","params":{"name":"inspect_archive","arguments":{"path":zip_in_s}}}),
        );
        assert_eq!(arch_ok["result"]["isError"], false, "{arch_ok}");
        assert_eq!(
            arch_ok["result"]["structuredContent"]["members"][0]["name"],
            "hello.txt"
        );
        assert_eq!(fs::read_dir(&in_root).unwrap().count(), 3);

        // Out-of-root ZIP denied.
        let arch_out = call(
            &mut stdin,
            &mut stdout,
            json!({"jsonrpc":"2.0","id":9,"method":"tools/call","params":{"name":"inspect_archive","arguments":{"path":out_zip_s}}}),
        );
        assert_eq!(arch_out["result"]["isError"], true);

        // Clean EOF exits 0.
        drop(stdin);
        let status = child.wait().unwrap();
        assert_eq!(status.code(), Some(0));
    }

    /// Invented rows once hid that the real service answers with `/`, so
    /// every result was dropped.
    #[test]
    fn a_real_index_answers_through_mcp_within_the_root() {
        let profile = tempfile::tempdir().unwrap();
        let base = strip_verbatim(profile.path());
        let (root, other) = (format!(r"{base}\work\notes"), format!(r"{base}\work\other"));
        fs::create_dir_all(&root).unwrap();
        fs::create_dir_all(&other).unwrap();
        let wanted = format!(r"{root}\plan.txt");
        fs::write(&wanted, "blue marker").unwrap();
        // More matches outside the root than one call looks at.
        for i in 0..2_100 {
            fs::write(format!(r"{other}\{i}.txt"), "").unwrap();
        }
        let pipe = NamedPipeName::new(format!("ffinder-mcp-{}", std::process::id())).unwrap();
        let host = Host::start(profile.path(), &pipe);
        let reply = host.request(IpcRequest::FolderSetup {
            paths: vec![format!(r"{base}\work")],
            exclusions: vec![],
        });
        assert!(!matches!(reply, IpcResponse::Error { .. }), "{reply:?}");

        let (mut child, mut stdin, mut stdout) =
            spawn_mcp(&["--root", &root, "--allow-content", "--pipe", pipe.segment()]);
        let mut tool = |name: &str, arguments: Value| {
            let reply = call(
                &mut stdin,
                &mut stdout,
                json!({"jsonrpc":"2.0","id":1,"method":"tools/call","params":{"name":name,"arguments":arguments}}),
            );
            assert_eq!(reply["result"]["isError"], false, "{reply}");
            reply["result"]["structuredContent"].clone()
        };
        let deadline = std::time::Instant::now() + std::time::Duration::from_secs(20);
        let found = loop {
            let found = tool("search_files", json!({"query": "ext:txt"}));
            if found["total_returned"] != 0 || std::time::Instant::now() > deadline {
                break found;
            }
            // Before the first scan ends, nothing is found. The client must know why.
            assert!(found["stale_warning"].is_string(), "{found}");
            std::thread::sleep(std::time::Duration::from_millis(50));
        };
        assert_eq!(found["items"][0]["path"], wanted, "{found}");
        assert_eq!(found["total_returned"], 1);
        assert_eq!(found["truncated"], false);

        let content = tool(
            "search_content",
            json!({"needle": "blue marker", "query": "ext:txt"}),
        );
        assert_eq!(content["hits"][0]["path"], wanted, "{content}");
        assert_eq!(content["truncated"], false);

        // An empty query lists the root, as in the window.
        let all = tool("search_files", json!({"query": ""}));
        assert!(all.to_string().contains("plan.txt"), "{all}");
        assert!(!all.to_string().contains("other"), "{all}");
        while tool("search_files", json!({"query": "plan"}))["stale_warning"].is_string() {
            assert!(
                std::time::Instant::now() < deadline,
                "the warning never ends"
            );
            std::thread::sleep(std::time::Duration::from_millis(50));
        }

        drop(stdin);
        assert!(child.wait().unwrap().success());
        host.shutdown();
    }
}
