# Pixhelf：迁移到 WSL Debian

把迁移 ZIP 解压到 Windows 的 `C:\Transfer`。它包含当前源码压缩包、SHA-256 校验文件和 Git 历史；不包含照片、账号、OpenList 密钥或构建缓存。

在 Debian 的普通用户终端执行：

```bash
cd /mnt/c/Transfer
sha256sum -c pixhelf-source.tar.gz.sha256
mkdir -p ~/src
tar -xzf pixhelf-source.tar.gz -C ~/src
cd ~/src/pixhelf
sha256sum --quiet -c SOURCE-MANIFEST.sha256
```

在新的空目录解压，后续直接在 `~/src/pixhelf` 开发。

Windows 代理 `127.0.0.1:2080` 需要提供 HTTP 或混合协议。Windows 11 22H2 及更新版本建议把以下内容合并到 `%UserProfile%\.wslconfig`：

```ini
[wsl2]
networkingMode=mirrored
dnsTunneling=true
autoProxy=true
```

保存其他 WSL 工作后，在 PowerShell 执行 `wsl --shutdown`，重新进入 Debian。NAT 模式请先阅读 `docs/WSL-DEBIAN.md`，配置 Windows 代理允许从 WSL 宿主机地址访问。

先安装 `.node-version` 指定的 Node.js / npm，再在项目根目录运行：

```bash
source dev/wsl/proxy.sh
bash dev/wsl/bootstrap-debian.sh
source "$HOME/.cargo/env"
source dev/wsl/proxy.sh --check
cargo build --release --locked
mkdir -p .pixhelf-preview/gallery
./target/release/pixhelf --listen 127.0.0.1:3002 --gallery-dir .pixhelf-preview/gallery --cache-dir .pixhelf-preview/cache
```

Windows 浏览器打开 `http://localhost:3002`。首次安装和构建需要下载依赖，之后会复用新机器上的缓存。

需要延续 Git 历史时，在源码目录执行以下命令，保留这次解压出来的最新文件：

```bash
git init
git fetch /mnt/c/Transfer/pixhelf-history.bundle HEAD
git reset --mixed FETCH_HEAD
```

详细说明、Release 验收与数据迁移范围见 `docs/WSL-DEBIAN.md`。
