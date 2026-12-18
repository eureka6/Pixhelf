# 核心代码导读

项目版本由根目录 `Cargo.toml` 定义。后端采用 Rust / Axum，前端采用 React / TypeScript / Vite。

## 目录与阅读顺序

| 位置 | 内容与入口 |
| --- | --- |
| `src/main.rs`、`src/config.rs`、`src/background.rs` | 服务启动、参数配置、后台扫描与任务调度 |
| `src/web.rs`、`src/web/` | HTTP 路由、图库列表、时间轴、媒体响应、首屏及前端资源服务 |
| `src/gallery.rs`、`src/photo_date.rs`、`src/photo_details.rs` | 图库索引、拍摄日期、照片元信息 |
| `src/thumbs.rs`、`src/heif.rs`、`src/motion.rs`、`src/video.rs` | 缩略图、HEIF、实况照片与视频元数据 |
| `src/similarity.rs`、`src/text_search.rs`、`src/text_search/` | 相似图片检索、中文自然语言搜索及模型加载 |
| `src/auth/`、`src/management/` | 登录与访客权限、相册、目录、上传、下载和分享 |
| `src/storage/`、`src/monitor/`、`src/support/` | 外部存储与 OpenList 同步、系统采样、缓存和同步工具 |
| `frontend/src/main.tsx`、`GalleryEntry.tsx`、`App.tsx` | 浏览器入口、页面组装与图库交互 |
| `frontend/src/Albums.tsx`、`SearchDialog.tsx`、`PhotoTimeline.tsx` | 相册、搜索和时间轴 |
| `frontend/src/ImageViewer.tsx`、`VideoViewer.tsx`、`useViewer*.ts` | 图片与视频查看器、手势、预加载及推荐 |
| `frontend/src/api.ts`、`api/`、`types.ts`、`HomeHeader.tsx`、`galleryHistory.ts` | 业务接口调用、界面类型、页面导航与历史恢复 |
| `shared/api.rs`、`shared/api/` | 后端请求、响应和数据校验，见[接口开发](API.md) |
| `frontend/src/`、`frontend/bridge/` | React 组件、CSS、媒体逻辑与首屏脚本 |
| `shared/gallery_layout.rs` | 服务端首屏布局算法；交互布局见 frontend/src/justified.ts |
| `build.rs`、`xtask/`、`packaging/` | 网页嵌入、源码归档、媒体组件编译与打包 |
| `.cargo/`、`rust-toolchain.toml`、各级 `Cargo.toml` / `Cargo.lock` | Cargo 命令别名、工具链及锁定依赖 |
| `docs/`、`dev/wsl/`、`.github/workflows/` | 开发与部署文档、Debian 环境准备和 CI 构建配置 |

建议先读 `src/main.rs` → `src/web.rs` → `src/gallery.rs`，再读 `frontend/src/main.tsx` → `GalleryEntry.tsx` → `App.tsx`，最后按功能查看对应模块。

`build.rs` 引用 `packaging/` 中的资源打包逻辑，使用 `frontend/` 下的源文件构建网页。HTTP 服务通过 `shared/` 引用协议和布局代码。迁移时请保留原有目录层级。

## 构建与运行

`cargo build --release --locked` 生成内嵌网页的 Pixhelf 程序。使用最终程序打开图库，按[开发指南](DEVELOPMENT.md)验收。Windows 可双击[实机测试.cmd](../实机测试.cmd)。环境准备见 [Windows](WINDOWS.md) 和 [WSL Debian](WSL-DEBIAN.md)。

`cargo xtask source` 生成当前工作区的源码包 `dist/pixhelf-source.tar.gz` 和 SHA-256 校验文件。解压后在 `pixhelf/` 内运行 `sha256sum -c SOURCE-MANIFEST.sha256` 核对文件。

更多细节见[构建与发布](BUILD.md)、[部署与维护](DEPLOYMENT.md)和[第三方组件说明](THIRD_PARTY.md)。
