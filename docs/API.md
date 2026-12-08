# 前后端接口开发

React 页面使用 TypeScript API 方法与 Rust 后端通信。开发时 Vite 代理 `/api`，发布时由同源后端或反向代理提供该路径；组件不需要知道后端地址。

## 修改入口

| 内容 | 位置 |
| --- | --- |
| 图库、分页、详情、时间轴、相似搜索 | `frontend/src/api.ts` |
| 登录、会话、账号和访客设置 | `frontend/src/auth.ts` |
| 云存储配置与同步 | `frontend/src/api/storage.ts` |
| 文件上传及进度 | `frontend/src/api/upload.ts` |
| 文件、相册管理及分批操作 | `frontend/src/management.tsx` |
| 请求、Cookie、CSRF、取消、超时及 HTTP 错误 | `frontend/src/api/request.ts` |
| 图库 TypeScript 类型与响应校验 | `frontend/src/types.ts`、`frontend/src/api/validators.ts` |
| 后端 HTTP 数据格式 | `shared/api.rs`、`shared/api/account.rs`、`shared/api/storage.rs`、`shared/api/management.rs` |
| 后端权限和业务逻辑 | `src/web/`、`src/auth/`、`src/storage/`、`src/management/` |

## 页面调用

```tsx
useEffect(() => {
  const controller = new AbortController();
  getPhotoDetails(image.id, controller.signal).then(details => {
    if (!controller.signal.aborted) setDetails(details);
  }).catch(error => {
    if (!controller.signal.aborted) setError(error.message);
  });
  return () => controller.abort();
}, [image.id]);
```

业务 API 方法负责 URL 编码和返回类型，组件负责显示和生命周期。`requestJson`、`postJson`、`postEmpty` 共用请求实现：携带同源 Cookie，写请求带 `X-Pixhelf-Origin` 和 CSRF token，覆盖响应体读取的超时与取消，校验 JSON 响应。`ApiError` 包含 `message`、`status`、`retryAfter` 和可选 `code`。

无响应体的操作检查 `204`；批量操作检查结果与提交 ID 的对应关系；打包下载检查返回的站内路径。上传使用 XHR 提供进度。会话过期跳转登录，登录失败本身保留错误提示。

HTML 中的 `pixhelf-auth` 和 `pixhelf-bootstrap` 是可选优化。没有注入数据时，前端先读取 `/api/auth/session`，再加载图库，支持 Vite 独立开发和首次账号设置。

## 修改协议

1. 修改 `shared/api.rs` 或子模块中的 Rust 请求/响应定义及后端实现，保持既有 JSON 字段和状态码兼容。
2. 同步修改前端的 TypeScript 类型、对应响应校验和业务方法。React 与 Rust 使用不同语言，当前两端的类型不自动生成；新增响应字段优先采用可选字段。
3. 组件调用业务方法，不拼接部署地址；权限、目录访问及业务限制由后端执行。

图库尺寸必须为正整数；分页偏移、时间轴累计数量、直方图长度在读取响应时校验。云存储目录密码区分省略（保留）和空字符串（清除），密码和令牌不回填给前端。

改页面运行 Vite 即可；改后端协议后重启 Rust 服务。验证命令：

```bash
npm --prefix frontend run typecheck
npm --prefix frontend run build
cargo test --locked --features external-frontend
```
