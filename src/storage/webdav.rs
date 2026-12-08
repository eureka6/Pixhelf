use std::{borrow::Cow, collections::BTreeMap};

use axum::http::{HeaderMap, Method, StatusCode, header};
use percent_encoding::percent_decode_str;
use quick_xml::{events::Event, name::ResolveResult, reader::NsReader};
use reqwest::{RequestBuilder, Url};
use serde::Deserialize;
use time::{OffsetDateTime, format_description::well_known::Rfc3339};

use super::{
    Config, RemoteEntry, Storage, StorageError, StorageResult,
    client::read_response,
    config::{self, AuthMode},
    forward_file_headers,
};

const PROPERTIES: &str = r#"<?xml version="1.0" encoding="UTF-8"?>
<d:propfind xmlns:d="DAV:"><d:prop><d:resourcetype/><d:getcontentlength/>
<d:getlastmodified/><d:getetag/></d:prop></d:propfind>"#;
const MAX_LIST_BYTES: usize = 32 * 1024 * 1024;
const MAX_FILE_REDIRECTS: usize = 5;

#[cfg(test)]
mod regression;

#[derive(Deserialize)]
struct MultiStatus {
    #[serde(rename = "response", default)]
    responses: Vec<DavResponse>,
}

#[derive(Deserialize)]
struct DavResponse {
    href: String,
    status: Option<String>,
    #[serde(rename = "propstat", default)]
    properties: Vec<PropStat>,
}

#[derive(Deserialize)]
struct PropStat {
    status: String,
    prop: DavProperties,
}

#[derive(Deserialize)]
struct DavProperties {
    #[serde(rename = "resourcetype")]
    resource_type: Option<ResourceType>,
    #[serde(rename = "getcontentlength")]
    size: Option<String>,
    #[serde(rename = "getlastmodified")]
    modified: Option<String>,
    #[serde(rename = "getetag")]
    etag: Option<String>,
}

#[derive(Deserialize)]
struct ResourceType {
    collection: Option<serde::de::IgnoredAny>,
}

impl Storage {
    pub(super) async fn webdav_directory(
        &self,
        config: &Config,
        path: &str,
        include_children: bool,
    ) -> StorageResult<Vec<RemoteEntry>> {
        let url = resource_url(config, path, true)?;
        let request = self
            .api_client
            .request(
                Method::from_bytes(b"PROPFIND").expect("static method"),
                url.clone(),
            )
            .header("Depth", if include_children { "1" } else { "0" })
            .header(header::CONTENT_TYPE, "application/xml; charset=utf-8")
            .body(PROPERTIES);
        let response = authenticate(config, request)
            .send()
            .await
            .map_err(|_| StorageError::upstream("无法连接 WebDAV，请检查地址及网络"))?;
        if response.status() != StatusCode::MULTI_STATUS {
            return Err(status_error(response.status()));
        }
        let response = read_response(response, MAX_LIST_BYTES).await?;
        parse_directory(&url, &response)
    }

    pub(super) async fn webdav_file(
        &self,
        config: &Config,
        path: &str,
        headers: &HeaderMap,
    ) -> StorageResult<reqwest::Response> {
        let base = Url::parse(&config.url).expect("validated URL");
        let mut url = resource_url(config, path, false)?;
        for _ in 0..=MAX_FILE_REDIRECTS {
            let mut request =
                forward_file_headers(self.webdav_media_client.get(url.clone()), headers);
            // Signed media redirects may leave the WebDAV endpoint.
            if url.origin() == base.origin() && url.path().starts_with(base.path()) {
                request = authenticate(config, request);
            }
            let response = request
                .send()
                .await
                .map_err(|_| StorageError::upstream("无法读取 WebDAV 文件"))?;
            match response.status() {
                StatusCode::MOVED_PERMANENTLY
                | StatusCode::FOUND
                | StatusCode::SEE_OTHER
                | StatusCode::TEMPORARY_REDIRECT
                | StatusCode::PERMANENT_REDIRECT => {
                    url = redirect_url(&url, response.headers())?;
                }
                StatusCode::NOT_MODIFIED | StatusCode::RANGE_NOT_SATISFIABLE => {
                    return Ok(response);
                }
                status if status.is_success() => return Ok(response),
                status => return Err(status_error(status)),
            }
        }
        Err(StorageError::upstream("WebDAV 文件重定向次数过多"))
    }
}

fn redirect_url(current: &Url, headers: &HeaderMap) -> StorageResult<Url> {
    let target = headers
        .get(header::LOCATION)
        .and_then(|location| location.to_str().ok())
        .and_then(|location| current.join(location).ok())
        .ok_or_else(|| StorageError::upstream("WebDAV 文件重定向地址无效"))?;
    config::http_url(target.as_str())
        .map_err(|_| StorageError::upstream("WebDAV 文件重定向地址无效"))
}

fn resource_url(config: &Config, path: &str, collection: bool) -> StorageResult<Url> {
    let mut url = Url::parse(&config.url).expect("validated URL");
    let path = config.remote_path(path)?;
    if path != "/" {
        let mut segments = url.path_segments_mut().expect("validated HTTP URL");
        segments.pop_if_empty().extend(path[1..].split('/'));
        if collection {
            segments.push("");
        }
    }
    Ok(url)
}

fn authenticate(config: &Config, request: RequestBuilder) -> RequestBuilder {
    if config.auth_mode == AuthMode::Password {
        return request.basic_auth(&config.username, Some(&config.secret));
    }
    request
}

fn status_error(status: StatusCode) -> StorageError {
    match status {
        StatusCode::UNAUTHORIZED => StorageError::new(
            StatusCode::UNPROCESSABLE_ENTITY,
            "remote_auth",
            "WebDAV 认证失败，请检查用户名和密码",
        ),
        StatusCode::FORBIDDEN => StorageError::new(
            StatusCode::FORBIDDEN,
            "remote_permission",
            "WebDAV 无权访问此目录或文件，请检查读取权限",
        ),
        StatusCode::NOT_FOUND => StorageError::new(
            StatusCode::NOT_FOUND,
            "remote_missing",
            "WebDAV 文件或目录不存在，请检查服务地址和图片根目录",
        ),
        StatusCode::TOO_MANY_REQUESTS => StorageError::new(
            StatusCode::TOO_MANY_REQUESTS,
            "remote_busy",
            "WebDAV 请求过于频繁，请稍后重试",
        ),
        StatusCode::OK | StatusCode::METHOD_NOT_ALLOWED | StatusCode::NOT_IMPLEMENTED => {
            StorageError::input("此地址未返回 WebDAV 目录，请填写完整的 WebDAV 服务地址")
        }
        status if status.is_redirection() => {
            StorageError::input("WebDAV 地址发生重定向，请填写重定向后的地址")
        }
        _ => StorageError::upstream("WebDAV 暂时无法读取文件或目录，请稍后重试"),
    }
}

fn parse_directory(collection: &Url, xml: &[u8]) -> StorageResult<Vec<RemoteEntry>> {
    let invalid = || StorageError::upstream("WebDAV 返回的目录信息无效");
    let mut reader = NsReader::from_reader(xml);
    loop {
        match reader.read_resolved_event().map_err(|_| invalid())? {
            (ResolveResult::Bound(namespace), Event::Start(root))
                if namespace.as_ref() == b"DAV:"
                    && root.local_name().as_ref() == b"multistatus" =>
            {
                break;
            }
            (_, Event::Decl(_) | Event::Comment(_) | Event::PI(_)) => {}
            (_, Event::Text(text)) if text.iter().all(u8::is_ascii_whitespace) => {}
            _ => return Err(invalid()),
        }
    }
    let response: MultiStatus = quick_xml::de::from_reader(xml).map_err(|_| invalid())?;
    let directory = path_segments(collection).ok_or_else(invalid)?;
    let mut found_collection = false;
    let mut entries = BTreeMap::new();
    for item in response.responses {
        let Some(url) = collection.join(item.href.trim()).ok().filter(|url| {
            url.origin() == collection.origin()
                && url.username().is_empty()
                && url.password().is_none()
                && url.query().is_none()
                && url.fragment().is_none()
        }) else {
            continue;
        };
        let Some(segments) = path_segments(&url) else {
            continue;
        };
        let Some(relative) = segments.strip_prefix(directory.as_slice()) else {
            continue;
        };
        if relative.len() > 1 {
            continue;
        }
        if let Some(status) = item.status.as_deref().and_then(property_status)
            && !status.is_success()
        {
            if relative.is_empty() {
                return Err(status_error(status));
            }
            continue;
        }
        let mut successful = item.properties.into_iter().filter_map(|group| {
            property_status(&group.status)
                .is_some_and(|status| status.is_success())
                .then_some(group.prop)
        });
        let Some(mut properties) = successful.next() else {
            continue;
        };
        for group in successful {
            properties.resource_type = properties.resource_type.or(group.resource_type);
            properties.size = properties.size.or(group.size);
            properties.modified = properties.modified.or(group.modified);
            properties.etag = properties.etag.or(group.etag);
        }
        let is_dir = properties.resource_type.map_or_else(
            || url.path().ends_with('/'),
            |resource_type| resource_type.collection.is_some(),
        );
        let Some(name) = relative.first() else {
            found_collection |= is_dir;
            continue;
        };
        let entry = RemoteEntry {
            name: name.to_string(),
            is_dir,
            size: properties
                .size
                .and_then(|size| size.trim().parse().ok())
                .unwrap_or(0),
            modified: properties
                .modified
                .as_deref()
                .and_then(modified_time)
                .unwrap_or_default(),
            thumbnail: String::new(),
            etag: properties.etag.filter(|tag| {
                !tag.is_empty() && tag.len() <= 256 && !tag.chars().any(char::is_control)
            }),
        };
        if entry.child_path("/").is_some() {
            entries.insert(entry.name.clone(), entry);
        }
    }
    if !found_collection {
        return Err(StorageError::input(
            "WebDAV 图片根目录无法读取，请检查路径和读取权限",
        ));
    }
    Ok(entries.into_values().collect())
}

fn path_segments(url: &Url) -> Option<Vec<Cow<'_, str>>> {
    let path = url.path().trim_matches('/');
    if path.is_empty() {
        return Some(Vec::new());
    }
    path.split('/')
        .map(|segment| {
            let decoded = percent_decode_str(segment).decode_utf8().ok()?;
            (!decoded.is_empty()
                && !decoded.contains(['/', '\\'])
                && !decoded.chars().any(char::is_control))
            .then_some(decoded)
        })
        .collect()
}

fn property_status(status: &str) -> Option<StatusCode> {
    StatusCode::from_bytes(status.split_ascii_whitespace().nth(1)?.as_bytes()).ok()
}

fn modified_time(value: &str) -> Option<String> {
    httpdate::parse_http_date(value.trim())
        .map(OffsetDateTime::from)
        .ok()
        .or_else(|| OffsetDateTime::parse(value.trim(), &Rfc3339).ok())?
        .format(&Rfc3339)
        .ok()
}
