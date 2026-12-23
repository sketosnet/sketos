//! Bounded media metadata, audio checksum and embedded artwork readers.
use super::*;
use std::process::Stdio;

const FORMATS: &str = "mp3,mov,flac,ogg,wav,aiff,aac,asf,ape,wv,matroska,webm,m4a,3gp,3g2,mj2";
const UNAVAILABLE: FileError =
    FileError::Invalid("Could not sample this recording. Check FFmpeg, duration and audio format.");

fn run(tool: &str, handle: File, args: &[&str], limit: u64) -> Result<Option<Vec<u8>>> {
    run_timed(tool, handle, args, limit, 12)
}
fn run_timed(
    tool: &str,
    handle: File,
    args: &[&str],
    limit: u64,
    seconds: u64,
) -> Result<Option<Vec<u8>>> {
    let mut child = match crate::workspace::media_command(tool)
        .args([
            "-v",
            "error",
            "-protocol_whitelist",
            "fd,pipe",
            "-format_whitelist",
            FORMATS,
            "-probesize",
            "4194304",
            "-analyzeduration",
            "5000000",
        ])
        .args(args)
        .stdin(handle)
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
    {
        Ok(child) => child,
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(e) => return Err(e.into()),
    };
    let out = child.stdout.take().ok_or(BAD)?;
    let reader = std::thread::spawn(move || {
        let mut buf = vec![];
        out.take(limit + 1).read_to_end(&mut buf).map(|_| buf)
    });
    let start = std::time::Instant::now();
    while child.try_wait()?.is_none() {
        if start.elapsed() > Duration::from_secs(seconds) {
            let _ = child.kill();
            break;
        }
        std::thread::sleep(Duration::from_millis(20));
    }
    let success = child.wait()?.success();
    let buf = reader.join().map_err(|_| BAD)??;
    Ok(Some(if success && buf.len() <= limit as usize {
        buf
    } else {
        vec![]
    }))
}
pub(super) fn metadata(mut handle: File) -> Result<Value> {
    let args = [
        "-show_entries",
        "stream=codec_type,codec_name,channels,sample_rate,bit_rate:stream_disposition=attached_pic:stream_tags:format=duration,bit_rate:format_tags",
        "-of",
        "json",
    ];
    let Some(mut buf) = run(
        "ffprobe",
        handle.try_clone()?,
        &[&args[..], &["-fd", "0", "-i", "fd:"]].concat(),
        65536,
    )?
    else {
        return Ok(json!({"unprobed":true}));
    };
    if buf.is_empty() {
        // Older distributions may only support non-seekable input.
        handle.rewind()?;
        buf =
            run("ffprobe", handle, &[&args[..], &["pipe:0"]].concat(), 65536)?.unwrap_or_default();
    }
    let mut tags: Value = serde_json::from_slice(&buf).unwrap_or_default();
    let Some(streams) = tags["streams"].as_array_mut() else {
        return Ok(Value::Null);
    };
    streams.sort_by_key(|s| s["codec_type"] != "audio");
    if streams.first().is_none_or(|s| s["codec_type"] != "audio") {
        return Ok(Value::Null);
    }
    tags["embedded"] = json!(
        streams
            .iter()
            .any(|s| s["disposition"]["attached_pic"] == 1)
    );
    Ok(tags)
}

pub(super) fn audio_checksum(mut handle: File) -> Result<String> {
    let args = [
        "-nostdin", "-map", "0:a", "-c:a", "copy", "-f", "hash", "-hash", "sha256", "pipe:1",
    ];
    handle.rewind()?;
    let mut bytes = run_timed(
        "ffmpeg",
        handle.try_clone()?,
        &[&["-fd", "0", "-i", "fd:"][..], &args].concat(),
        256,
        300,
    )?
    .unwrap_or_default();
    if bytes.is_empty() {
        handle.rewind()?;
        bytes = run_timed(
            "ffmpeg",
            handle,
            &[&["-i", "pipe:0"][..], &args].concat(),
            256,
            300,
        )?
        .unwrap_or_default();
    }
    let digest = std::str::from_utf8(&bytes)?
        .trim()
        .strip_prefix("SHA256=")
        .context("Could not verify audio packets")?;
    ensure!(
        digest.len() == 64 && digest.bytes().all(|b| b.is_ascii_hexdigit()),
        "Invalid audio checksum"
    );
    Ok(digest.to_owned())
}

pub(super) fn cover(file: File) -> Result<Vec<u8>> {
    let bytes = run(
        "ffmpeg",
        file,
        &[
            "-nostdin",
            "-threads",
            "1",
            "-fd",
            "0",
            "-i",
            "fd:",
            "-map",
            "0:v:0",
            "-frames:v",
            "1",
            "-an",
            "-vf",
            "scale=512:512:force_original_aspect_ratio=decrease",
            "-c:v",
            "mjpeg",
            "-f",
            "image2pipe",
            "pipe:1",
        ],
        1024 * 1024,
    )?
    .ok_or(UNAVAILABLE)?;
    require(bytes.starts_with(&[255, 216]), UNAVAILABLE)?;
    Ok(bytes)
}
