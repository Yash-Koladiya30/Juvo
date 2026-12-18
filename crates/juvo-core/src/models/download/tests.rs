use super::*;
use crate::models::manifest::ModelRole;
use crate::settings::HardwareTier;
use std::io::{BufRead, BufReader};
use std::net::TcpListener;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

/// Minimal HTTP/1.1 file server with Range support. Returns base URL and a
/// request counter. `ignore_range` makes it answer 200 to range requests.
fn serve(body: Vec<u8>, ignore_range: bool) -> (String, Arc<AtomicUsize>) {
    serve_at_most(body, ignore_range, usize::MAX)
}

/// Like [`serve`], but drops every connection after `limit` bytes.
fn serve_at_most(body: Vec<u8>, ignore_range: bool, limit: usize) -> (String, Arc<AtomicUsize>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let addr = listener.local_addr().unwrap();
    let hits = Arc::new(AtomicUsize::new(0));
    let h = hits.clone();
    std::thread::spawn(move || {
        for stream in listener.incoming() {
            let Ok(mut stream) = stream else { continue };
            h.fetch_add(1, Ordering::SeqCst);
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut range_start = 0usize;
            loop {
                let mut line = String::new();
                if reader.read_line(&mut line).unwrap_or(0) == 0 || line == "\r\n" {
                    break;
                }
                if let Some(r) = line.to_ascii_lowercase().strip_prefix("range: bytes=") {
                    range_start = r.trim().trim_end_matches('-').parse().unwrap_or(0);
                }
            }
            let (status, start) = if range_start > 0 && !ignore_range {
                ("206 Partial Content", range_start)
            } else {
                ("200 OK", 0)
            };
            let part = &body[start.min(body.len())..];
            let head = format!(
                "HTTP/1.1 {status}\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
                part.len()
            );
            let _ = stream.write_all(head.as_bytes());
            let _ = stream.write_all(&part[..part.len().min(limit)]);
        }
    });
    (format!("http://127.0.0.1:{}", addr.port()), hits)
}

fn sha(data: &[u8]) -> String {
    hex(&Sha256::digest(data))
}

fn model(url: &str, data: &[u8], sha256: String) -> ModelEntry {
    ModelEntry {
        id: "test-model".into(),
        name: "Test".into(),
        role: ModelRole::Planner,
        license: "MIT".into(),
        default_for: vec![],
        tiers: vec![HardwareTier::T1],
        vision: false,
        context_tokens: None,
        files: vec![ModelFile {
            name: "m.gguf".into(),
            url: format!("{url}/m.gguf"),
            sha256,
            size: data.len() as u64,
            unpack: vec![],
        }],
    }
}

fn data() -> Vec<u8> {
    (0..1_000_000u32).map(|i| (i % 251) as u8).collect()
}

#[test]
fn downloads_and_verifies() {
    let d = data();
    let (url, _) = serve(d.clone(), false);
    let dir = tempfile::tempdir().unwrap();
    let dl = Downloader::new(dir.path(), StopToken::new());
    let m = model(&url, &d, sha(&d));
    assert!(!dl.is_installed(&m));
    let mut last = None;
    dl.download(&m, &mut |p| last = Some(p)).unwrap();
    assert!(dl.is_installed(&m));
    assert_eq!(last.unwrap().downloaded, d.len() as u64);
    assert_eq!(
        std::fs::read(dir.path().join("test-model/m.gguf")).unwrap(),
        d
    );
    assert_eq!(dl.remaining(&m), 0);
    // Already installed: nothing to do.
    dl.download(&m, &mut |_| {}).unwrap();
    dl.remove(&m).unwrap();
    assert!(!dl.is_installed(&m));
}

#[test]
fn resumes_partial_downloads() {
    let d = data();
    let (url, _) = serve(d.clone(), false);
    let dir = tempfile::tempdir().unwrap();
    let dl = Downloader::new(dir.path(), StopToken::new());
    let m = model(&url, &d, sha(&d));
    std::fs::create_dir_all(dir.path().join("test-model")).unwrap();
    std::fs::write(dir.path().join("test-model/m.gguf.part"), &d[..400_000]).unwrap();
    assert_eq!(dl.remaining(&m), 600_000);
    dl.download(&m, &mut |_| {}).unwrap();
    assert_eq!(
        std::fs::read(dir.path().join("test-model/m.gguf")).unwrap(),
        d
    );
}

#[test]
fn dropped_connections_resume_on_their_own() {
    let d = data();
    // Ten connections are needed, more than the attempts allowed without
    // progress: each one that brings data starts the count again.
    let (url, hits) = serve_at_most(d.clone(), false, 100_000);
    let dir = tempfile::tempdir().unwrap();
    let dl = Downloader::new(dir.path(), StopToken::new()).with_retry_delay(Duration::ZERO);
    let m = model(&url, &d, sha(&d));
    dl.download(&m, &mut |_| {}).unwrap();
    assert!(dl.is_installed(&m));
    assert_eq!(hits.load(Ordering::SeqCst), 10);
}

#[test]
fn gives_up_when_no_data_arrives() {
    let d = data();
    let (url, hits) = serve_at_most(d.clone(), false, 0);
    let dir = tempfile::tempdir().unwrap();
    let dl = Downloader::new(dir.path(), StopToken::new()).with_retry_delay(Duration::ZERO);
    let m = model(&url, &d, sha(&d));
    assert!(dl.download(&m, &mut |_| {}).is_err());
    assert_eq!(hits.load(Ordering::SeqCst), MAX_ATTEMPTS as usize);
}

#[test]
fn only_connection_problems_are_retried() {
    let io = |k| DownloadError::Io(io::Error::from(k));
    assert!(io(io::ErrorKind::ConnectionReset).is_transient());
    assert!(io(io::ErrorKind::UnexpectedEof).is_transient());
    assert!(DownloadError::Status(503).is_transient());
    assert!(!io(io::ErrorKind::StorageFull).is_transient());
    assert!(!DownloadError::Status(404).is_transient());
    assert!(!DownloadError::Cancelled.is_transient());
    assert!(!DownloadError::Checksum { file: "f".into() }.is_transient());
}

#[test]
fn restarts_when_server_ignores_range() {
    let d = data();
    let (url, _) = serve(d.clone(), true);
    let dir = tempfile::tempdir().unwrap();
    let dl = Downloader::new(dir.path(), StopToken::new());
    let m = model(&url, &d, sha(&d));
    std::fs::create_dir_all(dir.path().join("test-model")).unwrap();
    std::fs::write(dir.path().join("test-model/m.gguf.part"), &d[..1000]).unwrap();
    dl.download(&m, &mut |_| {}).unwrap();
    assert_eq!(
        std::fs::read(dir.path().join("test-model/m.gguf")).unwrap(),
        d
    );
}

#[test]
fn bad_checksum_deletes_file() {
    let d = data();
    let (url, _) = serve(d.clone(), false);
    let dir = tempfile::tempdir().unwrap();
    let dl = Downloader::new(dir.path(), StopToken::new());
    let m = model(&url, &d, "f".repeat(64));
    assert!(matches!(
        dl.download(&m, &mut |_| {}),
        Err(DownloadError::Checksum { .. })
    ));
    assert!(!dir.path().join("test-model/m.gguf").exists());
    assert!(!dir.path().join("test-model/m.gguf.part").exists());
}

#[test]
fn oversized_response_is_rejected() {
    let d = data();
    let (url, _) = serve(d.clone(), false);
    let dir = tempfile::tempdir().unwrap();
    let dl = Downloader::new(dir.path(), StopToken::new());
    let mut m = model(&url, &d, sha(&d));
    m.files[0].size = 1000;
    assert!(matches!(
        dl.download(&m, &mut |_| {}),
        Err(DownloadError::Size { .. })
    ));
}

#[test]
fn cancel_stops_download() {
    let d = data();
    let (url, _) = serve(d.clone(), false);
    let dir = tempfile::tempdir().unwrap();
    let stop = StopToken::new();
    stop.stop();
    let dl = Downloader::new(dir.path(), stop);
    let m = model(&url, &d, sha(&d));
    assert!(matches!(
        dl.download(&m, &mut |_| {}),
        Err(DownloadError::Cancelled)
    ));
}

#[test]
fn refuses_insecure_urls_and_huge_downloads() {
    let dir = tempfile::tempdir().unwrap();
    let dl = Downloader::new(dir.path(), StopToken::new());
    let mut m = model("http://example.com", b"x", sha(b"x"));
    assert!(matches!(
        dl.download(&m, &mut |_| {}),
        Err(DownloadError::InsecureUrl)
    ));
    m.files[0].url = "https://example.invalid/m".into();
    m.files[0].size = u64::MAX / 2;
    assert!(matches!(
        dl.download(&m, &mut |_| {}),
        Err(DownloadError::DiskSpace { .. })
    ));
}

/// Real HTTPS download through the OS TLS stack. Manual:
/// `JUVO_DL_URL=https://… JUVO_DL_SHA256=… JUVO_DL_SIZE=… cargo test -p juvo-core https_download_smoke -- --ignored`
#[test]
#[ignore = "uses the network; run manually"]
fn https_download_smoke() {
    let url = std::env::var("JUVO_DL_URL").expect("JUVO_DL_URL");
    let sha256 = std::env::var("JUVO_DL_SHA256").expect("JUVO_DL_SHA256");
    let size: u64 = std::env::var("JUVO_DL_SIZE")
        .expect("JUVO_DL_SIZE")
        .parse()
        .unwrap();
    let dir = tempfile::tempdir().unwrap();
    let dl = Downloader::new(dir.path(), StopToken::new());
    let mut m = model("https://unused", b"", String::new());
    m.files[0] = ModelFile {
        name: "file.bin".into(),
        url,
        sha256,
        size,
        unpack: vec![],
    };
    dl.download(&m, &mut |_| {}).unwrap();
    assert!(dl.is_installed(&m));
}

const ARCHIVE: &[u8] = include_bytes!("fixture.tar.bz2");

fn archive_model(url: &str, unpack: &[&str]) -> ModelEntry {
    let mut m = model(url, ARCHIVE, sha(ARCHIVE));
    m.files[0].name = "bundle.tar.bz2".into();
    m.files[0].unpack = unpack.iter().map(|s| (*s).to_owned()).collect();
    m
}

#[test]
fn archives_are_verified_then_unpacked_flat() {
    let (url, hits) = serve(ARCHIVE.to_vec(), false);
    let dir = tempfile::tempdir().unwrap();
    let dl = Downloader::new(dir.path(), StopToken::new());
    let m = archive_model(&url, &["keep.txt", "model.onnx"]);
    assert!(!dl.is_installed(&m));
    dl.download(&m, &mut |_| {}).unwrap();
    assert!(dl.is_installed(&m));
    let folder = dir.path().join("test-model");
    assert_eq!(
        std::fs::read_to_string(folder.join("keep.txt")).unwrap(),
        "alpha\n"
    );
    // Taken from a subfolder of the archive, stored flat.
    assert_eq!(
        std::fs::read_to_string(folder.join("model.onnx")).unwrap(),
        "beta-model\n"
    );
    let mut names: Vec<String> = std::fs::read_dir(&folder)
        .unwrap()
        .map(|e| e.unwrap().file_name().into_string().unwrap())
        .collect();
    names.sort();
    assert_eq!(
        names,
        vec!["keep.txt", "model.onnx"],
        "nothing else, and no archive left behind"
    );
    assert_eq!(dl.remaining(&m), 0);
    // Installed: no second download.
    let before = hits.load(Ordering::SeqCst);
    dl.download(&m, &mut |_| {}).unwrap();
    assert_eq!(hits.load(Ordering::SeqCst), before);
}

#[test]
fn an_archive_without_the_expected_files_installs_nothing() {
    let (url, _) = serve(ARCHIVE.to_vec(), false);
    let dir = tempfile::tempdir().unwrap();
    let dl = Downloader::new(dir.path(), StopToken::new());
    // A link in the archive is never followed or written.
    for missing in ["not-there.onnx", "link.txt"] {
        let m = archive_model(&url, &["keep.txt", missing]);
        assert!(
            matches!(
                dl.download(&m, &mut |_| {}),
                Err(DownloadError::Unpack { .. })
            ),
            "{missing}"
        );
        assert!(!dl.is_installed(&m));
        assert!(!dir.path().join("test-model/keep.txt").exists());
    }
}

#[test]
fn a_tampered_archive_is_never_unpacked() {
    let mut bad = ARCHIVE.to_vec();
    let last = bad.len() - 1;
    bad[last] ^= 1;
    let (url, _) = serve(bad, false);
    let dir = tempfile::tempdir().unwrap();
    let dl = Downloader::new(dir.path(), StopToken::new());
    let m = archive_model(&url, &["keep.txt"]);
    assert!(matches!(
        dl.download(&m, &mut |_| {}),
        Err(DownloadError::Checksum { .. })
    ));
    assert!(!dir.path().join("test-model/keep.txt").exists());
}
