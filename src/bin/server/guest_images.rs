//! Reject unsupported input before importing it. Guest viewers only get
//! the re-encoded, metadata-free JPEG. Never fall back to original bytes.
use anyhow::{Result, ensure};
use hearth::workspace::{large_files::Blob, photos::Catalog};
use std::{
    fs::File,
    io::{Read, Seek},
    process::{Command, Stdio},
    time::{Duration, Instant},
};

pub(super) fn extension(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(b"\xff\xd8\xff") {
        Some("jpg")
    } else if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if data.len() >= 12
        && &data[4..8] == b"ftyp"
        && matches!(&data[8..12], b"heic" | b"heix" | b"mif1")
    {
        Some("heic")
    } else {
        None
    }
}

pub(super) fn validate(
    mut file: File,
    extension: &str,
    catalog: &Catalog,
    volume: &File,
    sha256: String,
    size: u64,
) -> Result<()> {
    file.rewind()?;
    let mut out = tempfile::tempfile()?;
    let mut child = Command::new("exiftool")
        .args([
            "-config",
            "",
            "-j",
            "-n",
            "-FileType",
            "-ImageWidth",
            "-ImageHeight",
            "-",
        ])
        .stdin(Stdio::from(file.try_clone()?))
        .stdout(Stdio::from(out.try_clone()?))
        .stderr(Stdio::null())
        .spawn()?;
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            ensure!(status.success(), "invalid image");
            break;
        }
        if start.elapsed() > Duration::from_secs(10) {
            let _ = child.kill();
            let _ = child.wait();
            anyhow::bail!("image inspection timed out");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    out.rewind()?;
    let tags: serde_json::Value = serde_json::from_reader(out.take(4096))?;
    ensure!(
        matches!(
            (extension, tags[0]["FileType"].as_str()),
            ("jpg", Some("JPEG")) | ("png", Some("PNG")) | ("heic", Some("HEIC" | "HEIF"))
        ),
        "unsupported type"
    );
    let w = tags[0]["ImageWidth"].as_u64().unwrap_or(0);
    let h = tags[0]["ImageHeight"].as_u64().unwrap_or(0);
    ensure!(
        (1..=16384).contains(&w) && (1..=16384).contains(&h) && w * h <= 64_000_000,
        "invalid dimensions"
    );
    // Check decodability with the same bounded decoder and thumbnail cache
    // used by signed-in Photos. Cache entries are keyed by the complete file.
    file.rewind()?;
    let blob = Blob {
        root: "originals".into(),
        sha256,
        size,
        id: String::new(),
        path: String::new(),
        kind: "photo".into(),
        modified: 0,
    };
    catalog.preview_opened(file, &blob, volume, true, false)?;
    Ok(())
}

// Accept just the single-scan JPEGs emitted by our MJPEG renderer. Discard
// every APP segment (including EXIF, XMP, IPTC), comments and trailing data.
pub(super) fn clean_jpeg(data: &[u8]) -> Option<Vec<u8>> {
    if !data.starts_with(b"\xff\xd8") || data.len() > 8 * 1024 * 1024 {
        return None;
    }
    let mut out = Vec::with_capacity(data.len());
    out.extend_from_slice(&data[..2]);
    let mut pos = 2;
    loop {
        if *data.get(pos)? != 0xff {
            return None;
        }
        let code = *data.get(pos + 1)?;
        let len = u16::from_be_bytes(data.get(pos + 2..pos + 4)?.try_into().ok()?) as usize;
        if len < 2 {
            return None;
        }
        let end = pos + 2 + len;
        let segment = data.get(pos..end)?;
        match code {
            0xe0..=0xef | 0xfe => (),
            0xc0 | 0xc1 | 0xc4 | 0xdb | 0xdd | 0xda => out.extend_from_slice(segment),
            _ => return None,
        }
        pos = end;
        if code == 0xda {
            break;
        }
    }
    let mut i = pos;
    while i < data.len() {
        if data[i] == 0xff {
            i += 1;
            match *data.get(i)? {
                0 | 0xd0..=0xd7 => (),
                0xd9 => {
                    out.extend_from_slice(&data[pos..=i]);
                    return Some(out);
                }
                _ => return None,
            }
        }
        i += 1;
    }
    None
}

#[test]
fn removes_metadata_and_refuses_malformed_previews() {
    let raw = b"\xff\xd8\xff\xe1\0\x05GPS\xff\xfe\0\x05XYZ\xff\xda\0\x02A\xff\0B\xff\xd9extra";
    assert_eq!(
        clean_jpeg(raw).unwrap(),
        b"\xff\xd8\xff\xda\0\x02A\xff\0B\xff\xd9"
    );
    for n in 0..raw.len() - 5 {
        assert!(clean_jpeg(&raw[..n]).is_none());
    }
    assert!(clean_jpeg(b"\xff\xd8\xff\xda\0\x02A\xff\xe1\0\x05GPS\xff\xd9").is_none());
}
