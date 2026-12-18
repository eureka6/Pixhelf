<div align="center">

# Pixhelf

**一隅光影，满架时光。**

基于 Rust 的自托管图片与视频画廊，支持中文自然语言搜索和以图搜图。

[![Release](https://img.shields.io/github/v/release/eureka6/Pixhelf?style=flat-square&logo=github)](https://github.com/eureka6/Pixhelf/releases)
[![Docker Pulls](https://img.shields.io/docker/pulls/eureka6688/pixhelf?style=flat-square&logo=docker)](https://hub.docker.com/r/eureka6688/pixhelf)
[![Stars](https://img.shields.io/github/stars/eureka6/Pixhelf?style=flat-square)](https://github.com/eureka6/Pixhelf/stargazers)

[在线演示](https://pixhelf.com/) · [版本下载](https://github.com/eureka6/Pixhelf/releases) · [Docker 部署](#部署)

<img src="./readme.webp" width="960" alt="蓝天、海岸与随风飞舞的照片，Pixhelf 主题插画" />

</div>

把照片和视频放在自己的服务器上，在浏览器里翻阅、搜索和整理。

- **查找照片** · 用中文描述画面，或拿一张图找相似照片。
- **浏览媒体** · 在同一图库查看照片、视频、GIF 和实况照片，按时间轴翻阅。
- **整理图库** · 使用相册、收藏和回收站，支持拖放上传与原文件下载。
- **接入外部存储** · 支持 OpenList 和 WebDAV。服务器保存预览，打开照片时加载原图。

## 部署

推荐使用 **Docker Compose**，支持 Linux amd64 和 arm64。在部署目录中新建 [`compose.yml`](./compose.yml)，复制以下完整配置。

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

默认图库目录是 `compose.yml` 同级的 `pic/`。如果已有图库，可将配置中的 `./pic` 换成图库的绝对路径，并跳过下面的 `mkdir` 命令。

在 `compose.yml` 所在目录运行以下命令。

```bash
mkdir -p pic
docker compose up -d
```

将照片和视频放入图库目录，打开 `http://服务器地址:3002` 创建管理员账号。

也可以从 [Releases](https://github.com/eureka6/Pixhelf/releases) 下载对应架构的 Linux 单文件。

## 外部代码与组件

Pixhelf 使用 Rust、Axum 和 React，集成 libmedia、FFmpeg 和 SigLIP 2 Base。组件的来源和许可证见[组件说明](./packaging/THIRD_PARTY.md)。
