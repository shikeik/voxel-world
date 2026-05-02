#!/usr/bin/env pwsh
# 编译 web 端 wasm（从项目根目录执行）
$ErrorActionPreference = "Stop"
$root = Split-Path -Parent $PSScriptRoot
Set-Location $root

Write-Host "Building vw-web wasm..." -ForegroundColor Cyan
wasm-pack build --target web --out-dir pkg bins/vw-web

if ($?) {
    Write-Host "Done. Serve with: python bins/vw-web/serve.py" -ForegroundColor Green
} else {
    Write-Host "Build failed." -ForegroundColor Red
}
