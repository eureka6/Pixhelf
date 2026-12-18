# 加载与缓存

React 页面按登录入口、图库、设置和上传拆分 JavaScript。

| 路径 | 行为 |
| --- | --- |
| 登录与初始数据 | 优先复用页面内的会话和首屏数据，缺失时通过 API 初始化。图库模块与首次扫描并行准备。 |
| 首屏 | `frontend/bridge/firstScreen.js` 在 React 就绪前可展示服务端计算的首屏布局。历史恢复时跳过该流程。服务端布局在 `shared/gallery_layout.rs`，React 布局在 `frontend/src/justified.ts` 和 `galleryTimeline.ts`。 |
| 静态资源 | 网页资源随程序嵌入，按内容生成版本路径。JS 和 CSS 支持 Brotli 压缩。 |
| 图库 | 按需分页、虚拟窗口和方向预取，限制同时挂载和加载的图片数量。见 `JustifiedGallery.tsx`、`galleryWindow.ts`、`galleryLoading.ts`。 |
| 时间轴与历史 | 日期索引返回分页偏移；导航保存照片锚点、筛选和浏览来源，取消过时请求。见 `app/`、`galleryHistory.ts`、`viewerHistory.ts`。 |
| 原图 | 本地与云端图片均自动加载原图。先显示缓存预览，原图准备好后替换；失败保留预览并提供重试。相邻图片预取遵循网络策略。见 `viewerAssets.ts`、`useViewerPreloads.ts`、`mediaUrls.ts`。 |
| 解码与缓存 | 大图可在 Worker 中生成适合视口的位图，关闭或切换时释放过时任务。缓存有数量限制，避免无限累积。见 `viewerBitmapDecoder.ts`、`viewerOriginalCache.ts`。 |
| 媒体 | 视频和 Live Photo 保留独立解码及播放器复用；Range 请求按需读取，失败或取消时释放下载。见 `mediaSource.ts`、`mediaPlayer.ts`、`livePhotoCache.ts`。 |
| 轮询 | 隐藏、离线或离开页面时取消，恢复后刷新；过时请求不能重启已停止的轮询。见 `app/visiblePolling.ts`。 |

在[最终 Release 程序](DEVELOPMENT.md)上检查加载表现。比较性能时使用相同媒体、设备、浏览器和限速参数，同时记录请求数、传输量和耗时；小型夹具不能代表实际大图或远程存储延迟。

## 服务端内存

Docker 镜像内的 SigLIP 2 权重和分词器合计约 1.43 GiB。启动时会读取完整文件计算索引指纹。Linux 上每读完 64 MiB 就提示内核回收已读的文件页，实际回收时机由内核决定。

建索引和以图搜图使用图片编码器，文字查询使用文本编码器。两者按需切换，同时只保留一个。文本查询只读取当前词元对应的向量，避免复制完整的 750 MiB 词表。模型指纹和磁盘向量格式保持兼容。

后台每 5 秒检查一次。模型和解压后的播放器资源各自空闲满 20 秒后释放。Linux 还会释放空闲的 FFmpeg 和 FFprobe 内存文件，并提示内核回收模型文件缓存。已有的图片向量和最近的查询向量继续保留。切换编码器或空闲后，首次未命中缓存的查询需要重新加载模型。

观察容器内存时，可用 `docker stats --no-stream` 分别记录建索引、搜索、后台任务结束约 30 秒后的读数。若查看 cgroup v2 的 `memory.stat`，`anon` 表示匿名内存，`file` 包括文件缓存和共享内存，`shmem` 已计入 `file`。图库规模、并发解码和系统缓存都会影响实测值。

## 反向代理

反向代理应保留 `Content-Encoding`、`Cache-Control`、`ETag`、`Vary`，并正确转发 Range。公共长期缓存仅用于版本化 `/assets/`，鉴权后的媒体与条件请求仍校验会话和可见范围。
