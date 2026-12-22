#!/usr/bin/env bash
# Mac 出包入口。仿照 Windows 的 build.ps1，一条命令搞定。
# 产出 exe/IBKR Alert.app（免安装，双击运行，图标与 Windows 同一只狐狸）。
set -euo pipefail

root="$(cd "$(dirname "$0")/.." && pwd)"

# 1. 前端依赖（幂等；已装则秒过）
npm ci --prefix "$root/web"

# 2. 构建并打包 .app（带图标；bundle.icon 在 tauri.conf.json，
#    icon.icns/icon.ico 同源于 packaging/网站图标.png 那只狐狸）
(cd "$root/src-tauri" && "$root/web/node_modules/.bin/tauri" build)

# 3. 放到 exe/（与 Windows 产物同目录）。先清旧的，避免残留。
bundle="$root/src-tauri/target/release/bundle/macos/IBKR Alert.app"
dest="$root/exe/IBKR Alert.app"
mkdir -p "$root/exe"
rm -rf "$dest"
cp -R "$bundle" "$dest"

echo "bundle: $dest"
