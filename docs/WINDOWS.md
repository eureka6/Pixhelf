# Windows 开发与部署

## 实机测试

在资源管理器里双击仓库根目录的 [实机测试.cmd](../实机测试.cmd)。首次启动会安装项目依赖。服务就绪后，浏览器会自动打开 Pixhelf。初次使用时在这个页面创建管理员。保存页面组件或样式即可看到修改，修改 Rust 后关闭窗口再双击启动。测试完成后关闭启动窗口。

启动窗口显示监听地址 `0.0.0.0:5173`。默认端口被占用时，窗口会显示实际使用的端口。同一网络的设备可使用这台电脑的 IP 和显示的端口登录。

实机测试固定使用仓库根目录的 `.pixhelf-preview`。首次使用新版启动器时，已有的 `target/dev/preview` 会整体迁移到新位置，保留图库、账号、外部存储设置和缓存。清理 Cargo 构建产物时数据仍在该目录。每次重启会复用已有缩略图和已经完成同步的外部预览。需要更新远程目录时，在「外部存储」里点击「同步预览」。

也可以运行 `cargo xtask preview --no-open` 启动，然后打开 [本机预览](http://127.0.0.1:5173/) 或从局域网使用这台电脑的 IP。

运行前需要 Node.js 24.10 或较新的 24.x、Rust 1.97.1 MSVC，以及 Visual Studio Build Tools 的 C++ 桌面开发工作负载和 Windows SDK。如果已安装相同版本的 `stable` 工具链，启动脚本会直接使用它。

## 使用自己的图库

在仓库根目录的 PowerShell 启动 Pixhelf 并传入 Windows 路径。首次使用时在网页创建管理员。如果已安装同版本的 `stable`，可将下方命令的 `cargo` 换成 `cargo +stable`。

```powershell
cargo xtask dev -- --gallery-dir 'D:\照片' --cache-dir 'D:\PixhelfData\thumbnails'
```

本机打开 [开发页面](http://127.0.0.1:5173/)。不传路径时，图库和数据分别放在 `target/dev/gallery` 和 `target/dev/cache`。只需重启页面服务时，可加 `--no-build` 复用上一次编译结果。

开发服务默认监听 `0.0.0.0`。手机与电脑连接同一个局域网后，在手机打开 `http://电脑局域网IP:5173/`。按需在 Windows 防火墙的专用网络配置中允许 Vite 的 5173 端口。

开发模式默认跳过中文语义搜索模型下载。需要测试模型时，在 `cargo xtask dev --` 后传入 `--text-search-model true`，也可以传入已下载的模型目录。

## 媒体工具

照片和 HEIC 解码由 Rust 完成。视频探测、缩略图和转码使用 `ffmpeg.exe` 与 `ffprobe.exe`。可以把它们放在 Pixhelf 程序旁、放到 PATH，或设置 `$env:PIXHELF_FFMPEG_DIR` 指向两者所在的目录。使用 `pixhelf.exe --check-media` 验证。

Windows 系统接口提供 CPU、内存和运行时间。网络历史采集使用 Linux sysstat，Windows 上该字段为空。

## 部署

在装有开发工具的 Windows 机器上构建带 React 网页的程序。

```powershell
npm.cmd --prefix frontend ci
cargo build --release --locked
```

将 `target/release/pixhelf.exe` 复制到部署目录，从该目录启动。运行时只需可执行程序和你配置的图库及媒体工具。

```powershell
New-Item -ItemType Directory -Path .\pic -Force
.\pixhelf.exe --gallery-dir .\pic --listen 127.0.0.1:3002
```

打开 [部署页面](http://127.0.0.1:3002/) 完成初始化。需要从旧实例继续使用数据时，停止旧实例后复制原图库和 `.pixhelf-data`，并保持图库的相对目录结构。更新前保留数据目录。

如果经常只更新 React，可先用 `cargo xtask package` 生成带独立 `web/` 的测试包，再用 `cargo xtask package --frontend-only` 单独发布网页。
