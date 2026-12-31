//! Serve only the viewer, generated bindings and sample project on loopback.
#![forbid(unsafe_code)]

use ardor_cad::{Overrides, mechanics::AssemblySession};
use serde_json::{Value, json};
use std::{
    env, fs,
    io::{BufRead, BufReader, Read, Write},
    net::TcpListener,
    path::{Path, PathBuf},
    process::{Command, ExitCode},
    sync::mpsc,
    time::Duration,
};

fn project(dir: &str, names: &[&str]) -> Value {
    let mut files = json!({});
    for name in names {
        files[name] = fs::read_to_string(Path::new(dir).join(name))
            .unwrap()
            .into();
    }
    json!({ "entry": "main.asm", "files": files })
}

// Use the native filesystem API as the oracle for the in-memory worker.
fn reference() -> Value {
    fn frame(session: &AssemblySession) -> Value {
        let state = session.state();
        let scene = session.scene().unwrap();
        json!({
            "transforms": scene.transforms, "size_mm": state.size_mm,
            "solids": state.solids, "volume_mm3": state.volume_mm3,
            "diagnostics": scene.diagnostics, "checks": scene.checks,
        })
    }
    let open = |file| AssemblySession::open(Path::new(file), &Overrides::new(), None).unwrap();
    let mut s = open("examples/slider/main.asm");
    let rest = frame(&s);
    let lift = |n| Overrides::from([("lift".into(), n)]);
    s.set_joints(&lift(4.5)).unwrap();
    let moved = frame(&s);
    let state = json!(s.state());
    let mut error = s.set_joints(&lift(31.)).unwrap_err();
    error.file = error.file.and_then(|p| p.file_name().map(PathBuf::from));
    s.set_pose(Some("raised")).unwrap();
    json!({
        "rest": rest, "moved": moved, "state": state, "raised": frame(&s), "invalid": error,
        "xiao": project("examples/xiao", &["main.asm", "carrier.acl", "tray.acl"]),
        "board": frame(&open("examples/xiao/main.asm")),
    })
}

fn main() -> ExitCode {
    let check = env::args().nth(1).as_deref() == Some("--check");
    let root = env::var_os("CARGO_TARGET_DIR")
        .map_or_else(|| PathBuf::from("target"), PathBuf::from)
        .join("web");
    let wasm = fs::read(root.join("ardor_cad_bg.wasm")).expect("build the WASM module first");
    let bindings = fs::read(root.join("ardor_cad.js")).unwrap();
    let slider = project("examples/slider", &["main.asm", "body.acl", "shuttle.part"]).to_string();
    let expected = check.then(|| reference().to_string());
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!("http://{}/", listener.local_addr().unwrap());
    println!("{url}");
    let (tx, rx) = mpsc::channel();
    let serve = move || {
        for mut stream in listener.incoming().flatten() {
            let _ = stream.set_read_timeout(Some(Duration::from_secs(2)));
            let mut line = String::new();
            let mut reader = BufReader::new(&stream).take(8192);
            if reader.read_line(&mut line).is_err() {
                continue;
            }
            let path = line.split_whitespace().nth(1).unwrap_or_default();
            let (mime, bytes): (_, &[u8]) = match path {
                "/" | "/?check" => ("text/html", include_bytes!("index.html")),
                "/viewer.js" => ("text/javascript", include_bytes!("viewer.js")),
                "/client.js" => ("text/javascript", include_bytes!("client.js")),
                "/worker.js" => ("text/javascript", include_bytes!("worker.js")),
                "/ardor_cad.js" => ("text/javascript", &bindings),
                "/ardor_cad_bg.wasm" => ("application/wasm", &wasm),
                "/slider.json" => ("application/json", slider.as_bytes()),
                "/check.js" if check => ("text/javascript", include_bytes!("check.js")),
                "/native.json" if check => {
                    ("application/json", expected.as_ref().unwrap().as_bytes())
                }
                p if check && p.starts_with("/result/") => {
                    let _ = tx.send(p.to_owned());
                    break;
                }
                _ => {
                    let _ =
                        stream.write_all(b"HTTP/1.1 404 Not Found\r\nConnection: close\r\n\r\n");
                    continue;
                }
            };
            let _ = write!(stream, "HTTP/1.1 200 OK\r\nContent-Type: {mime}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n", bytes.len())
                .and_then(|_| stream.write_all(bytes));
        }
    };
    if !check {
        serve();
        return ExitCode::SUCCESS;
    }
    std::thread::spawn(serve);
    let profile = tempfile::tempdir().unwrap();
    let mut browser = Command::new(env::var_os("CHROME").unwrap_or_else(|| "google-chrome".into()))
        .args([
            "--headless",
            "--no-first-run",
            "--disable-background-networking",
        ])
        .arg(format!("--user-data-dir={}", profile.path().display()))
        .arg(format!("{url}?check"))
        .spawn()
        .expect("set CHROME to your Chromium executable");
    let result = rx.recv_timeout(Duration::from_secs(90));
    let _ = browser.kill();
    let _ = browser.wait();
    match result {
        Ok(report) if report.starts_with("/result/pass/") => {
            println!(
                "Native and browser sessions agree. WASM bytes {}",
                report.trim_start_matches("/result/pass/")
            );
            ExitCode::SUCCESS
        }
        error => {
            eprintln!("Browser check failed {error:?}");
            ExitCode::FAILURE
        }
    }
}
