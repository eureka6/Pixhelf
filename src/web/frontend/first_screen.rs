use axum::{
    Json,
    extract::Query,
    http::{StatusCode, header},
    response::{IntoResponse, Response},
};
use serde::Deserialize;

use super::super::{
    models::{ImageRequest, ImageSort},
    pagination::image_page,
};
use crate::management::sharing::ReadState;

#[derive(Clone, Debug, PartialEq)]
struct GalleryImage {
    id: String,
    width: u32,
    height: u32,
    date: Option<String>,
}

// Share the exact row and date geometry with the interactive gallery.
#[allow(dead_code)]
#[path = "../../../shared/gallery_layout.rs"]
mod layout;

#[derive(Deserialize)]
pub(crate) struct Dimensions {
    width: f64,
    revision: String,
    #[serde(default = "default_gap")]
    gap: f64,
}

fn default_gap() -> f64 {
    4.0
}

pub(crate) async fn first_screen(
    ReadState(state): ReadState,
    Query(query): Query<Dimensions>,
) -> Result<Response, StatusCode> {
    if !query.width.is_finite()
        || !(160.0..=10_000.0).contains(&query.width)
        || !query.gap.is_finite()
        || !(0.0..=32.0).contains(&query.gap)
    {
        return Err(StatusCode::BAD_REQUEST);
    }
    let index = state.index.read().await;
    if index.revision != query.revision {
        return Err(StatusCode::CONFLICT);
    }
    let images = image_page(
        &index,
        &ImageRequest {
            sort: ImageSort::Timeline,
            ..Default::default()
        },
    );
    let seeds = images
        .items
        .iter()
        .map(|image| GalleryImage {
            id: image.id.clone(),
            width: image.width,
            height: image.height,
            date: image.date.clone(),
        })
        .collect::<Vec<_>>();
    let geometry = layout::timeline_layout(&seeds, query.width, query.gap, true);
    let items = geometry
        .items
        .iter()
        .map(|item| {
            let image = &images.items[item.index];
            serde_json::json!({
                "id": image.id,
                "name": image.name,
                "width": image.width,
                "height": image.height,
                "style": item.style.css(),
            })
        })
        .collect::<Vec<_>>();
    let months = geometry.months.iter().map(|month| serde_json::json!({
        "date": month.date,
        "style": format!("top:{}px;left:{}px;width:{}px;height:{}px", month.top, month.left, month.width, month.height),
    })).collect::<Vec<_>>();
    let days = geometry.groups.iter().map(|day| serde_json::json!({
        "date": day.date,
        "style": format!("top:{}px;left:{}px;width:{}px;height:{}px", day.top, day.left, day.width, day.heading_height),
    })).collect::<Vec<_>>();
    Ok((
        [(header::CACHE_CONTROL, "private, no-store")],
        Json(
            serde_json::json!({"height":geometry.height,"items":items,"months":months,"days":days}),
        ),
    )
        .into_response())
}
