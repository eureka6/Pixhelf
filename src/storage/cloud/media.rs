use std::{
    io,
    path::Path,
    pin::Pin,
    task::{Context, Poll},
};

use axum::{
    body::{Body, Bytes},
    http::{HeaderMap, HeaderValue, header},
    response::{IntoResponse, Response},
};
use image::{
    DynamicImage, GenericImageView, ImageDecoder, ImageReader, imageops::FilterType,
    metadata::Orientation,
};
use tokio::io::AsyncWriteExt;
use tokio_util::io::ReaderStream;

use super::*;

const MAX_SOURCE_BYTES: u64 = 512 * 1024 * 1024;
const PREVIEW_EDGE: u32 = 3840;
const PREVIEW_QUALITY: u8 = 92;

async fn download(
    storage: &Storage,
    mut response: reqwest::Response,
    suffix: &str,
    limit: u64,
) -> StorageResult<tempfile::NamedTempFile> {
    if !response.status().is_success() || response.content_length().is_some_and(|size| size > limit)
    {
        return Err(StorageError::upstream(
            "云端图片无法读取或超过预览处理大小限制",
        ));
    }
    let directory = directory(storage).join("temporary");
    tokio::fs::create_dir_all(&directory)
        .await
        .map_err(|_| StorageError::internal("无法准备云存储临时目录"))?;
    let output = tempfile::Builder::new()
        .prefix("source-")
        .suffix(suffix)
        .tempfile_in(directory)
        .map_err(|_| StorageError::internal("无法准备云存储临时文件"))?;
    let mut file = tokio::fs::File::from_std(
        output
            .reopen()
            .map_err(|_| StorageError::internal("无法写入云端图片"))?,
    );
    let mut size = 0u64;
    while let Some(chunk) = response
        .chunk()
        .await
        .map_err(|_| StorageError::upstream("云端图片传输中断"))?
    {
        size = size.saturating_add(chunk.len() as u64);
        if size > limit {
            return Err(StorageError::upstream("云端图片超过预览处理大小限制"));
        }
        file.write_all(&chunk)
            .await
            .map_err(|_| StorageError::internal("无法写入云端图片"))?;
    }
    file.flush()
        .await
        .map_err(|_| StorageError::internal("无法写入云端图片"))?;
    Ok(output)
}

pub(super) async fn download_original(
    storage: &Storage,
    config: &Config,
    path: &str,
    name: &str,
) -> StorageResult<tempfile::NamedTempFile> {
    let headers = HeaderMap::new();
    let response = match config.provider {
        Provider::OpenList => {
            let object = storage.openlist_file(config, path).await?;
            storage
                .openlist_media(config, &object.original, &headers)
                .await?
        }
        Provider::WebDav => storage.webdav_file(config, path, &headers).await?,
    };
    let extension = Path::new(name)
        .extension()
        .and_then(|v| v.to_str())
        .unwrap_or("bin");
    download(
        storage,
        response,
        &format!(".{extension}"),
        MAX_SOURCE_BYTES,
    )
    .await
}

fn prepare(source: &Path, output: &Path, original: bool) -> StorageResult<(u32, u32, Option<i64>)> {
    let prepare = || -> anyhow::Result<_> {
        let converted;
        let path = if crate::heif::is_image(source) {
            converted = tempfile::Builder::new()
                .suffix(".jpg")
                .tempfile_in(source.parent().unwrap())?;
            crate::heif::prepare_cloud_display(source, converted.path())?;
            converted.path()
        } else {
            source
        };
        let mut reader = ImageReader::open(path)?.with_guessed_format()?;
        let mut limits = image::Limits::default();
        limits.max_alloc = Some(256 * 1024 * 1024);
        reader.limits(limits);
        let mut decoder = reader.into_decoder()?;
        let (width, height) = decoder.dimensions();
        anyhow::ensure!(
            u64::from(width) * u64::from(height) <= 100_000_000,
            "cloud image exceeds decoding limit"
        );
        let orientation = decoder.orientation().unwrap_or(Orientation::NoTransforms);
        let mut image = DynamicImage::from_decoder(decoder)?;
        image.apply_orientation(orientation);
        let (width, height) = image.dimensions();
        let date = original
            .then(|| crate::photo_date::read_taken_at(source))
            .flatten();
        let image = if width.max(height) > PREVIEW_EDGE {
            image.resize(PREVIEW_EDGE, PREVIEW_EDGE, FilterType::Triangle)
        } else {
            image
        }
        .to_rgb8();
        fs::create_dir_all(output.parent().unwrap())?;
        let mut file = tempfile::NamedTempFile::new_in(output.parent().unwrap())?;
        image::codecs::jpeg::JpegEncoder::new_with_quality(file.as_file_mut(), PREVIEW_QUALITY)
            .encode_image(&image)?;
        file.as_file_mut().flush()?;
        file.as_file().sync_all()?;
        file.persist(output)?;
        Ok((width, height, date))
    };
    prepare().map_err(|_| StorageError::upstream("无法为云端图片生成预览"))
}

pub(super) async fn preview(
    storage: Arc<Storage>,
    config: Config,
    mut entry: CloudEntry,
    thumb: String,
) -> StorageResult<CloudEntry> {
    let output = preview_path(&directory(&storage), &entry.id);
    // A failed or expired thumbnail falls back to a freshly resolved original.
    if !thumb.is_empty()
        && let Ok(response) = storage
            .openlist_media(&config, &thumb, &HeaderMap::new())
            .await
        && let Ok(source) = download(&storage, response, ".jpg", 32 * 1024 * 1024).await
    {
        let path = output.clone();
        if let Ok(Ok((width, height, date))) =
            tokio::task::spawn_blocking(move || prepare(source.path(), &path, false)).await
        {
            entry.width = width;
            entry.height = height;
            entry.taken_at_ms = date;
            return Ok(entry);
        }
    }
    let name = entry.path.rsplit('/').next().unwrap();
    let source = download_original(&storage, &config, &entry.path, name).await?;
    let (width, height, date) =
        tokio::task::spawn_blocking(move || prepare(source.path(), &output, true))
            .await
            .map_err(|_| StorageError::internal("云存储预览处理任务中断"))??;
    entry.width = width;
    entry.height = height;
    entry.taken_at_ms = date;
    Ok(entry)
}

struct TemporaryStream {
    reader: ReaderStream<tokio::fs::File>,
    _file: tempfile::NamedTempFile,
}
impl futures_core::Stream for TemporaryStream {
    type Item = Result<Bytes, io::Error>;
    fn poll_next(mut self: Pin<&mut Self>, cx: &mut Context<'_>) -> Poll<Option<Self::Item>> {
        Pin::new(&mut self.reader).poll_next(cx)
    }
}

pub(super) async fn display_original(
    storage: &Storage,
    image: &ImageRecord,
) -> StorageResult<Response> {
    let source = super::download_original(storage, image).await?;
    let output = tempfile::Builder::new()
        .suffix(".jpg")
        .tempfile_in(directory(storage).join("temporary"))
        .map_err(|_| StorageError::internal("无法准备原图显示文件"))?;
    let output = tokio::task::spawn_blocking(move || {
        crate::heif::prepare_cloud_display(source.path(), output.path())
            .map_err(|_| StorageError::upstream("无法转换云端原图"))?;
        Ok::<_, StorageError>(output)
    })
    .await
    .map_err(|_| StorageError::internal("原图转换任务中断"))??;
    let file = tokio::fs::File::open(output.path())
        .await
        .map_err(|_| StorageError::internal("无法读取原图显示文件"))?;
    let length = file
        .metadata()
        .await
        .map_err(|_| StorageError::internal("无法读取原图显示文件"))?
        .len();
    let mut response = Body::from_stream(TemporaryStream {
        reader: ReaderStream::new(file),
        _file: output,
    })
    .into_response();
    let headers = response.headers_mut();
    headers.insert(header::CONTENT_TYPE, HeaderValue::from_static("image/jpeg"));
    headers.insert(header::CONTENT_LENGTH, HeaderValue::from(length));
    headers.insert(
        header::CACHE_CONTROL,
        HeaderValue::from_static("private, no-cache"),
    );
    Ok(response)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn previews_preserve_detail_up_to_4k_without_upscaling_small_sources() {
        let directory = tempfile::tempdir().unwrap();
        let source = directory.path().join("source.png");
        let output = directory.path().join("preview.jpg");
        for (width, height, expected) in [(4000, 2000, (3840, 1920)), (640, 480, (640, 480))] {
            DynamicImage::new_rgb8(width, height).save(&source).unwrap();
            assert_eq!(
                prepare(&source, &output, true).unwrap(),
                (width, height, None)
            );
            assert_eq!(image::image_dimensions(&output).unwrap(), expected);
        }
    }
}
