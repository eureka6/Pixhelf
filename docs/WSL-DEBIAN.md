# 迁移到 Windows / WSL Debian 开发

源码包包含当前工作区的 Rust 后端、React 前端、服务端首屏布局、Cargo 与 npm 锁文件、构建工具、媒体样本及文档，未提交和未跟踪的源码也会打包。照片、账号、OpenList 连接密钥、缓存、模型、旧压缩包和编译结果不在源码包中，当前机器上的这些文件不会被删除。

## 1. 在旧机器生成迁移包

```bash
cargo xtask source --include-local-tests
git bundle create dist/pixhelf-history.bundle --all
```

需要带走的文件：

本次另提供 `pixhelf-wsl-migration.zip`，将下面三个文件与 `START-HERE.md` 合成一个迁移包。在 Windows 解压到 `C:\Transfer` 后继续下面的步骤即可。

- `dist/pixhelf-source.tar.gz`：当前源码及本地浏览器 回归测试。
- `dist/pixhelf-source.tar.gz.sha256`：压缩包校验值。
- `dist/pixhelf-history.bundle`：可选的已提交 Git 历史，包含分支与标签，不包含本机 Git 配置和登录凭据。

`cargo xtask source` 不触发前端或媒体编译，也不会下载依赖；首次运行 xtask 本身需要 Cargo 依赖。省略 `--include-local-tests` 时仅打包常规源码。可用 `--output /path/pixhelf-source.tar.gz` 指定位置。

只迁移开发源码即可重新构建。需要继续使用真实图库时，另行复制 `pic/` 或自己的照片目录；账号、分享设置、云存储连接与预览位于所配置的数据目录，当前工作区使用 `.pixhelf-data/`。数据目录包含凭据，应单独保管，且不能用源码包替代备份。新机器上的本地路径需要重新配置。

## 2. 准备 WSL 与存放目录

Windows PowerShell：

```powershell
wsl --update
wsl --install -d Debian
wsl --list --verbose
```

已有 Debian 时跳过安装，确认它使用 WSL 2。进入 Debian，使用普通 Linux 用户开发。将源码解压到 WSL 自己的文件系统，例如 `~/src/pixhelf`，避免在 `/mnt/c` 或 `/mnt/d` 下反复编译；这是 [Microsoft 的文件系统性能建议](https://learn.microsoft.com/en-us/windows/wsl/filesystems)。

假设三个文件放在 Windows 的 `C:\Transfer`：

```bash
cd /mnt/c/Transfer
sha256sum -c pixhelf-source.tar.gz.sha256
mkdir -p ~/src
tar -xzf pixhelf-source.tar.gz -C ~/src
cd ~/src/pixhelf
sha256sum --quiet -c SOURCE-MANIFEST.sha256
```

在新的空目录中解压，避免旧文件残留。源码包内文件归当前解压用户所有，不需要使用 sudo 解压。

若同时带了 Git 历史，在解压后的源码目录恢复历史基线：

```bash
git init
git fetch /mnt/c/Transfer/pixhelf-history.bundle HEAD
git reset --mixed FETCH_HEAD
git status --short
```

这里的 mixed reset 保留解压后的工作文件，使原有的修改、新文件和已删除的旧前端文件继续体现为工作区差异。不要在此使用 `reset --hard` 或检出旧提交覆盖工作文件。其他分支和标签可随后从 bundle 获取；远端地址和凭据在新机器上自行设置。

## 3. Windows 代理 127.0.0.1:2080

2080 应提供 **HTTP 或混合代理**。HTTPS 下载也使用 `http://...:2080`，通过 CONNECT 转发；不是把地址改成 `https://...`。如果它只提供 SOCKS5，请在代理软件中开启 HTTP / mixed 监听，供 Cargo、Rust 下载器及项目构建工具共用。

### Windows 11 22H2 及更新版本：镜像网络

把 [配置示例](../dev/wsl/wslconfig.example) 合并到 Windows 的 `%UserProfile%\.wslconfig`，保留已有配置中的其他设置：

```ini
[wsl2]
networkingMode=mirrored
dnsTunneling=true
autoProxy=true
```

保存工作后在 PowerShell 执行 `wsl --shutdown`，再打开 Debian。该命令会停止所有 WSL 发行版。镜像网络下 WSL 可以访问 Windows 的 `127.0.0.1`；`autoProxy` 可以继承 Windows 的 HTTP 代理信息。[Microsoft 网络说明](https://learn.microsoft.com/en-us/windows/wsl/networking#mirrored-mode-networking)

在项目根目录设置当前终端的代理：

```bash
source dev/wsl/proxy.sh --check
```

脚本优先探测 `127.0.0.1:2080`，然后尝试 NAT 默认网关，成功后统一设置大小写 HTTP / HTTPS / ALL_PROXY 和 `CARGO_HTTP_PROXY`，并让本地服务绕过代理。`--check` 会通过代理请求 Rust 下载站，验证 HTTPS 转发；它需要 curl。刚装好的 Debian 若没有 curl，先不带 `--check`，完成下一节安装后再检查。

### 默认 NAT 网络或旧版 Windows

NAT 模式中的 `127.0.0.1` 通常指 Debian 自己。Windows 代理必须允许 WSL 通过宿主机地址连接；在代理软件中配置对应的监听地址 / 允许局域网，并仅按需放行 WSL 网段的 Windows 防火墙规则。只监听 Windows 回环地址的端口不能通过替换 IP 直接访问。

```bash
ip -4 route show default
source dev/wsl/proxy.sh --check
```

脚本会尝试默认网关；如需指定宿主机地址或其他端口：

```bash
export PIXHELF_PROXY_HOST=172.30.96.1  # 替换成自己的 Windows 宿主机 IP
export PIXHELF_PROXY_PORT=2080
source dev/wsl/proxy.sh --check
```

不要固定抄写示例 IP；NAT 地址可能随 WSL 重启变化，也不要把 DNS tunneling 的 nameserver 地址当作宿主机地址。[Microsoft 的 NAT 与宿主机访问说明](https://learn.microsoft.com/en-us/windows/wsl/networking#accessing-windows-networking-apps-from-linux-host-ip)

代理脚本只影响当前终端及其子进程，不写全局 Git、Cargo 或 APT 配置。新终端需再次 source；关闭当前终端即可清除这次设置。

## 4. 安装 Debian 开发依赖

设置好代理后，从项目根目录运行：

```bash
bash dev/wsl/bootstrap-debian.sh
source "$HOME/.cargo/env"
```

脚本通过 sudo 安装 C / musl 编译器、NASM、Meson、Ninja、Python、FFmpeg、Git 等依赖，再按 `rust-toolchain.toml` 安装固定版本 Rust、rustfmt、Clippy，并获取后端和构建工具的锁定依赖及前端 npm 依赖。Rust 工具安装在当前 Linux 用户下；不要 `sudo cargo ...`。已自行安装系统依赖时可加 `--skip-apt`。

先安装 `.node-version` 指定的 Node.js / npm；React 前端构建依赖 Node.js。Python 用于原生媒体组件编译。首次构建会下载并编译媒体组件、获取浏览器媒体库，需要联网和一定时间；旧机器上的 `target/`、`.build-tools/` 不需要搬运。

## 5. 启动与验证

```bash
cargo xtask dev
```

在 Windows 浏览器打开 `http://localhost:5173`，首次使用创建管理员。默认使用隔离的 `target/dev/gallery` 和 `target/dev/cache`，不会自动连接旧机器的 OpenList，也默认关闭文本搜索模型下载。

媒体构建占用过高时可限制并发：

```bash
PIXHELF_MEDIA_JOBS=4 CARGO_BUILD_JOBS=4 cargo xtask dev
```

仅检查后端接口和构建工具时：

```bash
cargo test --manifest-path xtask/Cargo.toml --target-dir target/xtask --locked
cargo test --locked --features external-frontend
```

后端仍需要准备原生媒体组件，但 external-frontend 测试使用最小网页夹具，无需编译整个前端。

带走本地浏览器检查包时，还需安装 Playwright 浏览器。在 WSL 安装与根 `.node-version` 匹配的 Node.js LTS 后：

```bash
npm --prefix frontend/.local-tests/react/tests ci
node frontend/.local-tests/react/tests/node_modules/playwright-core/cli.js install --with-deps chromium
node frontend/.local-tests/react/scripts/test-local.mjs quick
node frontend/.local-tests/react/scripts/test-local.mjs first-paint
```

Playwright 安装系统浏览器依赖时可能请求 sudo；如 sudo 未继承代理，按同一代理地址设置 APT 环境后单独安装浏览器依赖。检查包随前端迁移更新，默认源码包不包含浏览器测试依赖。

之后的修改和构建流程见[开发指南](DEVELOPMENT.md)；生成运行包使用 `cargo xtask package`，生成源码迁移包使用 `cargo xtask source`。
