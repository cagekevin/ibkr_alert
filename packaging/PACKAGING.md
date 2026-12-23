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

## 打包（两个平台，各一个脚本）

| 平台 | 入口 | 产物 |
|---|---|---|
| Windows | `packaging/build.ps1` | `exe/ibkr-alert-app.exe`（裸 exe，`--no-bundle`，依赖系统 WebView2） |
| macOS | `packaging/build.sh` | `exe/IBKR Alert.app`（带图标，双击运行） |

```powershell
# Windows
.\packaging\build.ps1
```
```bash
# macOS
./packaging/build.sh
```

两个脚本都先 `npm ci --prefix web`，再在 `src-tauri` 跑 tauri CLI（`web/node_modules/.bin/tauri`），
最后把产物复制到 `exe/`。图标两套同源：都从 `packaging/网站图标.png` 那只狐狸生成
（`src-tauri/icons/`，由 `npx tauri icon` 产出）。mac 的 `.app` 内置 `icon.icns`。

## 目录布局

```
<项目根>/
├── exe/       打包产物（Windows: ibkr-alert-app.exe / macOS: IBKR Alert.app）
├── data/      运行时文件统一目录：state.json、contracts.json、app.log.YYYY-MM-DD
├── config/    稳定配置（watchlist/periods/alerts/overnight_disabled，.env 除外）
└── src-tauri/ Tauri 桌面入口（workspace 成员，中间产物统一在根 target/）
```

启动时 cwd 固定切到项目根。判据唯一（`src-tauri/src/main.rs::project_root`）：
沿程序路径向上找名为 `exe` 的目录，其父即项目根——Windows 裸 exe 与 macOS `.app`
（可执行文件埋在 `Contents/MacOS/` 下）都适用；不读环境变量、不依赖启动时 cwd。

## 前置（运行时）

- IB Gateway 已登录、4002 在监听（用户每天手动开，程序不自动拉起）
- `config/.env` 就位（Discord 凭据）
- Tauri app 启动时自动 spawn 常驻引擎（读配置→连 Gateway→按周期桶扫描→推 Discord）

## 设计要点

- **一个进程**：引擎跑在 `tauri::async_runtime::spawn` 的 task 里，不是子进程、不是 HTTP 服务。
- **零端口**：前端不再 fetch `http://127.0.0.1:8766`，改走 IPC；`api.rs` 的 axum 路由仅 `--demo` 调试用。
- **前端唯一真相源**：周期开关改 `config/periods.json`，引擎每轮 reload，Tauri command 直接读写同一文件。
