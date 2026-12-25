@echo off
cd /d "%~dp0"
if exist "%~dp0EntOps-Rust.exe" (
    start "" "%~dp0EntOps-Rust.exe"
) else (
    echo 未找到 EntOps-Rust.exe，请先运行 build.bat build --release --offline
    pause
)
