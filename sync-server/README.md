# oneMemo Sync Server

oneMemo 官方自建云端同步服务端（Rust `axum` + SQLite WAL + WebSocket），单容器轻量部署（常驻内存约 10–20 MB）。

## 快速启动（Docker Compose）

在仓库根目录下或 `sync-server/` 目录执行：

```bash
cd sync-server
cp .env.example .env
# 按需编辑 .env（推荐设置 JWT_SECRET 与可选 INVITE_CODE）
docker compose up -d --build
```

启动后验证健康检查：

```bash
curl http://127.0.0.1:8787/api/v1/health
```

## 本地源码运行

```bash
cd sync-server
DATA_DIR=./data BIND_ADDR=127.0.0.1:8787 cargo run --release
```

## 反向代理（HTTPS / WSS）

建议通过 Caddy / Nginx 挂载 TLS 证书，并开启 WebSocket 转发（`/api/v1/ws`）：

```caddyfile
memo.example.com {
    reverse_proxy 127.0.0.1:8787
}
```

个人自用推荐在首次注册完个人账号后，将 `.env` 中的 `ALLOW_REGISTER=false` 并重启容器即可关闭公开注册。
