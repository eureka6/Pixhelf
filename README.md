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

## 实况照片与文件操作

内嵌动态片段的照片直接使用原文件。分开的照片和视频放在同一目录，主文件名相同且识别到匹配的 Apple 媒体标识时会自动配对。导出时丢失标识的，可以把配套视频命名为 `IMG_001.live.mov`、`IMG_001.live.mp4` 或 `IMG_001.live.m4v`，对应照片例如 `IMG_001.jpg`。普通同名视频会单独显示。遇到多个匹配候选时，先确认文件内容再整理。

移动、复制或删除实况照片会同时处理已配对的视频。相册卡片只统计本目录媒体，整册移动、删除和下载包含下级目录及非媒体文件，请查看确认框中的数量与大小。访客分享按单个相册设置。

## 部署

推荐使用 **Docker Compose**，支持 Linux amd64 和 arm64。保存 [compose.yml](./compose.yml)，在同目录运行：

```bash
mkdir -p pic
docker compose up -d
```

将照片和视频放入 `pic/`，打开 `http://服务器地址:3002` 创建管理员即可。也可以从 [Releases](https://github.com/eureka6/Pixhelf/releases) 下载对应架构的 Linux 单文件。

## 外部代码与组件

Pixhelf 使用 Rust、Axum 和 React，集成 libmedia、FFmpeg 和 SigLIP 2 Base。组件的来源和许可证见[组件说明](./packaging/THIRD_PARTY.md)。
