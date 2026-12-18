use std::{
    io::Read,
    path::Path,
    process::{Command, Stdio},
    thread,
    time::{Duration, Instant},
};

use anyhow::{Context, Result, anyhow, bail, ensure};
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::gallery::ImageRecord;

// Exclude playlists and network protocols: gallery entries are local media files.
// Extensions are not demuxer names: .mpg may use mpegvideo, .m4v may use
// mov or m4v, and MJPEG can be detected as mjpeg or jpeg_pipe.
const INPUT_FORMATS: &str = "mov,matroska,webm,avi,ogg,flv,asf,mpegts,mpeg,mpegvideo,m4v,hevc,h264,mjpeg,jpeg_pipe,mxf,rm,swf,wtv";
const PROCESS_TIMEOUT: Duration = Duration::from_secs(30);

#[derive(Clone, Debug, Deserialize, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct VideoMetadata {
    pub duration: Option<f64>,
    pub codec: String,
    pub audio_codec: Option<String>,
    pub frame_rate: Option<f64>,
    pub container: String,
    pub(crate) stream_index: u64,
}

impl From<&VideoMetadata> for crate::protocol::VideoMetadata {
    fn from(value: &VideoMetadata) -> Self {
        Self {
            duration: value.duration,
            codec: value.codec.clone(),
            audio_codec: value.audio_codec.clone(),
            frame_rate: value.frame_rate,
            container: value.container.clone(),
        }
    }
}

pub fn mime_type(path: &Path) -> Option<&'static str> {
    Some(
        match path.extension()?.to_str()?.to_ascii_lowercase().as_str() {
            "mp4" | "m4v" | "f4v" => "video/mp4",
            "mov" => "video/quicktime",
            "webm" => "video/webm",
            "mkv" => "video/x-matroska",
            "avi" => "video/x-msvideo",
            "ogv" | "ogg" => "video/ogg",
            "3gp" => "video/3gpp",
            "3g2" => "video/3gpp2",
            "flv" => "video/x-flv",
            "wmv" | "asf" => "video/x-ms-wmv",
            "ts" | "mts" | "m2ts" => "video/mp2t",
            "mpg" | "mpeg" | "mpe" | "m1v" | "m2v" | "vob" => "video/mpeg",
            "mjpeg" | "mjpg" => "video/x-mjpeg",
            "mxf" => "application/mxf",
            "rm" | "rmvb" => "application/vnd.rn-realmedia",
            "swf" => "application/x-shockwave-flash",
            "wtv" => "video/x-ms-wtv",
            "hevc" | "h265" => "video/h265",
            "h264" | "264" => "video/h264",
            _ => return None,
        },
    )
}

pub fn probe(path: &Path) -> Result<(u32, u32, VideoMetadata)> {
    let mut command = crate::media_runtime::command(crate::media_runtime::Tool::Ffprobe)?;
    command.args(["-v", "error"]);
    input_options(&mut command, path)?;
    command.args([
        "-show_entries",
        "stream=index,codec_type,codec_name,width,height,sample_aspect_ratio,avg_frame_rate,r_frame_rate,duration:stream_disposition=attached_pic:stream_tags=rotate:stream_side_data=rotation:format=format_name,duration",
        "-of", "json",
    ]);
    let output = run_bounded(&mut command, 1024 * 1024)?;
    parse_probe(&serde_json::from_slice(&output).context("invalid ffprobe response")?)
}

pub(crate) fn input_options(command: &mut Command, path: &Path) -> Result<()> {
    command
        .args([
            "-protocol_whitelist",
            "file,pipe",
            "-format_whitelist",
            INPUT_FORMATS,
            "-probesize",
            "8388608",
            "-analyzeduration",
            "5000000",
            "-threads",
            "1",
            "-i",
        ])
        .arg(path.canonicalize().context("cannot resolve video path")?);
    Ok(())
}

fn positive(value: Option<&Value>) -> Option<f64> {
    value
        .and_then(|value| value.as_f64().or_else(|| value.as_str()?.parse().ok()))
        .filter(|value| value.is_finite() && *value > 0.0)
}

fn ratio(value: Option<&Value>, separator: char) -> Option<f64> {
    let (numerator, denominator) = value?.as_str()?.split_once(separator)?;
    let result = numerator.parse::<f64>().ok()? / denominator.parse::<f64>().ok()?;
    (result.is_finite() && result > 0.0).then_some(result)
}

fn parse_probe(value: &Value) -> Result<(u32, u32, VideoMetadata)> {
    let streams = value["streams"]
        .as_array()
        .context("video has no streams")?;
    let stream = streams
        .iter()
        .find(|stream| {
            stream["codec_type"] == "video"
                && stream["disposition"]["attached_pic"] != 1
                && positive(stream.get("width")).is_some()
                && positive(stream.get("height")).is_some()
        })
        .context("file has no playable video stream")?;
    let sar = ratio(stream.get("sample_aspect_ratio"), ':').unwrap_or(1.0);
    let mut width = (positive(stream.get("width")).unwrap() * sar).round();
    let mut height = positive(stream.get("height")).unwrap();
    let rotation = stream["side_data_list"]
        .as_array()
        .and_then(|data| data.iter().find_map(|entry| entry["rotation"].as_f64()))
        .or_else(|| stream["tags"]["rotate"].as_str()?.parse::<f64>().ok())
        .unwrap_or(0.0);
    if rotation.is_finite() && (rotation.round() as i64).rem_euclid(180) == 90 {
        std::mem::swap(&mut width, &mut height);
    }
    ensure!(
        (1.0..=65536.0).contains(&width) && (1.0..=65536.0).contains(&height),
        "invalid video dimensions"
    );
    let format = &value["format"];
    Ok((
        width as u32,
        height as u32,
        VideoMetadata {
            duration: positive(format.get("duration")).or_else(|| positive(stream.get("duration"))),
            codec: stream["codec_name"]
                .as_str()
                .unwrap_or("unknown")
                .to_owned(),
            audio_codec: streams
                .iter()
                .find(|stream| stream["codec_type"] == "audio")
                .and_then(|stream| stream["codec_name"].as_str())
                .map(str::to_owned),
            frame_rate: ratio(stream.get("avg_frame_rate"), '/')
                .or_else(|| ratio(stream.get("r_frame_rate"), '/')),
            container: format["format_name"]
                .as_str()
                .unwrap_or("unknown")
                .to_owned(),
            stream_index: stream["index"]
                .as_u64()
                .context("video stream has no index")?,
        },
    ))
}

pub fn thumbnail(record: &ImageRecord, edge: u32) -> Result<image::DynamicImage> {
    let video = record.video.as_ref().context("not a video")?;
    let scale = (f64::from(edge) / f64::from(record.width.max(record.height))).min(1.0);
    let width = (f64::from(record.width) * scale).round().max(1.0) as u32;
    let height = (f64::from(record.height) * scale).round().max(1.0) as u32;
    // Seek only when the container supplies a duration; raw streams may not be seekable.
    let seek = video.duration.map(|duration| (duration * 0.1).min(3.0));
    let extract = |seek: Option<f64>| -> Result<image::DynamicImage> {
        let mut command = crate::media_runtime::command(crate::media_runtime::Tool::Ffmpeg)?;
        command.args(["-v", "error", "-nostdin"]);
        if let Some(seek) = seek {
            command.arg("-ss").arg(format!("{seek:.3}"));
        }
        input_options(&mut command, &record.path)?;
        command.args([
            "-map",
            &format!("0:{}", video.stream_index),
            "-frames:v",
            "1",
            "-an",
            "-sn",
            "-dn",
            "-vf",
            &format!("scale={width}:{height},setsar=1"),
            "-threads",
            "1",
            "-f",
            "image2pipe",
            "-c:v",
            "png",
            "pipe:1",
        ]);
        let bytes = run_bounded(&mut command, 4 * 1024 * 1024)?;
        image::load_from_memory_with_format(&bytes, image::ImageFormat::Png)
            .context("cannot decode video thumbnail")
    };
    match extract(seek) {
        Ok(image) => Ok(image),
        Err(_) if seek.is_some() => extract(None),
        Err(error) => Err(error),
    }
}

// Bound runtime and captured output so a damaged file cannot stall a scanner/worker
// indefinitely. Drain both pipes concurrently, and always reap the child.
fn run_bounded(command: &mut Command, limit: usize) -> Result<Vec<u8>> {
    run_cancellable(command, limit, PROCESS_TIMEOUT, &|| false)
}

pub(crate) fn run_cancellable(
    command: &mut Command,
    limit: usize,
    timeout: Duration,
    cancelled: &dyn Fn() -> bool,
) -> Result<Vec<u8>> {
    let program = command.get_program().to_string_lossy().into_owned();
    let mut child = command
        .stdin(Stdio::null())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .with_context(|| format!("cannot start embedded media tool {program}"))?;
    let stdout = child.stdout.take().unwrap();
    let stderr = child.stderr.take().unwrap();
    let read = |source: Box<dyn Read + Send>, cap: usize| {
        thread::spawn(move || {
            let mut bytes = Vec::new();
            source
                .take(cap as u64 + 1)
                .read_to_end(&mut bytes)
                .map(|_| bytes)
        })
    };
    let output = read(Box::new(stdout), limit);
    let errors = read(Box::new(stderr), 16 * 1024);
    let started = Instant::now();
    let status = loop {
        match child.try_wait() {
            Ok(Some(status)) => break Ok(status),
            Ok(None) if started.elapsed() < timeout && !cancelled() => {
                thread::sleep(Duration::from_millis(20))
            }
            result => {
                let _ = child.kill();
                let _ = child.wait();
                break Err(match result {
                    Err(error) => anyhow!(error),
                    _ if cancelled() => anyhow!("{program} cancelled"),
                    _ => anyhow!("{program} timed out"),
                });
            }
        }
    };
    let output = output
        .join()
        .map_err(|_| anyhow!("{program} output reader stopped"))??;
    let errors = errors
        .join()
        .map_err(|_| anyhow!("{program} error reader stopped"))??;
    if !status?.success() {
        bail!("{program} failed: {}", String::from_utf8_lossy(&errors));
    }
    ensure!(output.len() <= limit, "{program} output exceeded limit");
    Ok(output)
}
