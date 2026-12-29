//! Bounded conversion of local MP4 bytes for the existing AVI player.

use std::fs::{self, File};
use std::io::{self, Read};
use std::process::{Command, Stdio};
use std::thread;
use std::time::{Duration, Instant};

const TIMEOUT: Duration = Duration::from_secs(60);
const POLL_INTERVAL: Duration = Duration::from_millis(50);

/// Convert on a background thread; FFmpeg is an optional system executable.
pub(super) fn mp4(bytes: Vec<u8>) -> io::Result<Vec<u8>> {
    let limit = super::read::MAX_BYTES;
    if bytes.len() as u64 > limit {
        return Err(io::Error::new(io::ErrorKind::InvalidInput, "video is too large"));
    }
    let dir = tempfile::tempdir()?;
    let input = dir.path().join("input.mp4");
    let output = dir.path().join("output.avi");
    fs::write(&input, bytes)?;
    let mut child = Command::new("ffmpeg")
        .args(["-nostdin", "-threads", "1", "-protocol_whitelist", "file", "-f", "mov"])
        .args(["-enable_drefs", "0", "-use_absolute_path", "0", "-max_pixels", "16777216", "-i"])
        .arg(&input)
        .args([
            "-map",
            "0:v:0",
            "-map",
            "0:a:0?",
            "-threads",
            "1",
            "-c:v",
            "mjpeg",
            "-q:v",
            "4",
            "-pix_fmt",
            "yuvj420p",
            "-c:a",
            "pcm_s16le",
            "-ac",
            "2",
            "-ar",
            "44100",
            "-fs",
        ])
        .arg(limit.to_string())
        .args(["-f", "avi"])
        .arg(&output)
        .stdin(Stdio::null())
        .stdout(Stdio::null())
        .stderr(Stdio::null())
        .spawn()?;
    let start = Instant::now();
    let result = loop {
        match child.try_wait() {
            Ok(Some(status)) => {
                break if status.success() {
                    Ok(())
                } else {
                    Err(io::Error::other("FFmpeg could not decode this video"))
                };
            }
            Ok(None) => {}
            Err(error) => break Err(error),
        }
        if start.elapsed() >= TIMEOUT {
            break Err(io::Error::new(io::ErrorKind::TimedOut, "FFmpeg timed out"));
        }
        if fs::metadata(&output).is_ok_and(|metadata| metadata.len() >= limit) {
            break Err(io::Error::new(io::ErrorKind::InvalidData, "decoded video is too large"));
        }
        thread::sleep(POLL_INTERVAL);
    };
    if result.is_err() {
        let _ = child.kill();
        let _ = child.wait();
    }
    result?;
    let file = File::open(output)?;
    let mut converted = Vec::new();
    file.take(limit.saturating_add(1)).read_to_end(&mut converted)?;
    if converted.len() as u64 >= limit {
        return Err(io::Error::new(io::ErrorKind::InvalidData, "decoded video is too large"));
    }
    Ok(converted)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn transcodes_h264_and_aac_into_playable_avi() {
        match Command::new("ffmpeg").arg("-version").stdout(Stdio::null()).stderr(Stdio::null()).status() {
            Err(error) if error.kind() == io::ErrorKind::NotFound => return,
            result => assert!(result.unwrap().success()),
        }
        let input = include_bytes!("../../tests/fixtures/short.mp4");
        let output = mp4(input.to_vec()).unwrap();
        let (movie, audio) = super::super::avi::decode_with_audio(output).unwrap();
        assert!(movie.frame_count() >= 3);
        assert!(audio.is_some());
    }

    #[test]
    fn invalid_mp4_is_rejected() {
        assert!(mp4(b"not an mp4".to_vec()).is_err());
    }
}
