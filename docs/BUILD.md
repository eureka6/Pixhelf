# 构建与发布

## 本机构建

安装 `rust-toolchain.toml` 指定的 Rust 和 `.node-version` 指定的 Node.js。Linux 还需要 C 和 musl 工具链、NASM、pkg-config、Meson、Ninja、Python 3 及常用归档工具，详见 [Debian 环境准备](WSL-DEBIAN.md)。Windows 见[本机运行说明](WINDOWS.md)。

```bash
npm --prefix frontend ci
cargo build --release --locked
```

首次安装或依赖变化时执行第一条命令。第二条命令生成 `target/release/pixhelf`，Windows 文件名为 `pixhelf.exe`。Cargo 在构建目录中生成本次使用的网页，完成类型检查、资源压缩和嵌入。运行时无需 Node.js、独立网页目录或代理服务。

所有功能都通过[同一个 Release 程序验收](DEVELOPMENT.md)。本机可使用 `--help` 确认启动参数，用 `--check-media` 确认媒体工具可用。

## Linux 发布

[GitHub Actions](../.github/workflows/release.yml) 在 amd64 和 arm64 的原生运行器上分别使用 `musl-gcc` 构建静态程序。每个架构只编译一次。Docker 镜像直接使用原生文件，便于 Linux 复用和回收可执行文件页。单文件下载版使用 UPX 压缩，大小上限为 25 MiB。工作流核对版本、CPU 架构与静态链接，并在清空工具搜索路径后分别检查两份成品的内嵌媒体工具。

- 仅推送 `v*` 标签时自动运行发布工作流。分支推送不会触发构建，同时推送 `master` 和版本标签也只运行一次。标签必须与项目版本匹配。
- 标签发布包含 Linux 文件、对应的媒体源码包和 Docker Hub 多架构镜像。
- 如需预热缓存，在 GitHub Actions 中选择默认分支 `master`，手动运行工作流并勾选 `warm_cache_only`。该模式只构建和验证原生程序，跳过打包和发布。等预热完成后再推送标签，标签构建即可复用默认分支缓存。
- 手动运行时若未勾选 `warm_cache_only`，仍会推送 Docker Hub 镜像。只在本机验收时使用上面的本机构建命令。
- 镜像发布后检查平台清单和媒体工具。稳定版本通过检查后更新 `latest`，推送 `vX.Y.Z-beta.N` 标签只更新对应版本和 `beta`，GitHub 将其标为预发布。

工作流分别缓存 Rust 依赖、[发布工具](../packaging/release-tools.txt)、播放器资源和各架构的原生媒体组件。先运行 `npm ci`，再恢复 `frontend/node_modules/.cache/` 下的播放器模块，构建时校验内容。Brotli 压缩缓存位于 `target/frontend-cache/packed/`。Linux 原生媒体构建缓存位于 `target/media/`，可用 `PIXHELF_MEDIA_JOBS` 限制并发。Buildx 从 `latest` 读取构建缓存，以复用未变动的模型层。

原生媒体源码与重建脚本随 `pixhelf-media-sources.tar.xz` 提供，详见[组件说明](../packaging/THIRD_PARTY.md)。

## 源码迁移

`cargo xtask source` 生成 `dist/pixhelf-source.tar.gz` 和 SHA-256 校验文件。归档来自当前工作区的源码和构建配置，不含图库、账号、模型或编译产物。可以用 `--output PATH.tar.gz` 指定位置。解压和校验见 [WSL Debian 迁移说明](WSL-DEBIAN.md)。
