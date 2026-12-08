# 开发指南

Pixhelf 使用 Rust / Axum 提供 API，React / TypeScript / Vite 提供界面。同一个仓库中，前后端分别安装依赖、构建和启动；正式发布仍可把网页嵌入一个 Rust 程序。

Windows 原生工具链、监听地址和发布步骤见 [Windows 开发与部署](WINDOWS.md)。

## 启动开发环境

安装 `rust-toolchain.toml` 指定的 Rust 和 `.node-version` 指定的 Node.js，然后在项目根目录执行：

```bash
npm --prefix frontend ci
cargo xtask dev
```

开发服务默认监听 `0.0.0.0`。本机打开 `http://127.0.0.1:5173`，局域网设备打开 `http://开发机器的IP:5173`。启动器运行 Vite 和 `external-frontend` 后端，通过 `/api` 同源代理连接到 `127.0.0.1:3002`。首次使用在网页创建管理员。默认图库为 `target/dev/gallery`，数据目录为 `target/dev/cache`，默认关闭文本搜索模型下载。停止启动器会同时停止两个进程。

开发服务接受任意主机名。局域网设备可以用指向开发机的域名或 IP 访问。

```bash
cargo xtask dev -- --gallery-dir /path/to/photos --cache-dir /path/to/cache
```

`--host` 设置监听地址，`--port` 设置后端端口，`--web-port` 设置 Vite 端口，`--no-build` 复用已有后端，`--binary PATH` 指定已有的外置资源版程序。修改 TSX / CSS 时由 Vite 热更新，不触发 Rust 编译；修改后端后重启开发命令。

也可以在两个终端分别启动：

```bash
# 终端 1：无需前端产物即可启动后端
cargo run --locked --features external-frontend -- --api-only --listen 0.0.0.0:3002 --text-search-model false

# 终端 2：仅需要 Node.js
npm --prefix frontend run dev
```

`PIXHELF_API_TARGET` 可更改代理目标；也可复制 `frontend/.env.example` 为 `frontend/.env.local`。登录、上传、原图和媒体 Range 请求都经过同源代理，保留 Cookie、Origin 和 CSRF 校验。若部署配置固定了 `PIXHELF_PUBLIC_URL`，开发后端应使用开发页面的实际地址或不设置该固定地址。

前端先使用 HTML 内的可选首屏数据；独立启动时通过 `/api/auth/session` 读取会话，再请求图库、图片和后台状态。不再依赖后端注入 HTML 才能正常登录或浏览。

Linux 后端首次构建会编译原生媒体组件，需要 C / musl 工具链、NASM、pkg-config、Meson、Ninja 和 Python。安装清单见[构建流程](../.forgejo/actions/build-release/action.yml)，WSL 用户见[迁移说明](WSL-DEBIAN.md)。Windows 使用 MSVC 编译，通过本机 FFmpeg 处理视频。只开发前端并连接现有后端时，可单独运行 Vite。

## 修改入口

| 位置 | 职责 |
| --- | --- |
| `frontend/src/main.tsx`、`GalleryEntry.tsx`、`GalleryApp.tsx` | 会话初始化、首次扫描等待、React 挂载 |
| `frontend/src/App.tsx`、`app/` | 页面组装、数据分页、轮询、查看器与历史协调 |
| `frontend/src/HomeHeader.tsx`、`Sidebar.tsx`、`useSidebarNavigation.ts` | 顶栏、底部导航、侧栏与触发行为 |
| `frontend/src/Albums.tsx`、`TrashView.tsx`、`SearchDialog.tsx` | 相册、回收站、搜索 |
| `frontend/src/JustifiedGallery.tsx`、`justified.ts`、`galleryTimeline.ts`、`PhotoTimeline.tsx` | 图片排版、虚拟窗口、日期导航 |
| `frontend/src/ImageViewer.tsx`、`VideoViewer.tsx`、`useViewer*.ts` | 查看器、手势、预加载、推荐和返回 |
| `frontend/src/management.tsx`、`SelectableGallery.tsx`、`DirectoryTree.tsx`、`UploadDialog.tsx` | 管理状态、多选、文件操作和上传 |
| `frontend/src/auth.ts`、`AuthPage.tsx`、`SettingsDialog.tsx`、`CloudSettings.tsx` | 登录、账号、分类、访客和云存储 |
| `frontend/src/api.ts`、`api/`、`types.ts` | 类型化请求、响应校验、取消、超时和统一错误 |
| `frontend/src/*.css`、`assets/` | 样式、图标、默认分类 |
| `frontend/src/media*.ts`、`livePhoto*.ts` | 视频、Live Photo 和媒体解码 |
| `shared/api.rs`、`shared/api/` | 后端 HTTP 数据契约 |
| `src/web/`、`src/auth/`、`src/management/`、`src/storage/` | 后端接口、权限和业务校验 |
| `frontend/vite.config.ts`、`xtask/`、`build.rs` | 开发代理、构建、资源清单和发布打包 |

字段、API 调用和错误处理见[接口开发](API.md)。界面版本来自 `frontend/package.json`，发布时与根 `Cargo.toml` 同步更新。

移动端提供「图库 / 相册 / 搜索 / 更多」底部导航，相册支持搜索、分页、收藏、分享、下载、重命名、移动和删除。图片查看器支持缩放、手势、连翻、幻灯片、相似推荐及历史恢复。失败的批量操作保留失败项目，方便重试。

侧栏沿用 0.3.6 的贴边通高布局，只保留「相册 / 收藏 / 回收站」导航，账号和设置位于底部。桌面悬停左上角按钮立即展开预览，移出按钮、品牌和侧栏区域后延迟 60ms 收起；点击按钮固定，再次点击取消固定。Escape 和外部点击关闭悬停预览，已固定的侧栏在切换页面时保留。顶栏随滚动隐藏时，侧栏按钮仍留在左上角。手机点击同一按钮开关抽屉，选择入口、点击遮罩或按 Escape 关闭，收起动画结束后恢复底部导航。点击 Pixhelf 返回图库。收藏页显示收藏的相册、照片和视频，支持独立搜索与分页；回收站支持搜索、单项及批量恢复。访客仅显示相册入口。三个页面均使用独立地址，支持刷新与浏览器前进、后退。

OpenList 照片使用统一图库接口。打开照片后先显示缓存预览，再自动获取原图；原图就绪后更新显示尺寸和画面，下载保留原始文件。云端文件的移动、重命名和删除在 OpenList 完成，前端禁用相应文件操作。同步时原图只用于生成缺失预览，不永久保存在预览缓存中。

## 构建与验证

```bash
npm --prefix frontend run typecheck
npm --prefix frontend run build
cargo test --manifest-path xtask/Cargo.toml --target-dir target/xtask --locked
cargo test --locked --features external-frontend
PIXHELF_SKIP_FRONTEND_BUILD=1 cargo test --locked
```

`npm run build` 输出 `frontend/dist` 及 `manifest.json`；`cargo xtask frontend` 使用同一 Vite 构建并原子替换输出目录。`--dev` 禁用压缩，`--output PATH` 指定目录，`--assets-only` 复用现有 dist；更新生产 CSS 应重新构建，以正确处理 CSS 中的资源链接。

`external-frontend` 跳过网页编译和嵌入。`--api-only` 不读取网页目录；不加该参数则从程序旁的 `web/` 或 `--frontend-dir PATH` 加载完整网页包。外置模式校验资源清单后发布，保留当前及上一版本；不完整更新不会替换正在使用的版本。

默认 `cargo build --release --locked` 构建并嵌入 React 网页。已单独构建前端时，`PIXHELF_SKIP_FRONTEND_BUILD=1` 复用 dist。外置测试包和源码迁移包见[构建说明](BUILD.md)。

本地浏览器检查包位于 Git 忽略的 `frontend/.local-tests/react/`，新检出的源码不包含它；准备好检查包后，安装浏览器并执行：

```bash
npm --prefix frontend/.local-tests/react/tests ci
node frontend/.local-tests/react/tests/node_modules/playwright-core/cli.js install chromium
npm --prefix frontend run test:local -- gallery albums management history viewer cloud-storage --no-build
```

浏览器检查使用手机和桌面视口，报告写入 `target/frontend-tests/`。后端 HTTP 测试覆盖嵌入和外置资源、登录、权限、缓存与媒体请求；云存储测试需要允许监听本机临时端口。
