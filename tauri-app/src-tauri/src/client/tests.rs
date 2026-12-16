use super::*;
use crate::{tests::Fixture, transfer::Control};
use ed25519_dalek::{Signer, SigningKey};
use std::{
    fs,
    io::{Read, Write},
    net::TcpListener,
    thread,
    time::Duration,
};

const SAMPLE: &[u8] = b"PK\x03\x04fixture bytes\x00200";

fn info() -> Release {
    let now = chrono::Utc::now().timestamp();
    Release {
        schema: 1,
        channel: "stable".into(),
        platform: "windows-x64".into(),
        version: "9.10.0".into(),
        published_at: now - 5,
        expires_at: now + 3600,
        bytes: SAMPLE.len(),
        sha256: hex(&Sha256::digest(SAMPLE)),
        notes: "测试更新。".into(),
    }
}

fn signed_json(payload: String, domain: &[u8]) -> Vec<u8> {
    // This deterministic fixture key is never used by production.
    let key = SigningKey::from_bytes(&[57; 32]);
    let signature = hex(&key.sign(&[domain, payload.as_bytes()].concat()).to_bytes());
    serde_json::to_vec(&Signed { payload, signature }).unwrap()
}
fn sign(release: &Release) -> Vec<u8> {
    signed_json(serde_json::to_string(release).unwrap(), DOMAIN)
}

fn channel() -> Channel {
    Channel {
        base: String::new(),
        key: SigningKey::from_bytes(&[57; 32]).verifying_key(),
    }
}

// The TCP fixture is loopback-only and just serves a literal response.
fn serve(path: String, status: u16, bytes: Vec<u8>) -> (String, thread::JoinHandle<()>) {
    let service = TcpListener::bind("127.0.0.1:0").unwrap();
    let base = format!("http://{}", service.local_addr().unwrap());
    let job = thread::spawn(move || {
        service.set_nonblocking(true).unwrap();
        let start = std::time::Instant::now();
        let mut socket = loop {
            if let Ok((s, _)) = service.accept() {
                break s;
            }
            assert!(start.elapsed() < Duration::from_secs(10), "no request");
            thread::sleep(Duration::from_millis(10));
        };
        socket.set_nonblocking(false).unwrap();
        socket
            .set_read_timeout(Some(Duration::from_secs(3)))
            .unwrap();
        let mut request = Vec::new();
        while !request.ends_with(b"\r\n\r\n") {
            assert!(request.len() < 8192);
            let mut byte = [0];
            socket.read_exact(&mut byte).unwrap();
            request.push(byte[0]);
        }
        let text = String::from_utf8(request).unwrap();
        assert!(text.starts_with(&format!("GET /{path} HTTP/")));
        assert!(!text.to_ascii_lowercase().contains("authorization:"));
        write!(
            socket,
            "HTTP/1.1 {status} Response\r\nContent-Length: {}\r\nConnection: close\r\n\r\n",
            bytes.len()
        )
        .unwrap();
        let _ = socket.write_all(&bytes);
    });
    (base, job)
}
fn hosted(body: Vec<u8>) -> (Channel, thread::JoinHandle<()>) {
    let (base, job) = serve("manifest.json".into(), 200, body);
    (Channel { base, ..channel() }, job)
}

#[test]
fn trusted_only_in_the_right_channel_with_fresh_unambiguous_metadata() {
    let v = info();
    let now = v.published_at + 10;
    let c = channel();
    assert!(c.verify_manifest(&sign(&v), now).is_ok());
    assert!(Channel::production()
        .unwrap()
        .verify_manifest(&sign(&v), now)
        .is_err());
    let invalid = signed_json(
        serde_json::to_string(&v).unwrap(),
        b"AI Cleaner Windows catalog v1\0",
    );
    assert!(c.verify_manifest(&invalid, now).is_err());
    let mut bad: Signed = serde_json::from_slice(&sign(&v)).unwrap();
    bad.payload = bad.payload.replace("9.10.0", "9.11.0");
    assert!(c
        .verify_manifest(&serde_json::to_vec(&bad).unwrap(), now)
        .is_err());
    assert!(c.verify_manifest(&vec![0; MAX_MANIFEST + 1], now).is_err());
    for change in [
        |v: &mut Release| v.schema = 2,
        |v: &mut Release| v.channel = "preview".into(),
        |v: &mut Release| v.platform = "linux".into(),
        |v: &mut Release| v.published_at += 1000,
        |v: &mut Release| v.expires_at = v.published_at + MAX_AGE + 1,
        |v: &mut Release| v.expires_at = v.published_at + 10,
        |v: &mut Release| v.bytes = 0,
        |v: &mut Release| v.bytes = MAX_ZIP + 1,
        |v: &mut Release| v.sha256 = "c".repeat(63),
        |v: &mut Release| v.notes = "\u{202e}name".into(),
    ] {
        let mut x = v.clone();
        change(&mut x);
        assert!(c.verify_manifest(&sign(&x), now).is_err());
    }
    let mut obj = serde_json::to_value(v).unwrap();
    obj["url"] = "https://example.invalid/".into();
    assert!(c
        .verify_manifest(&signed_json(obj.to_string(), DOMAIN), now)
        .is_err());
}

#[test]
fn versions_are_numeric_and_cannot_retarget_the_zip_or_roll_back() {
    for v in [
        "9.0",
        "-1.2.0",
        "03.0.5",
        "99999.0.0",
        "1.9.0-beta",
        "2..3",
        "../",
        "1.2.3.zip",
        "1.2.+0",
    ] {
        assert!(version(v).is_err());
    }
    let v = info();
    assert!(v.compare("9.9.2", None).unwrap());
    assert!(!v.compare(&v.version, None).unwrap());
    assert!(v.compare("10.1.0", None).is_err());
    let mut changed = v.clone();
    changed.sha256 = "a".repeat(64);
    assert!(changed.compare("0.5.0", Some(&v)).is_err());
    changed.version = "8.9.0".into();
    assert!(changed.compare("0.5.0", Some(&v)).is_err());
}

#[test]
fn http_distinguishes_missing_disconnected_expired_invalid_and_current() {
    let (base, job) = serve("manifest.json".into(), 404, vec![]);
    let c = Channel { base, ..channel() };
    assert_eq!(c.check(None).err().unwrap(), http::NOT_FOUND);
    job.join().unwrap();
    assert_eq!(c.check(None).err().unwrap(), http::UNAVAILABLE);
    let v = info();
    let (c, job) = hosted(sign(&v));
    let offered = c.check(None).unwrap().unwrap();
    assert_eq!(offered.version, v.version);
    job.join().unwrap();
    let mut now = v.clone();
    now.version = CURRENT.into();
    let (c, job) = hosted(sign(&now));
    assert!(c.check(None).unwrap().is_none());
    job.join().unwrap();
    let mut expired = v;
    expired.expires_at = expired.published_at + 1;
    let (c, job) = hosted(sign(&expired));
    assert_eq!(c.check(None).err().unwrap(), EXPIRED);
    job.join().unwrap();
    for raw in [b"{}".to_vec(), vec![b'x'; MAX_MANIFEST + 1]] {
        let (c, job) = hosted(raw);
        assert!(c.check(None).is_err());
        job.join().unwrap();
    }
}

#[test]
fn verified_zip_is_saved_once_and_bad_downloads_never_publish() {
    let f = Fixture::new();
    let v = info();
    let ctl = Control::default();
    for (n, body) in [
        vec![0; v.bytes],
        SAMPLE[..7].to_vec(),
        vec![0; v.bytes + 100],
        SAMPLE.to_vec(),
    ]
    .into_iter()
    .enumerate()
    {
        let (base, job) = serve(format!("packages/{}", v.filename()), 200, body);
        let c = Channel { base, ..channel() };
        let result = c.save(&v, &f.path, &mut ctl.begin(1, |_| {}), |path, url| {
            assert_eq!(n, 3);
            assert!(url.ends_with(&v.filename()));
            assert_eq!(fs::read(path).unwrap(), SAMPLE);
            Ok(())
        });
        job.join().unwrap();
        if n < 3 {
            assert!(result.is_err());
            assert!(fs::read_dir(&f.path).unwrap().next().is_none());
        } else {
            let target = result.unwrap();
            assert_eq!(fs::read(target.join(v.filename())).unwrap(), SAMPLE);
            fs::write(target.join(v.filename()), b"keep existing").unwrap();
            assert!(c
                .save(
                    &v,
                    &f.path,
                    &mut ctl.begin(1, |_| {}),
                    |_, _| unreachable!()
                )
                .is_err());
            assert_eq!(
                fs::read(target.join(v.filename())).unwrap(),
                b"keep existing"
            );
        }
    }
}

#[test]
fn cancel_or_windows_rejection_leaves_no_update_and_no_clobber() {
    let f = Fixture::new();
    let v = info();
    let ctl = Control::default();
    let aborted = channel().save(
        &v,
        &f.path,
        &mut ctl.begin(4, |p| {
            assert!(ctl.cancel(p.id));
        }),
        |_, _| unreachable!(),
    );
    assert!(aborted.unwrap_err().contains("取消"));
    for reject in [true, false] {
        let target = f.path.join("new-client");
        let result = clean::save_download(&target, &v.filename(), SAMPLE, |path| {
            if reject {
                Err("Windows 拒绝".into())
            } else {
                fs::write(path, b"changed").unwrap();
                Ok(())
            }
        });
        assert!(result.is_err());
        assert!(fs::read_dir(&f.path).unwrap().next().is_none());
    }
}

#[test]
#[ignore = "read-only verification of the locally staged production release via a loopback test server"]
fn staged_release_roundtrip() {
    let dir = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .unwrap()
        .join("dist/client-channel/v1/client/windows-x64/stable");
    let mut c = Channel::production().unwrap();
    let (base, job) = serve(
        "manifest.json".into(),
        200,
        fs::read(dir.join("manifest.json")).unwrap(),
    );
    c.base = base;
    let v = c.latest().unwrap();
    job.join().unwrap();
    assert!(v.compare("0.4.1", None).unwrap());
    assert_eq!(v.version, CURRENT);
    assert!(!v.compare(CURRENT, None).unwrap());
    let zip = fs::read(dir.join("packages").join(v.filename())).unwrap();
    let (base, job) = serve(format!("packages/{}", v.filename()), 200, zip);
    c.base = base;
    let f = Fixture::new();
    let ctl = Control::default();
    let target = c
        .save(&v, &f.path, &mut ctl.begin(1, |_| {}), |_, _| Ok(()))
        .unwrap();
    job.join().unwrap();
    v.verify_zip(&fs::read(target.join(v.filename())).unwrap())
        .unwrap();
    eprintln!(
        "Staged Windows client {} verified via loopback. {} bytes, SHA-256 {}",
        v.version, v.bytes, v.sha256
    );
}

#[test]
#[ignore = "exercises Windows attachment policy using a temporary ZIP containing only text"]
fn windows_attachment_services_preserve_an_inert_zip() {
    // The HTTP connection is loopback-only. Pass Windows the same HTTPS
    // origin it sees in release builds. No update or installer is executed.
    use std::io::Cursor;
    use zip::{write::SimpleFileOptions, ZipWriter};
    let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
    zip.start_file("sample.txt", SimpleFileOptions::default())
        .unwrap();
    zip.write_all(b"AI Cleaner Windows attachment check")
        .unwrap();
    let bytes = zip.finish().unwrap().into_inner();
    let release = Release {
        bytes: bytes.len(),
        sha256: hex(&Sha256::digest(&bytes)),
        ..info()
    };
    let name = release.filename();
    let f = Fixture::new();
    let dir = f.path.join("临时 下载");
    fs::create_dir(&dir).unwrap();
    let mut client = Channel::production().unwrap();
    let source = format!("{}/packages/{name}", client.base);
    let (base, job) = serve(format!("packages/{name}"), 200, bytes.clone());
    client.base = base;
    let ctl = Control::default();
    let result = client.save(&release, &dir, &mut ctl.begin(1, |_| {}), |path, _| {
        crate::platform::register_download(path, &source)
    });
    job.join().unwrap();
    if result.is_err() {
        assert!(fs::read_dir(&dir).unwrap().next().is_none());
    }
    let path = result.unwrap().join(&name);
    assert_eq!(fs::read(&path).unwrap(), bytes);
    assert_eq!(fs::read_dir(&dir).unwrap().count(), 1);
}
