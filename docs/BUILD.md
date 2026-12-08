# 构建与发布

本地开发见[开发指南](DEVELOPMENT.md)。正式版和测试镜像共用[构建流程](../.forgejo/actions/build-release/action.yml)，Rust 版本由 `rust-toolchain.toml` 固定，前端使用 React / TypeScript / Vite，依赖由 `frontend/package-lock.json` 锁定。构建机器需要 `.node-version` 指定的 Node.js；先执行 `npm --prefix frontend ci`。运行发布包无需 Node.js。

## 发布入口

| 入口 | 产物 |
| --- | --- |
| 推送 `v*` 标签 | Linux amd64 / arm64 单文件、Forgejo 与 Docker Hub 多架构镜像、Release 附件 |
| Pull request | 构建与验证 |
| Actions → Build pixhelf-local → Run workflow | amd64 musl 测试镜像，仅发布到 Forgejo 的 `pixhelf-local:latest` |

测试镜像完整地址为 `<Forgejo域名>/<所有者>/pixhelf-local:latest`，无需另建分支。仓库配置具有 `write:package` 权限的 `REGISTRY_TOKEN`；`REGISTRY_USERNAME` 未设置时使用触发者。正式版另需 `DOCKERHUB_TOKEN` 和 `DOCKERHUB_USERNAME`。

工作流准备依赖、编译媒体组件、构建与压缩前端、运行 Rust 测试，再生成静态 musl 二进制。正式发布额外执行 UPX 压缩；产物通过静态链接、程序启动和内置媒体组件检查。原生媒体源码与重建脚本随 `pixhelf-media-sources.tar.xz` 提供，详见[组件说明](../packaging/THIRD_PARTY.md)。

## 外置网页测试包

如果要迁移开发环境，使用 `cargo xtask source --include-local-tests` 生成 `dist/pixhelf-source.tar.gz`，包含当前工作树的源码及可选本地检查，不包含二进制、图库或配置凭据。解压与代理设置见 [WSL Debian 迁移说明](WSL-DEBIAN.md)。下面的 package 命令生成供直接运行的程序包。

在构建机器上运行：

```bash
cargo xtask package
```

生成 `dist/pixhelf-test.tar.gz`，内含 `pixhelf-test/pixhelf` 和 `pixhelf-test/web/`。解压后照常启动 `pixhelf`，原有图库、缓存、端口和登录参数继续适用；`web/` 必须位于程序旁边，和启动时的工作目录无关。测试机器不需要 Python、Node.js 或 Rust。默认构建本机目标的 release 程序；`--debug` 可加快本机后端构建，`--output PATH` 更改产物目录。

仅更新界面时：

```bash
cargo xtask package --frontend-only
```

这会更新包内 `web/` 并生成只含网页的 `dist/pixhelf-test-web.tar.gz`，保留后端程序。测试机器上将它解压到程序所在目录，替换 `web/` 即可；正在运行的程序会自动接收完整更新，主样式表直接生效，其他界面更新自动刷新。已单独运行 `npm --prefix frontend run build` 时，可以追加 `--assets-only` 打包现有 `frontend/dist`。手动复制资源时也要包含 `manifest.json`，程序会等待文件与清单一致后切换。

测试包仅打包程序和网页，不会带上测试时生成的图库、账号或缓存。它使用 `external-frontend` Cargo feature；正式发布流程使用默认构建，继续生成内嵌网页的单文件程序。

## 缓存与并发

缓存步骤使用 `actions/cache@v4`，避免旧版保存缓存后的退出等待。

CI 安装锁定的 npm 依赖，缓存 Rust / Zig 工具链、校验后的 libmedia 下载、Brotli 产物、媒体运行时及 Cargo 编译结果。Rust 构建工具位于 `target/xtask/`，前端产物位于 `frontend/dist/`，媒体资源下载缓存位于 `frontend/node_modules/.cache/`。测试编译关闭调试符号和增量编译。

Runner 的缓存服务配置见 [Forgejo 文档](https://forgejo.org/docs/latest/user/actions/advanced-features/#cache)。工作流会安装 zstd；缓存不可用时正常构建。媒体编译默认使用可用 CPU，最多 8 个并发，可通过 `PIXHELF_MEDIA_JOBS` 覆盖；amd64 / arm64 缓存分别保存。

镜像仓库的 `model-<模型完整修订号>-v1` 标签复用经 SHA-256 和长度校验的模型层；后续发布只追加应用层。`build-cache` 是多架构索引的内部暂存标签。两者均用于构建；清理后会重新生成。各目标仓库验证通过后才更新版本标签与 `latest`。

## 日志与验证

`[timing]` 日志记录依赖、前端、媒体、Rust、压缩和镜像发布各阶段耗时。Cargo HTML 报告位于 `local-build-timings` / `release-build-timings` 附件。

独立发布验证脚本只保存在 Git 忽略的本地检查包中。准备好检查包后，验证镜像发布逻辑需要 `crane` 0.21.7、Node.js 和 GNU tar：

```bash
node frontend/.local-tests/react/packaging/check-publish.mjs /path/to/crane
```

检查使用两个本机临时仓库和微型模型，覆盖单 / 双架构、缓存命中、跨仓库摘要、失败时保留原标签及下载校验。

独立运行检查可在本地执行 `node frontend/.local-tests/react/packaging/check-standalone.mjs dist/pixhelf-amd64-linux`，使用临时图库验证 HEIC、视频与实况照片。
