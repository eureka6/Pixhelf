# 开发指南

## 统一用 Release 验收

无论改动涉及哪个模块，都在同一份 Release 程序或由它构建的镜像上验证完整操作。Windows 可以直接双击[实机测试.cmd](../实机测试.cmd)，详见 [Windows 说明](WINDOWS.md)。

Linux 先准备 `rust-toolchain.toml` 指定的 Rust、`.node-version` 指定的 Node.js 和原生媒体编译工具。Debian 用户可参考 [WSL 安装说明](WSL-DEBIAN.md)。首次构建或 npm 锁文件变更后，在仓库根目录执行 `npm --prefix frontend ci`。

```bash
cargo build --release --locked
mkdir -p .pixhelf-preview/gallery
./target/release/pixhelf --listen 127.0.0.1:3002 \
  --gallery-dir .pixhelf-preview/gallery --cache-dir .pixhelf-preview/cache
```

打开 [Pixhelf](http://127.0.0.1:3002/)，首次使用时创建管理员。请用媒体副本验证会改动文件的操作。已有的实机数据保存在 `.pixhelf-preview/`，如需全新环境，可将上面两个目录换成同一个新目录下的 `gallery` 和 `cache`。

`build.rs` 调用 TypeScript 和 Vite 构建生产网页，将网页和资源嵌入程序。页面、媒体和 API 共用一个端口。修改源码后停止旧进程，重新构建并启动新程序。详细流程见[构建与发布](BUILD.md)。

## 验收要点

- 从浏览器进入图库，确认登录、首屏、缩略图和原图加载正常。退出后确认受保护内容要求重新登录。
- 从用户入口走完本次改动涉及的操作。例如整理相册后刷新并核对文件，调整播放逻辑后实际播放、拖动进度并切换视频。
- 涉及持久化时，用相同数据目录重启该版本，核对账号、设置与图库。记录验收的版本、平台、操作和结果。
- Linux 分发时对打包后的可执行文件或最终镜像重复相关操作。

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
| `frontend/vite.config.ts`、`xtask/`、`build.rs` | 网页构建、源码归档和资源嵌入 |

字段、API 调用和错误处理见[接口开发](API.md)。界面版本来自 `frontend/package.json`，发布时与根 `Cargo.toml` 同步更新。

移动端提供「图库 / 相册 / 搜索 / 更多」底部导航，相册支持搜索、分页、收藏、分享、下载、重命名、移动和删除。图片查看器支持缩放、手势、连翻、幻灯片、相似推荐及历史恢复。失败的批量操作保留失败项目，方便重试。

侧栏沿用 0.3.6 的贴边通高布局，只保留「相册 / 收藏 / 回收站」导航，账号和设置位于底部。桌面悬停左上角按钮立即展开预览，移出按钮、品牌和侧栏区域后延迟 60ms 收起；点击按钮固定，再次点击取消固定。Escape 和外部点击关闭悬停预览，已固定的侧栏在切换页面时保留。顶栏随滚动隐藏时，侧栏按钮仍留在左上角。手机点击同一按钮开关抽屉，选择入口、点击遮罩或按 Escape 关闭，收起动画结束后恢复底部导航。点击 Pixhelf 返回图库。收藏页显示收藏的相册、照片和视频，支持独立搜索与分页；回收站支持搜索、单项及批量恢复。访客仅显示相册入口。三个页面均使用独立地址，支持刷新与浏览器前进、后退。

OpenList 照片使用统一图库接口。打开照片后先显示缓存预览，再自动获取原图；原图就绪后更新显示尺寸和画面，下载保留原始文件。云端文件的移动、重命名和删除在 OpenList 完成，前端禁用相应文件操作。同步时原图只用于生成缺失预览，不永久保存在预览缓存中。
