# Windows 构建与部署

## 实机运行

准备 Node.js 24.x（至少 24.10）、Rust 1.97.1 MSVC、Visual Studio Build Tools 的 C++ 桌面开发工作负载和 Windows SDK。

双击项目根目录的 [实机测试.cmd](../实机测试.cmd)。首次启动会安装构建依赖。脚本执行 `cargo build --release --locked`，成功后直接启动 `target\release\pixhelf.exe` 并打开浏览器。修改代码后关闭旧实例，重新双击即可。命令行可用 `.\实机测试.cmd --no-open` 跳过自动打开浏览器。

- 默认地址为 [http://127.0.0.1:3002/](http://127.0.0.1:3002/)。端口被占用时按窗口显示的地址访问。
- 首次创建管理员仅限本机。完成设置后重新启动，即可从局域网通过电脑的 IP 和窗口显示的端口登录。
- 图库和数据目录分别为 `.pixhelf-preview\gallery` 和 `.pixhelf-preview\cache`。已有照片、账号、外部存储配置、缩略图和模型会继续使用。新图库默认为空，可通过页面上传媒体副本。
- 默认使用 SigLIP 2 Base。首次下载约 1.43 GiB 的权重和分词器，后续复用缓存。可在启动前设置 `$env:PIXHELF_TEXT_SEARCH_MODEL = 'false'` 关闭。

## 指定图库

在仓库根目录打开 PowerShell。首次使用或依赖变化后先执行 `npm.cmd --prefix frontend ci`。

```powershell
cargo build --release --locked
.\target\release\pixhelf.exe --gallery-dir 'D:\照片' --cache-dir 'D:\PixhelfData\thumbnails' --listen 127.0.0.1:3002
```

## 媒体工具

照片和 HEIC 解码由 Rust 完成。视频探测和缩略图使用 `ffmpeg.exe` 与 `ffprobe.exe`。可以把它们放在 Pixhelf 程序旁、放到 PATH，或设置 `$env:PIXHELF_FFMPEG_DIR` 指向两者所在的目录。使用 `pixhelf.exe --check-media` 验证。视频播放由浏览器中的 libmedia 按 Range 读取并解码原片。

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
