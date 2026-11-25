//! The complete calendar index is small; photos still use ordinary paged requests.
use axum::{
    Json,
    extract::Query,
    http::HeaderMap,
    response::{IntoResponse, Response},
};

use super::{
    cache::{is_not_modified, not_modified, with_cache_headers},
    models::ImagesQuery,
};
use crate::management::sharing::ReadState;

use crate::protocol::{GalleryTimeline as Timeline, TimelineDay};

pub(super) async fn timeline(
    ReadState(state): ReadState,
    Query(query): Query<ImagesQuery>,
    headers: HeaderMap,
) -> Response {
    let query = match query.normalize() {
        Ok(query) => query,
        Err(status) => return status.into_response(),
    };
    let index = state.index.read().await;
    let mut key = blake3::Hasher::new();
    key.update(index.revision.as_bytes());
    key.update(&[query.kind as u8, query.orientation as u8]);
    key.update(query.album.as_deref().unwrap_or_default().as_bytes());
    let etag = format!("\"timeline-v1-{}\"", key.finalize().to_hex());
    if is_not_modified(&headers, &etag) {
        return not_modified(&etag, "private, no-cache");
    }
    let mut days: Vec<TimelineDay> = Vec::new();
    let mut total = 0;
    for image in &index.timeline_images {
        if !query.matches_filters(image)
            || !query
                .album
                .as_deref()
                .is_none_or(|album| image.belongs_to_album(album))
        {
            continue;
        }
        let date = image.timeline_date().unwrap_or_else(|| "unknown".into());
        if let Some(day) = days.last_mut().filter(|day| day.date == date) {
            day.count += 1;
        } else {
            days.push(TimelineDay {
                date,
                count: 1,
                offset: total,
            });
        }
        total += 1;
    }
    with_cache_headers(
        Json(Timeline {
            revision: index.revision.clone(),
            total,
            days,
        })
        .into_response(),
        &etag,
        "private, no-cache",
    )
}
