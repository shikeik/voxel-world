@echo off
setlocal EnableDelayedExpansion

set IP=192.168.31.17

for /f "tokens=1" %%a in ('adb devices ^| findstr "%IP%:"') do (
    set DEVICE=%%a
)

if "!DEVICE!"=="" (
    echo [错误] 未找到设备 %IP%:xxxx，请确认 adb 已连接
    exit /b 1
)

echo [设备] !DEVICE!

set APK_PATH=.\target\debug\apk\vw-android.apk

if /I "%~1"=="release" (
    set APK_PATH=.\target\release\apk\vw-android.apk
    echo [模式] Release
    cargo apk2 build --package vw-android --release
) else (
    echo [模式] Debug
    cargo apk2 build --package vw-android
)
if %ERRORLEVEL% neq 0 (
    echo [错误] 编译失败
    exit /b 1
)

adb -s !DEVICE! install -r "%APK_PATH%"
if %ERRORLEVEL% neq 0 (
    echo [错误] 安装失败
    exit /b 1
)

adb -s !DEVICE! shell am start -n "rust.vw_android/android.app.NativeActivity"
echo [完成] 已启动
