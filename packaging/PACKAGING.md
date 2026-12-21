# IBKR Alert — macOS 打包说明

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

```bash
cd src-tauri && cargo tauri dev
```

Tauri 会：跑 `npm --prefix ../web run dev`（Vite 5173）→ 编译 Rust → 开窗口。
窗口里前端 `invoke('get_snapshot')` → Tauri command 读共享快照 → 返回。

## 打包

```bash
cd src-tauri && cargo tauri build
```

产出 `src-tauri/target/release/bundle/macos/IBKR Alert.app`（+ .dmg）。
图标全套由 `npx tauri icon` 生成（`web/node_modules/@tauri-apps/cli`）。

## 前置（运行时）

- IB Gateway 已登录、4002 在监听（用户每天手动开，程序不自动拉起）
- `config/.env` 就位（Discord 凭据）
- Tauri app 启动时自动 spawn 常驻引擎（读配置→连 Gateway→按周期桶扫描→推 Discord）

## 设计要点

- **一个进程**：引擎跑在 `tauri::async_runtime::spawn` 的 task 里，不是子进程、不是 HTTP 服务。
- **零端口**：前端不再 fetch `http://127.0.0.1:8766`，改走 IPC；`api.rs` 的 axum 路由仅 `--demo` 调试用。
- **前端唯一真相源**：周期开关改 `config/periods.json`，引擎每轮 reload，Tauri command 直接读写同一文件。
