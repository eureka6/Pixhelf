# 加载与缓存

前端使用 React。开发通过 Vite 热更新，生产页面按登录入口、图库、设置和上传拆分 JavaScript。

| 路径 | 行为 |
| --- | --- |
| 登录与初始数据 | 可复用后端注入的会话和首屏数据；独立前端通过 API 初始化。图库模块与首次扫描并行准备。 |
| 首屏 | `frontend/bridge/firstScreen.js` 在 React 就绪前可展示服务端计算的首屏布局。历史恢复时跳过该流程。服务端布局在 `shared/gallery_layout.rs`，React 布局在 `frontend/src/justified.ts` 和 `galleryTimeline.ts`。 |
| 静态资源 | 发布资源具有版本路径和校验清单，JS / CSS 使用 Brotli；完整外置资源包校验后切换，失败时继续提供上一版本。 |
| 图库 | 按需分页、虚拟窗口和方向预取，限制同时挂载和加载的图片数量。见 `JustifiedGallery.tsx`、`galleryWindow.ts`、`galleryLoading.ts`。 |
| 时间轴与历史 | 日期索引返回分页偏移；导航保存照片锚点、筛选和浏览来源，取消过时请求。见 `app/`、`galleryHistory.ts`、`viewerHistory.ts`。 |
| 原图 | 本地与云端图片均自动加载原图。先显示缓存预览，原图准备好后替换；失败保留预览并提供重试。相邻图片预取遵循网络策略。见 `viewerAssets.ts`、`useViewerPreloads.ts`、`mediaUrls.ts`。 |
| 解码与缓存 | 大图可在 Worker 中生成适合视口的位图，关闭或切换时释放过时任务。缓存有数量限制，避免无限累积。见 `viewerBitmapDecoder.ts`、`viewerOriginalCache.ts`。 |
| 媒体 | 视频和 Live Photo 保留独立解码及播放器复用；Range 请求按需读取，失败或取消时释放下载。见 `mediaSource.ts`、`mediaPlayer.ts`、`livePhotoCache.ts`。 |
| 轮询 | 隐藏、离线或离开页面时取消，恢复后刷新；过时请求不能重启已停止的轮询。见 `app/visiblePolling.ts`。 |

运行本地浏览器检查的方法见[开发指南](DEVELOPMENT.md)。比较性能时使用相同媒体、设备、浏览器和限速参数，同时记录请求数、传输量和耗时；小型夹具不能代表实际大图或远程存储延迟。

反向代理应保留 `Content-Encoding`、`Cache-Control`、`ETag`、`Vary`，并正确转发 Range。公共长期缓存仅用于版本化 `/assets/`，鉴权后的媒体与条件请求仍校验会话和可见范围。
