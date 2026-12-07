# oneMemo

**oneMemo** 是一款极度轻量、现代美观、响应迅速的跨平台极简备忘录应用，支持 **macOS / Windows / iOS / Android** 四端实时数据互通。

## 核心特点

- **极致轻量与迅捷响应**：基于 Tauri v2 与 Rust 核心打造，复用系统原生 WebView，拒绝臃肿依赖与重型运行时，追求极小安装包体积与毫秒级冷启动。
- **极简交互，重塑现代 UI**：借鉴苹果备忘录（Apple Notes）零学习成本的操作逻辑（开箱即写、首行自动标题、次行自动摘要、纯文本与极简待办清单），并重构为克制、留白、高锐度排版的现代极简视觉界面，原生支持浅色/深色模式。
- **Local-First 四端自动同步**：所有输入本地 SQLite 零延迟落盘，离线可用；联网后在后台静默增量同步，通过实时推送实现任意端记录、其他端自动更新。

## 技术栈

- **跨端框架**：Tauri v2（macOS / Windows / iOS / Android）
- **前端 UI**：Svelte 5 + TypeScript + Tailwind CSS
- **本地核心与存储**：Rust + SQLite（WAL 模式 + FTS5 全文检索）
- **多端同步**：Local-First 增量同步 + WebSocket / Realtime 实时推送

## 项目文档

- [AGENTS.md](./AGENTS.md)：项目整体开发规划、架构方案与 AI 协作开发规范。
- [当前状态追踪.md](./当前状态追踪.md)：各阶段开发进度与状态记录。
