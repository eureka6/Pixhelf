use std::{
    fs,
    future::poll_fn,
    io::{self, Cursor},
    path::Path,
    pin::Pin,
    sync::Arc,
};

use anyhow::{Context, Result, bail, ensure};
use axum::{
    body::Body,
    extract::{Query, Request, State},
    http::{StatusCode, header},
    response::Response,
};
use futures_core::Stream;
use serde::Deserialize;
use tempfile::NamedTempFile;
use tokio::io::AsyncWriteExt;

use super::{Failure, Management, files, private_json};
use crate::{
    gallery::{after_upload, is_supported_image},
    video,
};

pub(super) const MAX_UPLOAD_BYTES: usize = 50 * 1024 * 1024;
const MAX_VIDEO_UPLOAD_BYTES: usize = 1024 * 1024 * 1024;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub(super) struct UploadQuery {
    name: String,
    #[serde(default)]
    destination: String,
    #[serde(default)]
    subdirectory: String,
}

pub(super) async fn save(
    State(store): State<Arc<Management>>,
    Query(query): Query<UploadQuery>,
    request: Request,
) -> Result<Response, Failure> {
    validate(&query)?;
    let name = Path::new(&query.name);
    let video_upload = video::mime_type(name).is_some();
    if !video_upload && !is_supported_image(name) {
        return Err(anyhow::anyhow!("请选择受支持的图片或视频文件").into());
    }
    let (limit, limit_label) = if video_upload {
        (MAX_VIDEO_UPLOAD_BYTES, "1 GB")
    } else {
        (MAX_UPLOAD_BYTES, "50 MB")
    };
    let too_large = || {
        let mut response = private_json(crate::protocol::ErrorResponse {
            error: format!("文件超过 {limit_label} 上传限制"),
            code: None,
        });
        *response.status_mut() = StatusCode::PAYLOAD_TOO_LARGE;
        response
    };
    if request
        .headers()
        .get(header::CONTENT_LENGTH)
        .and_then(|length| length.to_str().ok()?.parse::<u64>().ok())
        .is_some_and(|length| length > limit as u64)
    {
        return Ok(too_large());
    }

    let root = store.app.index.read().await.root.clone();
    let album = query.destination.clone();
    let destination = match (query.destination.is_empty(), query.subdirectory.is_empty()) {
        (_, true) => query.destination.clone(),
        (true, false) => query.subdirectory.clone(),
        (false, false) => format!("{}/{}", query.destination, query.subdirectory),
    };
    let requested_directory = destination.clone();
    let staging = store.directory.clone();
    let temporary = tokio::task::spawn_blocking(move || -> Result<NamedTempFile> {
        ensure!(
            files::gallery_path(&root, &album, false)?.is_dir(),
            "上传目录不存在，请重新选择"
        );
        files::gallery_path(&root, &requested_directory, true)?;
        fs::create_dir_all(&staging)?;
        temporary_upload(&staging)
    })
    .await
    .context("无法准备上传文件")??;
    let Some(size) = write_upload(&temporary, request.into_body(), limit).await? else {
        return Ok(too_large());
    };
    if size == 0 {
        return Err(anyhow::anyhow!("无法上传空文件").into());
    }

    let (temporary, name) = tokio::task::spawn_blocking(move || -> Result<_> {
        if video_upload {
            let (_, _, metadata) = video::probe(temporary.path())
                .context("无法读取视频内容，请检查视频格式和文件是否完整")?;
            if metadata.container == "jpeg_pipe" {
                ensure!(
                    matches!(
                        video::mime_type(Path::new(&query.name)),
                        Some("video/x-mjpeg")
                    ),
                    "文件内容是图片，请使用实际图片格式上传"
                );
            }
            Ok((temporary, query.name))
        } else {
            let extension = image_extension(&temporary)?;
            let submitted = Path::new(&query.name);
            let matches_extension = submitted
                .extension()
                .and_then(|value| value.to_str())
                .is_some_and(|value| {
                    value.eq_ignore_ascii_case(extension)
                        || (extension == "jpg" && value.eq_ignore_ascii_case("jpeg"))
                        || (extension == "heic" && value.eq_ignore_ascii_case("heif"))
                });
            let name = if matches_extension {
                query.name
            } else {
                submitted
                    .with_extension(extension)
                    .to_string_lossy()
                    .into_owned()
            };
            Ok((temporary, name))
        }
    })
    .await
    .context("上传文件校验中断")??;

    let updates = store.updates.clone().lock_owned().await;
    let index = store.app.index.clone();
    let thumbnails = store.app.thumbnails.clone();
    let path = tokio::task::spawn_blocking(move || -> Result<String> {
        let _updates = updates;
        let root = index.blocking_read().root.clone();
        let album = files::gallery_path(&root, &query.destination, false)?;
        ensure!(album.is_dir(), "上传目录不存在，请重新选择");
        let directory = files::gallery_path(&root, &destination, true)?;
        ensure!(name.len() <= 255, "文件名过长，请缩短后重试");
        let relative = if destination.is_empty() {
            name
        } else {
            format!("{destination}/{name}")
        };
        let target = files::gallery_path(&root, &relative, true)?;
        if !query.subdirectory.is_empty() {
            fs::create_dir_all(&directory).context("无法创建上传目录")?;
        }
        persist_upload(temporary, &target, &directory)?;
        loop {
            let snapshot = Arc::clone(&*index.blocking_read());
            let updated = after_upload(&snapshot, &target)
                .context("文件已保存，但图库刷新失败，请刷新查看")?;
            let mut current = index.blocking_write();
            if !Arc::ptr_eq(&snapshot, &current) {
                continue;
            }
            thumbnails.reconcile(&updated.images);
            *current = Arc::new(updated);
            drop(current);
            // Newly generated thumbnails already include similarity descriptors.
            break;
        }
        Ok(relative)
    })
    .await
    .context("上传中断，请刷新图库查看结果")??;
    Ok(private_json(crate::protocol::UploadResponse { path }))
}

fn temporary_upload(directory: &Path) -> Result<NamedTempFile> {
    Ok(tempfile::Builder::new()
        .prefix(".pixhelf-upload-")
        .suffix(".tmp")
        .tempfile_in(directory)?)
}

async fn write_upload(
    temporary: &NamedTempFile,
    body: Body,
    limit: usize,
) -> Result<Option<usize>> {
    let mut stream = body.into_data_stream();
    let mut writer = tokio::fs::File::from_std(temporary.reopen()?);
    let mut size = 0;
    while let Some(chunk) = tokio::time::timeout(
        std::time::Duration::from_secs(120),
        poll_fn(|cx| Pin::new(&mut stream).poll_next(cx)),
    )
    .await
    .context("上传长时间无进展，请重试")?
    {
        let chunk = chunk.context("上传连接中断，请重试")?;
        if chunk.len() > limit - size {
            return Ok(None);
        }
        writer.write_all(&chunk).await.context("无法写入上传文件")?;
        size += chunk.len();
    }
    writer.flush().await?;
    Ok(Some(size))
}

fn persist_upload(temporary: NamedTempFile, target: &Path, directory: &Path) -> Result<()> {
    temporary.as_file().sync_all()?;
    match temporary.persist_noclobber(target) {
        Ok(_) => Ok(()),
        Err(error) if error.error.kind() == io::ErrorKind::CrossesDevices => {
            // A separately mounted gallery needs a staging file on the gallery filesystem.
            let mut staging = temporary_upload(directory)?;
            io::copy(&mut error.file.reopen()?, &mut staging)?;
            staging.as_file().sync_all()?;
            staging
                .persist_noclobber(target)
                .map_err(|error| error.error)?;
            Ok(())
        }
        Err(error) => Err(error.error.into()),
    }
}

fn image_extension(temporary: &NamedTempFile) -> Result<&'static str> {
    let bytes = fs::read(temporary.path())?;
    // Validate the encoded image and normalize its name without re-encoding.
    Ok(match image::guess_format(&bytes) {
        Ok(
            format @ (image::ImageFormat::Jpeg
            | image::ImageFormat::Png
            | image::ImageFormat::WebP
            | image::ImageFormat::Gif),
        ) => {
            let mut reader = image::ImageReader::with_format(Cursor::new(&bytes), format);
            let mut limits = image::Limits::default();
            limits.max_image_width = Some(32768);
            limits.max_image_height = Some(32768);
            limits.max_alloc = Some(256 * 1024 * 1024);
            reader.limits(limits);
            reader.decode().context("图片损坏或尺寸过大，无法上传")?;
            format.extensions_str()[0]
        }
        Ok(_) => bail!("暂不支持这张图片的实际格式，请选择 JPG、PNG、WebP、GIF 或 HEIC 图片"),
        Err(_) => {
            crate::heif::dimensions(temporary.path())
                .context("无法识别图片内容，请检查文件是否完整")?;
            "heic"
        }
    })
}

fn validate(query: &UploadQuery) -> Result<()> {
    ensure!(
        !query.name.is_empty()
            && query.name.len() <= 255
            && query.name == query.name.trim()
            && !query.name.starts_with('.')
            && !query.name.contains(['/', '\\'])
            && !query.name.chars().any(char::is_control),
        "文件名无效"
    );
    let separator = usize::from(!query.destination.is_empty() && !query.subdirectory.is_empty());
    ensure!(
        query.destination.len() + separator + query.subdirectory.len() <= 4096
            && (query.subdirectory.is_empty()
                || query.subdirectory.split('/').all(|part| {
                    !matches!(part, "" | "." | "..")
                        && part.len() <= 255
                        && !part.contains('\\')
                        && !part.chars().any(char::is_control)
                })),
        "上传目录无效"
    );
    Ok(())
}
