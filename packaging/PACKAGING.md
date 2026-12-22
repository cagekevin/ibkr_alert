# IBKR Alert — 打包说明

> 桌面形态：Tauri 2 app，信号引擎嵌在 app 进程内（不是"浏览器 + 外部服务"）。
> 前端通过 `invoke` 走 Tauri IPC 拿快照 / 读写周期配置，无 HTTP 端口、无浏览器、无跨域。

## 结构

```
ibkr_alert/
├── src/                  信号引擎（lib）：cd/pivot/bars/signal/ibkr/notify/state/scheduler/api
│   ├── lib.rs            run_resident() 常驻入口，CLI 与 Tauri 共用
│   └── main.rs           CLI 调试入口（--demo 假快照）
├── src-tauri/            Tauri 桌面入口
│   ├── Cargo.toml        path 依赖根 lib
│   ├── tauri.conf.json   bundle / 窗口 / 图标
│   ├── build.rs
│   ├── icons/            npx tauri icon 生成
│   └── src/main.rs       commands: get_snapshot / get_periods / set_periods
└── web/                  React 前端（invoke 调用）
```

## 开发运行

前端联调走 CLI demo：`cargo run -- --demo`（喂假快照起 HTTP API，无窗口）。
桌面调试走打包脚本产出 `exe/ibkr-alert-app.exe` 后直接运行——与正式运行同一布局、同一判据。

## 打包（Windows 二进制）

入口唯一：`packaging/build.ps1`。

```powershell
.\packaging\build.ps1
```

脚本跑 `tauri build --no-bundle`（不产 msi/nsis），把独立 exe 复制到 `exe/ibkr-alert-app.exe`（免安装，依赖系统 WebView2）。
macOS 仍可用 `cd src-tauri && ../web/node_modules/.bin/tauri build` 产出 `.app` / `.dmg`；图标全套由 `npx tauri icon` 生成（`web/node_modules/@tauri-apps/cli`）。

## 目录布局

```
<项目根>/
├── exe/       打包二进制（ibkr-alert-app.exe）
├── data/      运行时文件统一目录：state.json、contracts.json、.ibkr-alert.lock
├── config/    稳定配置（watchlist/periods/signals/alerts/overnight_disabled，.env 除外）
└── src-tauri/ Tauri 桌面入口（中间产物在 target/）
```

启动时 cwd 固定切到项目根，判据唯一：exe 位于 `<项目根>/exe/`，其上一级即项目根；
不向上探测、不读环境变量、不依赖启动时 cwd。

## 前置（运行时）

- IB Gateway 已登录、4002 在监听（用户每天手动开，程序不自动拉起）
- `config/.env` 就位（Discord 凭据）
- Tauri app 启动时自动 spawn 常驻引擎（读配置→连 Gateway→按周期桶扫描→推 Discord）

## 设计要点

- **一个进程**：引擎跑在 `tauri::async_runtime::spawn` 的 task 里，不是子进程、不是 HTTP 服务。
- **零端口**：前端不再 fetch `http://127.0.0.1:8766`，改走 IPC；`api.rs` 的 axum 路由仅 `--demo` 调试用。
- **前端唯一真相源**：周期开关改 `config/periods.json`，引擎每轮 reload，Tauri command 直接读写同一文件。
