# 核心代码导读

本源码包基于当前工作区整理，包含尚未提交的最新源码。项目版本由根目录 `Cargo.toml` 定义，当前为 `0.3.6`。后端采用 Rust / Axum，前端采用 React / TypeScript / Vite。

## 目录与阅读顺序

| 位置 | 内容与入口 |
| --- | --- |
| `src/main.rs`、`src/config.rs`、`src/background.rs` | 服务启动、参数配置、后台扫描与任务调度 |
| `src/web.rs`、`src/web/` | HTTP 路由、图库列表、时间轴、媒体响应、首屏及前端资源服务 |
| `src/gallery.rs`、`src/photo_date.rs`、`src/photo_details.rs` | 图库索引、拍摄日期、照片元信息 |
| `src/thumbs.rs`、`src/heif.rs`、`src/motion.rs`、`src/video.rs`、`src/video_jobs.rs` | 缩略图、HEIF、实况照片、视频与任务队列 |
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
| `build.rs`、`xtask/`、`packaging/` | 前端构建、开发启动、媒体组件编译与打包 |
| `.cargo/`、`rust-toolchain.toml`、各级 `Cargo.toml` / `Cargo.lock` | Cargo 命令别名、工具链及锁定依赖 |
| `frontend/scripts/fixtures/` | Rust 测试引用的媒体样本 |
| `docs/`、`dev/wsl/`、`.forgejo/` | 开发与部署文档、Debian 环境准备和 CI 构建配置 |

建议先读 `src/main.rs` → `src/web.rs` → `src/gallery.rs`，再读 `frontend/src/main.tsx` → `GalleryEntry.tsx` → `App.tsx`，最后按功能查看对应模块。

保留原有目录层级：`build.rs` 引用 `xtask/` 和 `packaging/`，后端引用 `shared/` 和测试媒体样本，前端 Vite 读取 `frontend/` 内的资源。移动或单独拷走某个源码目录会遗漏这些依赖。

## 环境与启动

支持 Linux x86_64 / aarch64，Windows 可使用 WSL Debian。Rust 版本固定为 `1.97.1`，Node.js 版本由 `.node-version` 指定。

除 Rust 工具链外，原生媒体编译需要 C / musl 工具链、NASM、pkg-config、Meson、Ninja、Python 3、curl 和常用归档工具。Debian / WSL Debian 可在项目根目录执行已有的准备脚本，它会安装系统依赖和 Rust 工具链：

```bash
bash dev/wsl/bootstrap-debian.sh
source "$HOME/.cargo/env"
```

其他 Linux 环境的安装清单见 [CI 构建配置](../.forgejo/actions/build-release/action.yml)。已安装系统依赖和 Rust 时，在项目根目录补齐前端工具即可：

```bash
npm --prefix frontend ci
```

启动开发环境：

```bash
cargo xtask dev
```

打开 `http://127.0.0.1:5173`，首次使用在网页创建管理员。默认图库为 `target/dev/gallery`，数据目录为 `target/dev/cache`；开发启动器默认关闭文本搜索模型下载。指定自己的图库可运行：

```bash
cargo xtask dev -- --gallery-dir /path/to/photos --cache-dir /path/to/cache
```

首次构建需要联网获取 Rust 依赖、浏览器媒体资源和原生媒体组件源码。源码包保留依赖锁文件与资源校验信息；前端构建仅需 Node.js，接口开发才需 Rust。

## 构建、检查与再次打包

| 命令 | 用途 |
| --- | --- |
| `cargo xtask frontend` | 构建前端到 `frontend/dist/` |
| `cargo build --release --locked` | 构建内嵌网页与媒体组件的 `target/release/pixhelf` |
| `cargo xtask package` | 生成带程序和外置网页的 `dist/pixhelf-test.tar.gz` |
| `cargo xtask source` | 生成当前工作源码包 `dist/pixhelf-source.tar.gz` 及 SHA-256 校验文件 |
| `cargo test --manifest-path xtask/Cargo.toml --target-dir target/xtask --locked` | 运行构建与打包工具的测试 |
| `cargo test --locked --features external-frontend` | 运行外置网页模式的后端测试，仍需原生媒体编译环境 |

源码包包含 Rust 单元测试与其媒体样本。Git 忽略的本地浏览器检查包未包含在内；文档中的 `--include-local-tests` 仅适用于已另外准备该检查包的环境。

`SOURCE-MANIFEST.sha256` 记录包内每个源文件的摘要。解压后进入 `pixhelf/` 可校验：

```bash
sha256sum -c SOURCE-MANIFEST.sha256
```

包中仅保留源码、构建配置、样本和说明文档，不含用户图库、账号、存储凭据、模型权重、编译缓存、Git 历史、旧压缩包或预编译程序。

更多细节见 [开发指南](DEVELOPMENT.md)、[构建与发布](BUILD.md)、[部署与维护](DEPLOYMENT.md) 和 [第三方组件说明](THIRD_PARTY.md)。
