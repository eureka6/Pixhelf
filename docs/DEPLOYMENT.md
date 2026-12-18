# 部署与维护

推荐使用 **Docker Compose**，支持 Linux **amd64 / arm64**。镜像已包含 SigLIP 2 Base 搜索模型和视频组件。

## Docker Compose 部署

安装好 Docker 与 Compose 插件后，在准备好的目录中创建 [`compose.yml`](../compose.yml)：

```yaml
services:
  pixhelf:
    image: eureka6688/pixhelf:latest
    restart: unless-stopped
    ports:
      - "3002:3002"
    volumes:
      - "./pic:/data/pic"
      - pixhelf-data:/data/.pixhelf-data

volumes:
  pixhelf-data:
```

将 `./pic` 换成已有照片目录，或创建空目录后再添加文件：

```bash
mkdir -p pic
docker compose up -d
```

打开 `http://服务器地址:3002`，首次访问时创建管理员账号，密码至少 15 个字符。图库会在后台扫描，索引完成后即可使用中文搜索。

管理员可在页面上传文件、管理账号和连接 OpenList；需要公开浏览时，在设置中开启“免登录浏览”。公网访问建议配置 HTTPS 反向代理。常用操作见[使用指南](README.md)。

OpenList 连接位于「设置 → 云存储」，服务地址需要能从 Pixhelf 容器访问。预览及索引保存在缓存目录的 `settings/openlist-library/`，请持久化缓存卷。同步时可能临时读取无缩略图的原图，需预留临时文件空间；原图不会长期保存在该缓存中。使用步骤见[云存储说明](README.md#openlist-云存储)。

## 更新

```bash
docker compose pull
docker compose up -d
```

更新时保留媒体目录和数据卷，备份与旧卷迁移见下文[数据与旧卷迁移](#数据与旧卷迁移)。

## 常用配置

将需要的变量添加到 `compose.yml` 的 `services.pixhelf.environment`，然后运行 `docker compose up -d` 应用配置。例如：

```yaml
services:
  pixhelf:
    environment:
      PIXHELF_WORKERS: "4"
      PIXHELF_SCAN_INTERVAL: "10"
```

这是配置片段，需与原有的镜像、端口和卷配置合并。

| 变量 | 作用 |
| --- | --- |
| `PIXHELF_TEXT_SEARCH_MODEL` | `false` 关闭 SigLIP 2 语义检索，`true` 自动下载，也可指定含 `model.safetensors` 和 `tokenizer.json` 的目录。Docker 默认使用镜像内的模型。 |
| `PIXHELF_WORKERS` | 后台并发数，1–16；默认根据 CPU 数量选择 |
| `PIXHELF_SCAN_INTERVAL` | 扫描间隔，2–3600 秒；默认 10 秒 |
| `PIXHELF_PUBLIC_URL` | 对外访问的 HTTP / HTTPS 源地址，如 `https://photos.example.com` |
| `PIXHELF_TRUSTED_PROXIES` | 可信反向代理的 IP 网段，多个 CIDR 用逗号分隔 |

内存紧张时，可先将 `PIXHELF_WORKERS` 设为 `1` 或 `2`，减少并发生成缩略图的开销。只需要文件名搜索时，可将 `PIXHELF_TEXT_SEARCH_MODEL` 设为 `"false"`，跳过语义模型加载和索引。该设置保留镜像内的模型文件。空闲回收和监测方法见[服务端内存](PERFORMANCE.md#服务端内存)。

修改访问端口时调整 Compose 的端口映射，例如 `8080:3002`。完整参数以当前程序帮助为准：

```bash
docker compose exec pixhelf /pixhelf --help
```

## 数据与旧卷迁移

媒体目录保存原文件；`pixhelf-data` 卷保存账号、设置、索引和缓存。备份时同时保留媒体目录、数据卷和 `compose.yml`；复制数据卷前先停止服务，完成后再启动。

旧部署使用 `pixhelf-cache` 卷时，将 Compose 底部的卷定义替换为以下内容，服务中的挂载路径仍使用 `/data/.pixhelf-data`：

```yaml
volumes:
  pixhelf-data:
    external: true
    name: 原项目名_pixhelf-cache
```

实际卷名可通过 `docker volume ls` 查看。`docker compose down` 保留卷，附加 `-v` 会删除当前 Compose 管理的命名卷；日常更新使用 `pull` 和 `up -d`。

## 单文件部署

从仓库 Releases 下载对应架构的 Linux 文件，放到固定工作目录运行。以 amd64 为例：

```bash
chmod +x pixhelf-amd64-linux
./pixhelf-amd64-linux --gallery-dir /path/to/photos
```

arm64 使用 `pixhelf-arm64-linux`。程序内嵌媒体组件，无需另装 FFmpeg；启用中文搜索时，模型在首次启动时下载。默认数据保存在工作目录的 `.pixhelf-data/`，更换启动目录前应迁移并保留它。

## 访问与排查

首次访问创建管理员账号。公开展示请在设置中开启“免登录浏览”，上传和管理操作仍由管理员完成。公网访问使用 HTTPS 反向代理；媒体分段请求和缓存头的处理见[加载性能](PERFORMANCE.md#反向代理)。

容器状态与日志：

```bash
docker compose ps
docker compose logs --tail=100 pixhelf
```

首次扫描和搜索索引需要时间，可在页面查看后台进度。CPU、内存和流量记录的含义见[系统监控](MONITORING.md)。
