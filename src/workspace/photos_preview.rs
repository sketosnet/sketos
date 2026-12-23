//! Disposable JPEG derivatives. The seekable original descriptor is inherited as
//! stdin; no source paths or shell commands are constructed from catalog metadata.
use anyhow::{Context, Result, ensure};
use std::{
    fs::File,
    process::Stdio,
    time::{Duration, Instant},
};
const MAX_JPEG: u64 = 8 * 1024 * 1024;
// Leave headroom for the catalog and other apps. Foreground requests
// still get a transient JPEG when the Library is short on space.
#[allow(clippy::unnecessary_cast)]
pub(super) fn room(dir: &std::path::Path) -> Result<bool> {
    let stat = rustix::fs::statvfs(dir)?;
    let unit = stat.f_frsize as u64;
    let capacity = (stat.f_blocks as u64).saturating_mul(unit);
    let free = (stat.f_bavail as u64).saturating_mul(unit);
    let reserve = (capacity / 20).clamp(1 << 30, 10 << 30);
    Ok(free > reserve + MAX_JPEG)
}
pub(super) fn cache_name(hash: &str, edge: u32, is_heif: bool) -> String {
    let version = if is_heif { "heif2-" } else { "" };
    format!("{version}{hash}-{edge}-v1.jpg")
}
pub(super) fn cached(
    original: File,
    database: &std::path::Path,
    hash: &str,
    edge: u32,
) -> Result<(File, u64, bool)> {
    cached_with(database, hash, edge, heif(&original)?, false, || {
        jpeg(original, edge)
    })
}

pub(super) fn refreshed(
    original: File,
    database: &std::path::Path,
    hash: &str,
    edge: u32,
) -> Result<(File, u64, bool)> {
    cached_with(database, hash, edge, heif(&original)?, true, || {
        jpeg(original, edge)
    })
}
// Reuse one HEIF decode and one FFmpeg input for both background sizes.
// Each output still goes through its own cache check and atomic publication.
pub(super) fn cached_pair(original: File, database: &std::path::Path, hash: &str) -> Result<()> {
    let is_heif = heif(&original)?;
    let mut second = None;
    cached_with(database, hash, 320, is_heif, false, || {
        let tmp = tempfile::tempdir()?;
        let path = tmp.path().join("preview.jpg");
        let small = render_outputs(original, 320, Some(&path))?;
        let file = File::open(path)?;
        let size = file.metadata()?.len();
        ensure!(size > 0 && size <= MAX_JPEG, "Invalid preview output");
        second = Some((file, size));
        Ok(small)
    })?;
    if let Some(large) = second {
        cached_with(database, hash, 1600, is_heif, false, || Ok(large))?;
    }
    Ok(())
}
fn cached_with(
    database: &std::path::Path,
    hash: &str,
    edge: u32,
    is_heif: bool,
    refresh: bool,
    make: impl FnOnce() -> Result<(File, u64)>,
) -> Result<(File, u64, bool)> {
    use rustix::fs::{Mode, OFlags, open, openat};
    ensure!(
        hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()),
        "Invalid digest"
    );
    let dir = database
        .parent()
        .context("Missing Library directory")?
        .join("photos-cache");
    let mut builder = std::fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        builder.mode(0o700);
    }
    match builder.create(&dir) {
        Ok(()) => {}
        Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => {}
        Err(e) => return Err(e.into()),
    }
    let folder = open(
        &dir,
        OFlags::RDONLY | OFlags::DIRECTORY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::empty(),
    )?;
    let key = cache_name(hash, edge, is_heif);
    let read = || -> Result<(File, u64)> {
        let file = File::from(openat(
            &folder,
            key.as_str(),
            OFlags::RDONLY | OFlags::NOFOLLOW | OFlags::CLOEXEC,
            Mode::empty(),
        )?);
        let metadata = file.metadata()?;
        ensure!(
            metadata.is_file() && metadata.len() > 0 && metadata.len() <= MAX_JPEG,
            "Invalid cached preview"
        );
        Ok((file, metadata.len()))
    };
    if !refresh && let Ok(value) = read() {
        return Ok((value.0, value.1, false));
    }
    let (mut file, size) = make()?;
    if !room(&dir).unwrap_or(false) {
        return Ok((file, size, true));
    }
    let temporary = format!(".preview-{}", crate::core::token()?);
    let fd = openat(
        &folder,
        temporary.as_str(),
        OFlags::WRONLY | OFlags::CREATE | OFlags::EXCL | OFlags::NOFOLLOW | OFlags::CLOEXEC,
        Mode::RUSR | Mode::WUSR,
    )?;
    let publish = || -> Result<()> {
        let mut destination = File::from(fd);
        std::io::copy(&mut file, &mut destination)?;
        destination.sync_all()?;
        if refresh {
            // Replace only after the new derivative has been rendered completely.
            rustix::fs::renameat(&folder, temporary.as_str(), &folder, key.as_str())?;
            return Ok(());
        }
        // Atomic link publication keeps partially written derivatives private.
        match rustix::fs::linkat(
            &folder,
            temporary.as_str(),
            &folder,
            key.as_str(),
            rustix::fs::AtFlags::empty(),
        ) {
            Ok(()) => {}
            Err(e) if e == rustix::io::Errno::EXIST => {}
            Err(e) => return Err(e.into()),
        }
        Ok(())
    };
    let published = publish();
    let _ = rustix::fs::unlinkat(&folder, temporary.as_str(), rustix::fs::AtFlags::empty());
    published?;
    use std::io::{Seek, SeekFrom};
    file.seek(SeekFrom::Start(0))?;
    Ok((file, size, true))
}
pub(super) fn jpeg(original: File, edge: u32) -> Result<(File, u64)> {
    render(original, edge)
}
fn heif(original: &File) -> Result<bool> {
    use std::os::unix::fs::FileExt;
    let mut header = [0; 12];
    Ok(original.read_at(&mut header, 0)? == 12
        && &header[4..8] == b"ftyp"
        && matches!(
            &header[8..],
            b"heic" | b"heix" | b"hevc" | b"hevx" | b"mif1" | b"msf1"
        ))
}

// FFmpeg's first video stream can be a single HEIF grid tile. Decode the
// primary image (including its rotation) before scaling or sampling.
fn primary_image(original: File) -> Result<File> {
    let dir = tempfile::tempdir()?;
    let output = dir.path().join("still.jpg");
    // Ubuntu 24.04 packages the same decoder under its earlier name.
    // Never retry a rejected file with a second decoder.
    let spawn = |program: &str| -> std::io::Result<std::process::Child> {
        crate::workspace::media_command(program)
            .args(["-q", "95", "/dev/fd/0"])
            .arg(&output)
            .current_dir(dir.path())
            .stdin(Stdio::from(original.try_clone()?))
            .stdout(Stdio::null())
            .stderr(Stdio::null())
            .spawn()
    };
    let mut child = match spawn("heif-dec") {
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => spawn("heif-convert"),
        result => result,
    }.context("Install libheif-examples to decode HEIC")?;
    let start = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            ensure!(status.success(), "HEIF decode failed");
            break;
        }
        if start.elapsed() > Duration::from_secs(30)
            || output.metadata().is_ok_and(|m| m.len() > 64 * 1024 * 1024)
        {
            let _ = child.kill();
            let _ = child.wait();
            anyhow::bail!("HEIF preview limit");
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let file = File::open(output)?;
    ensure!(
        file.metadata()?.len() <= 64 * 1024 * 1024,
        "HEIF preview limit"
    );
    Ok(file)
}
pub(super) fn render(original: File, edge: u32) -> Result<(File, u64)> {
    render_outputs(original, edge, None)
}
fn render_outputs(
    original: File,
    edge: u32,
    second: Option<&std::path::Path>,
) -> Result<(File, u64)> {
    let original = if heif(&original)? {
        primary_image(original)?
    } else {
        original
    };
    let output = tempfile::tempfile()?;
    let mut command = crate::workspace::media_command("ffmpeg");
    command
        .args([
            "-nostdin",
            "-hide_banner",
            "-loglevel",
            "error",
            "-protocol_whitelist", "file,pipe", "-format_whitelist", "mov,mp4,m4a,3gp,3g2,mj2,jpeg_pipe,png_pipe,webp_pipe,tiff_pipe,bmp_pipe,gif,heif,matroska,webm,avi,mpeg,ogg", "-max_alloc",
            "67108864",
            "-threads",
            "1",
            "-filter_threads",
            "1",
            "-i",
            "/dev/fd/0",
        ]);
    let add_output = |command: &mut std::process::Command, edge: u32, target: &std::path::Path| {
        command.args([
            "-map",
            "0:v:0",
            "-frames:v",
            "1",
            "-an",
            "-sn",
            "-dn",
            "-vf",
        ]);
        if edge == 0 {
            command.args([
                "scale=12:12:flags=area,format=rgb24",
                "-threads",
                "1",
                "-f",
                "rawvideo",
            ]);
        } else {
            command
            .arg(format!(
                "scale=w='min({edge},iw)':h='min({edge},ih)':force_original_aspect_ratio=decrease"
            ))
            .args([
                "-threads",
                "1",
                "-c:v",
                "mjpeg",
                "-q:v",
                "3",
                "-f",
                "image2pipe",
            ]);
        }
        command.arg(target);
    };
    add_output(&mut command, edge, std::path::Path::new("pipe:1"));
    if let Some(path) = second {
        add_output(&mut command, 1600, path);
    }
    command
        .stdin(Stdio::from(original))
        .stdout(Stdio::from(output.try_clone()?))
        .stderr(Stdio::null());
    let mut child = command
        .spawn()
        .context("Install ffmpeg to generate photo previews and video posters")?;
    let started = Instant::now();
    loop {
        if let Some(status) = child.try_wait()? {
            ensure!(
                status.success(),
                "Preview could not be decoded; download the original or retry after installing format support"
            );
            break;
        }
        if started.elapsed() > Duration::from_secs(30)
            || output.metadata()?.len() > MAX_JPEG
            || second.is_some_and(|p| p.metadata().is_ok_and(|m| m.len() > MAX_JPEG))
        {
            let _ = child.kill();
            let _ = child.wait();
            anyhow::bail!("Preview exceeded its time or output limit");
        }
        std::thread::sleep(Duration::from_millis(25));
    }
    let size = output.metadata()?.len();
    ensure!(size > 0 && size <= MAX_JPEG, "Invalid preview output");
    use std::io::{Seek, SeekFrom};
    let mut output = output;
    output.seek(SeekFrom::Start(0))?;
    Ok((output, size))
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn synthetic_heic_preview_and_cache_symlinks() -> Result<()> {
        if std::process::Command::new("ffmpeg")
            .arg("-version")
            .output()
            .is_err()
        {
            return Ok(());
        }
        use std::io::{Read, Seek, SeekFrom, Write};
        let mut original = tempfile::tempfile()?;
        original.write_all(include_bytes!("../../tests/fixtures/photos.heic"))?;
        original.seek(SeekFrom::Start(0))?;
        let dir = tempfile::tempdir()?;
        let hash = "c".repeat(64);
        cached_pair(
            original.try_clone()?,
            &dir.path().join("hearth.sqlite"),
            &hash,
        )?;
        for edge in [320, 1600] {
            assert!(
                dir.path()
                    .join("photos-cache")
                    .join(cache_name(&hash, edge, true))
                    .is_file()
            );
        }
        original.seek(SeekFrom::Start(0))?;
        let (mut preview, _) = jpeg(original, 1600)?;
        let mut bytes = Vec::new();
        preview.read_to_end(&mut bytes)?;
        assert!(bytes.starts_with(&[0xff, 0xd8]));
        #[cfg(unix)]
        {
            let tmp = tempfile::tempdir()?;
            let outside = tempfile::tempdir()?;
            std::os::unix::fs::symlink(outside.path(), tmp.path().join("photos-cache"))?;
            assert!(
                cached(
                    tempfile::tempfile()?,
                    &tmp.path().join("hearth.sqlite"),
                    &"a".repeat(64),
                    320
                )
                .is_err()
            );
            assert_eq!(std::fs::read_dir(outside.path())?.count(), 0);
        }
        Ok(())
    }
    #[test]
    fn image_and_video_posters_preserve_originals() -> Result<()> {
        if std::process::Command::new("ffmpeg")
            .arg("-version")
            .output()
            .is_err()
        {
            return Ok(());
        }
        let tmp = tempfile::tempdir()?;
        for (name, format) in [("fixture.png", "image2"), ("fixture.mp4", "mp4")] {
            let path = tmp.path().join(name);
            let status = std::process::Command::new("ffmpeg")
                .args([
                    "-nostdin",
                    "-loglevel",
                    "error",
                    "-f",
                    "lavfi",
                    "-i",
                    "color=c=red:s=640x480:d=0.1",
                    "-frames:v",
                    "1",
                    "-f",
                    format,
                ])
                .arg(&path)
                .status()?;
            ensure!(status.success(), "Generate media fixture");
            let before = std::fs::read(&path)?;
            let (mut result, size) = jpeg(File::open(&path)?, 320)?;
            use std::io::Read;
            let mut bytes = Vec::new();
            result.read_to_end(&mut bytes)?;
            assert_eq!(size, bytes.len() as u64);
            assert!(bytes.starts_with(&[0xff, 0xd8]));
            assert_eq!(before, std::fs::read(&path)?);
            let database = tmp.path().join("hearth.sqlite");
            let hash = if format == "mp4" {
                "a".repeat(64)
            } else {
                "b".repeat(64)
            };
            cached_pair(File::open(&path)?, &database, &hash)?;
            for edge in [320, 1600] {
                let (mut f, _, created) = cached(tempfile::tempfile()?, &database, &hash, edge)?;
                assert!(!created);
                let mut data = Vec::new();
                f.read_to_end(&mut data)?;
                let mut single = Vec::new();
                jpeg(File::open(&path)?, edge)?.0.read_to_end(&mut single)?;
                assert_eq!(data, single);
            }
            let (_, cached_size, _) = cached(File::open(&path)?, &database, &hash, 320)?;
            let (_, reused_size, _) = cached(tempfile::tempfile()?, &database, &hash, 320)?;
            assert_eq!(cached_size, reused_size);
            assert_eq!(
                std::fs::read_dir(tmp.path().join("photos-cache"))?
                    .filter_map(|e| e.ok())
                    .filter(|e| e.file_name().to_string_lossy().starts_with(".preview"))
                    .count(),
                0
            );
        }
        assert!(jpeg(tempfile::tempfile()?, 320).is_err());
        Ok(())
    }
}
