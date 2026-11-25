use std::collections::{BTreeMap, HashMap, HashSet, VecDeque};

use axum::http::StatusCode;
use serde_json::{Value, json};
use tokio::task::JoinSet;

use super::*;

const PAGE_SIZE: u64 = 200;
const MAX_ENTRIES: usize = 250_000;
const PREVIEW_WORKERS: usize = 4;

fn status_view(status: &SyncStatus, cached: usize) -> SyncStatus {
    SyncStatus {
        cached,
        ..status.clone()
    }
}

pub(in crate::storage) async fn status(State(state): State<AppState>) -> StorageResult<Response> {
    let cached = state
        .index
        .read()
        .await
        .images
        .iter()
        .filter(|image| image.cloud.is_some())
        .count();
    let job = state.storage.sync.lock().await;
    Ok(private_json(status_view(&job.status, cached)))
}

pub(in crate::storage) async fn cancel(State(state): State<AppState>) -> StorageResult<Response> {
    let mut job = state.storage.sync.lock().await;
    if let Some(cancel) = job.cancel.take() {
        let _ = cancel.send(());
    }
    Ok(private_json(crate::protocol::OperationResult { ok: true }))
}

pub(in crate::storage) async fn start(State(state): State<AppState>) -> StorageResult<Response> {
    if state.index.read().await.initializing {
        return Err(StorageError::new(
            StatusCode::SERVICE_UNAVAILABLE,
            "initializing",
            "图库正在准备，请稍后同步",
        ));
    }
    let guard = state
        .storage
        .updates
        .clone()
        .try_lock_owned()
        .map_err(|_| {
            StorageError::new(
                StatusCode::CONFLICT,
                "busy",
                "云存储正在同步或保存设置，请稍后重试",
            )
        })?;
    let config = state.storage.configured().await?;
    let cached = state
        .index
        .read()
        .await
        .images
        .iter()
        .filter(|image| image.cloud.is_some())
        .count();
    let (sender, receiver) = oneshot::channel();
    let mut job = state.storage.sync.lock().await;
    job.status = SyncStatus {
        running: true,
        ..SyncStatus::default()
    };
    job.cancel = Some(sender);
    let response = private_json(status_view(&job.status, cached));
    drop(job);
    tokio::spawn(async move {
        // Cancellation only interrupts preparation. Once committing, keep the
        // update lock until both the manifest and the gallery have been published.
        let prepared = tokio::select! {
            result = scan(&state.storage, &config) => result,
            _ = receiver => Err(StorageError::input("同步已停止，保留上次完成的预览")),
        };
        state.storage.sync.lock().await.cancel = None;
        let result = match prepared {
            Ok(manifest) => commit(&state, manifest).await,
            Err(error) => Err(error),
        };
        let mut job = state.storage.sync.lock().await;
        job.status.running = false;
        if let Err(error) = result {
            job.status.error = Some(error.message);
        }
        drop(guard);
    });
    Ok(response)
}

type PreviewTask = (String, Option<CloudEntry>, StorageResult<CloudEntry>);

async fn finish_one(
    storage: &Storage,
    tasks: &mut JoinSet<PreviewTask>,
    entries: &mut BTreeMap<String, CloudEntry>,
) -> StorageResult<()> {
    let (path, previous, result) = tasks
        .join_next()
        .await
        .expect("pending preview task")
        .map_err(|_| StorageError::internal("云存储预览任务中断"))?;
    let mut job = storage.sync.lock().await;
    match result {
        Ok(entry) => {
            entries.insert(path, entry);
            job.status.ready += 1;
        }
        Err(error) => {
            job.status.failed += 1;
            job.status.error = Some(error.message);
            if let Some(previous) = previous {
                entries.insert(path, previous);
            }
        }
    }
    Ok(())
}

async fn scan(storage: &Arc<Storage>, config: &Config) -> StorageResult<Manifest> {
    let directory = directory(storage);
    let path = directory.clone();
    let previous = tokio::task::spawn_blocking(move || read_manifest(&path))
        .await
        .map_err(|_| StorageError::internal("无法读取云存储索引"))??;
    let connection = connection_key(config);
    let previous: HashMap<_, _> = previous
        .entries
        .into_iter()
        .filter(|_| previous.connection == connection)
        .map(|entry| (entry.path.clone(), entry))
        .collect();
    let mut directories = VecDeque::from([(String::from("/"), 0usize)]);
    let mut visited = HashSet::new();
    let mut entries = BTreeMap::new();
    let mut tasks = JoinSet::new();
    let mut examined = 0usize;
    while let Some((path, depth)) = directories.pop_front() {
        if !visited.insert(path.clone()) {
            continue;
        }
        if depth > 64 {
            return Err(StorageError::upstream("云存储目录层级超过同步限制"));
        }
        let mut page = 1u64;
        loop {
            let data = storage
                .api(
                    config,
                    "fs/list",
                    Some(json!({
                        "path":config.remote_path(&path)?, "password":config.directory_password,
                        "page":page, "per_page":PAGE_SIZE, "refresh":false,
                    })),
                )
                .await?;
            let total = data
                .get("total")
                .and_then(Value::as_u64)
                .ok_or_else(|| StorageError::upstream("OpenList 目录信息无效"))?;
            let values = match data.get("content") {
                Some(Value::Array(values)) => values.as_slice(),
                Some(Value::Null) if total == 0 => &[],
                _ => return Err(StorageError::upstream("OpenList 文件列表无效")),
            };
            if values.len() > PAGE_SIZE as usize
                || (values.is_empty() && (page - 1) * PAGE_SIZE < total)
            {
                return Err(StorageError::upstream(
                    "OpenList 返回的目录分页不完整，请稍后重试",
                ));
            }
            for value in values {
                examined += 1;
                if examined > MAX_ENTRIES {
                    return Err(StorageError::upstream(
                        "本次云存储同步超过 250000 个目录项，请缩小根目录后重试",
                    ));
                }
                let name = value.get("name").and_then(Value::as_str).unwrap_or("");
                if name.is_empty()
                    || name.contains(['/', '\\'])
                    || name == "."
                    || name == ".."
                    || name.chars().any(char::is_control)
                {
                    storage.sync.lock().await.status.skipped += 1;
                    continue;
                }
                let child = format!("{}/{name}", path.trim_end_matches('/'));
                if config::normalize_path(&child).is_err() {
                    storage.sync.lock().await.status.skipped += 1;
                    continue;
                }
                if value.get("is_dir").and_then(Value::as_bool) == Some(true) {
                    directories.push_back((child, depth + 1));
                    continue;
                }
                if !crate::gallery::is_supported_image(Path::new(name)) {
                    storage.sync.lock().await.status.skipped += 1;
                    continue;
                }
                let size = value.get("size").and_then(Value::as_u64).unwrap_or(0);
                let modified = value.get("modified").and_then(Value::as_str).unwrap_or("");
                if modified.len() > 256 {
                    return Err(StorageError::upstream("OpenList 图片时间信息无效"));
                }
                let id = entry_id(&connection, &child, size, modified, PREVIEW_VERSION);
                storage.sync.lock().await.status.scanned += 1;
                let old = previous
                    .get(&child)
                    .filter(|entry| preview_path(&directory, &entry.id).is_file())
                    .cloned();
                if let Some(entry) = old.as_ref().filter(|entry| entry.id == id) {
                    entries.insert(child, entry.clone());
                    storage.sync.lock().await.status.ready += 1;
                    continue;
                }
                let entry = CloudEntry {
                    id,
                    preview_version: PREVIEW_VERSION,
                    path: child.clone(),
                    size,
                    modified: modified.into(),
                    width: 0,
                    height: 0,
                    taken_at_ms: None,
                };
                let thumb = value
                    .get("thumb")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .to_owned();
                let source = storage.clone();
                let config = config.clone();
                tasks.spawn(async move {
                    let result = tokio::time::timeout(
                        std::time::Duration::from_secs(120),
                        media::preview(source, config, entry, thumb),
                    )
                    .await
                    .unwrap_or_else(|_| {
                        Err(StorageError::upstream("云端图片预览准备超时，请重试同步"))
                    });
                    (child, old, result)
                });
                if tasks.len() >= PREVIEW_WORKERS {
                    finish_one(storage, &mut tasks, &mut entries).await?;
                }
            }
            if page * PAGE_SIZE >= total {
                break;
            }
            page += 1;
        }
    }
    while !tasks.is_empty() {
        finish_one(storage, &mut tasks, &mut entries).await?;
    }
    Ok(Manifest {
        version: 1,
        connection,
        updated_at: std::time::SystemTime::now()
            .duration_since(UNIX_EPOCH)
            .unwrap_or_default()
            .as_secs(),
        entries: entries.into_values().collect(),
    })
}

async fn commit(state: &AppState, manifest: Manifest) -> StorageResult<()> {
    let path = directory(&state.storage);
    let retained = manifest
        .entries
        .iter()
        .map(|entry| format!("{}.jpg", entry.id))
        .collect::<HashSet<_>>();
    tokio::task::spawn_blocking(move || write_manifest(&path, &manifest))
        .await
        .map_err(|_| StorageError::internal("无法保存云存储索引"))??;
    reload(state).await?;
    let path = directory(&state.storage).join("previews");
    tokio::task::spawn_blocking(move || {
        for entry in fs::read_dir(path).into_iter().flatten().flatten() {
            if entry.file_type().is_ok_and(|kind| kind.is_file())
                && entry
                    .path()
                    .extension()
                    .is_some_and(|extension| extension == "jpg")
                && !retained.contains(&entry.file_name().to_string_lossy().into_owned())
            {
                let _ = fs::remove_file(entry.path());
            }
        }
    })
    .await
    .map_err(|_| StorageError::internal("云存储预览清理任务中断"))?;
    Ok(())
}
