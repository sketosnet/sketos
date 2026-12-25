//! Inspect guest originals before importing them. Reuse the same bounded
//! renderer and original-content cache for guest and signed-in previews.
use anyhow::{Result, ensure};
use hearth::workspace::{large_files::Blob, photos::Catalog};
use std::{
    fs::File,
    io::Seek,
    os::unix::fs::FileExt,
    process::{Command, Stdio},
    time::{Duration, Instant},
};

pub(super) fn extension(data: &[u8]) -> Option<&'static str> {
    if data.starts_with(b"\xff\xd8\xff") {
        Some("jpg")
    } else if data.starts_with(b"\x89PNG\r\n\x1a\n") {
        Some("png")
    } else if data.starts_with(b"II*\0") || data.starts_with(b"MM\0*") {
        // Only a candidate. Inspect the actual TIFF tags before accepting DNG.
        Some("dng")
    } else if data.len() >= 12
        && &data[4..8] == b"ftyp"
        && matches!(&data[8..12], b"heic" | b"heix" | b"mif1")
    {
        Some("heic")
    } else {
        None
    }
}

fn run(mut command: Command, mut input: &File, limit: u64) -> Result<File> {
    input.rewind()?;
    let mut out = tempfile::tempfile()?;
    let mut child = command
        .stdin(Stdio::from(input.try_clone()?))
        .stdout(Stdio::from(out.try_clone()?))
        .stderr(Stdio::null())
        .spawn()?;
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            ensure!(
                status.success() && out.metadata()?.len() <= limit,
                "invalid image"
            );
            break;
        }
        if start.elapsed() > Duration::from_secs(10)
            || !out.metadata().is_ok_and(|m| m.len() <= limit)
        {
            let _ = child.kill();
            let _ = child.wait();
            anyhow::bail!("image inspection exceeded its limit");
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    out.rewind()?;
    Ok(out)
}

fn inspect(file: &File) -> Result<serde_json::Value> {
    let mut cmd = Command::new("exiftool");
    cmd.args([
        "-config",
        "",
        "-j",
        "-n",
        "-FileType",
        "-ImageWidth",
        "-ImageHeight",
        "-DNGVersion",
        "-PreviewImage",
        "-JpgFromRaw",
        "-",
    ]);
    let tags: serde_json::Value = serde_json::from_reader(run(cmd, file, 4096)?)?;
    Ok(tags[0].clone())
}

fn dimensions(tags: &serde_json::Value) -> bool {
    let w = tags["ImageWidth"].as_u64().unwrap_or(0);
    let h = tags["ImageHeight"].as_u64().unwrap_or(0);
    (1..=16384).contains(&w) && (1..=16384).contains(&h) && w * h <= 64_000_000
}

fn is_dng(tags: &serde_json::Value) -> bool {
    tags["FileType"] == "DNG"
        && tags["DNGVersion"]
            .as_str()
            .is_some_and(|v| v.starts_with("1 "))
}

// Extract just a JPEG input. Never serve it directly, even to a guest who
// supplied it. It can carry its own copy of the camera's private metadata.
fn embedded(file: &File, tags: &serde_json::Value) -> Option<File> {
    ["JpgFromRaw", "PreviewImage"].into_iter().find_map(|tag| {
        tags.get(tag)?;
        let mut cmd = Command::new("exiftool");
        cmd.args(["-config", "", "-b"])
            .arg(format!("-{tag}"))
            .arg("-");
        let jpeg = run(cmd, file, 32 * 1024 * 1024).ok()?;
        let mut head = [0; 3];
        jpeg.read_exact_at(&mut head, 0).ok()?;
        if extension(&head) != Some("jpg") {
            return None;
        }
        let meta = inspect(&jpeg).ok()?;
        (meta["FileType"] == "JPEG" && dimensions(&meta)).then_some(jpeg)
    })
}

// A JPEG with a second image (e.g. a gain map) can be detected as a
// motion stream. Only demux the first JPEG, keeping the decoder allowlist.
fn first_jpeg(file: &File) -> Result<File> {
    let mut cmd = Command::new("ffmpeg");
    cmd.args([
        "-nostdin",
        "-loglevel",
        "error",
        "-protocol_whitelist",
        "file,pipe",
        "-format_whitelist",
        "jpeg_pipe",
        "-max_alloc",
        "67108864",
        "-f",
        "jpeg_pipe",
        "-i",
        "/dev/fd/0",
        "-map",
        "0:v:0",
        "-frames:v",
        "1",
        "-c:v",
        "copy",
        "-f",
        "image2pipe",
        "pipe:1",
    ]);
    let jpeg = run(cmd, file, 32 * 1024 * 1024)?;
    ensure!(
        jpeg.metadata()?.len() < file.metadata()?.len(),
        "no second image"
    );
    let tags = inspect(&jpeg)?;
    ensure!(
        tags["FileType"] == "JPEG" && dimensions(&tags),
        "invalid primary JPEG"
    );
    Ok(jpeg)
}

pub(super) fn preview(
    catalog: &Catalog,
    file: File,
    blob: &Blob,
    volume: &File,
    thumbnail: bool,
    refresh: bool,
) -> Result<(File, u64, bool)> {
    let render = |mut input: File| {
        // Duplicated descriptors share offsets with our inspection tools.
        input.rewind()?;
        catalog.preview_opened(input, blob, volume, thumbnail, refresh)
    };
    let format = || {
        let mut head = [0; 12];
        let n = file.read_at(&mut head, 0).ok()?;
        extension(&head[..n])
    };
    let camera_preview = || {
        let tags = inspect(&file).ok()?;
        if !is_dng(&tags) || !dimensions(&tags) {
            return None;
        }
        embedded(&file, &tags)
    };
    // Explicit regeneration should prefer the same camera rendering as
    // ingestion even if the TIFF directory contains a decodable thumbnail.
    if refresh && format() == Some("dng") {
        if let Some(input) = camera_preview()
            && let Ok(result) = render(input)
        {
            return Ok(result);
        }
        return render(file.try_clone()?);
    }
    let original = render(file.try_clone()?);
    if original.is_ok() {
        return original;
    }
    // On a cache miss, recover from unsupported RAW and multi-image JPEGs.
    let alternate = match format() {
        Some("dng") => camera_preview(),
        Some("jpg") => first_jpeg(&file).ok(),
        _ => None,
    };
    match alternate {
        Some(input) => render(input),
        None => original,
    }
}

// Limit diagnostics to a known cause. Tool output, paths and tags may
// contain private data or strings controlled by an uploader.
pub(super) fn cause(error: &anyhow::Error) -> &'static str {
    if let Some(io) = error.downcast_ref::<std::io::Error>() {
        return match io.kind() {
            std::io::ErrorKind::NotFound => "tool or file missing",
            std::io::ErrorKind::PermissionDenied => "filesystem permission denied",
            std::io::ErrorKind::StorageFull => "filesystem full",
            _ => "file or process I/O error",
        };
    }
    let message = error.to_string();
    if message.contains("limit") || message.contains("timed out") {
        "time or output limit exceeded"
    } else if message.contains("HEIF") {
        "HEIF decoder failed"
    } else if message.contains("Preview could not be decoded")
        || message.contains("Invalid preview output")
    {
        "FFmpeg could not decode a frame"
    } else if error.is::<serde_json::Error>() || message == "invalid image" {
        "image inspection failed"
    } else {
        "media processing failed"
    }
}

pub(super) fn validate(
    file: &File,
    extension: &str,
    catalog: &Catalog,
    volume: &File,
    sha256: String,
    size: u64,
) -> Result<(), (&'static str, &'static str)> {
    let tags = inspect(file).map_err(|error| ("metadata", cause(&error)))?;
    if !(matches!(
        (extension, tags["FileType"].as_str()),
        ("jpg", Some("JPEG")) | ("png", Some("PNG")) | ("heic", Some("HEIC" | "HEIF"))
    ) || (extension == "dng" && is_dng(&tags)))
    {
        return Err(("metadata", "file type or DNG version mismatch"));
    }
    if !dimensions(&tags) {
        return Err(("dimensions", "missing or oversized dimensions"));
    }
    let blob = Blob {
        root: "originals".into(),
        sha256,
        size,
        id: String::new(),
        path: String::new(),
        kind: "photo".into(),
        modified: 0,
    };
    let generate = || -> Result<()> {
        if extension == "dng" {
            // Prefer the camera rendering over a low resolution TIFF thumbnail.
            // Warm both derivatives before the background queue sees the RAW.
            let source = embedded(file, &tags).unwrap_or(file.try_clone()?);
            for small in [true, false] {
                let mut input = source.try_clone()?;
                input.rewind()?;
                catalog.preview_opened(input, &blob, volume, small, false)?;
            }
        } else {
            preview(catalog, file.try_clone()?, &blob, volume, true, false)?;
        }
        Ok(())
    };
    generate().map_err(|error| ("preview", cause(&error)))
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
