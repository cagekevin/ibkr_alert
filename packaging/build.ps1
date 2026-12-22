$ErrorActionPreference = 'Stop'
$root = Split-Path -Parent $PSScriptRoot

npm ci --prefix "$root\web"
if ($LASTEXITCODE -ne 0) { throw "npm ci failed" }

Push-Location "$root\src-tauri"
try {
    & "$root\web\node_modules\.bin\tauri.cmd" build --no-bundle
    if ($LASTEXITCODE -ne 0) { throw "tauri build failed" }
} finally {
    Pop-Location
}

New-Item -ItemType Directory -Force -Path "$root\exe" | Out-Null
Copy-Item -Force "$root\src-tauri\target\release\ibkr-alert-app.exe" "$root\exe\ibkr-alert-app.exe"
Write-Host "binary: $root\exe\ibkr-alert-app.exe"
