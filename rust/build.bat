@echo off
rem 构建脚本：加载 MSVC 环境与本地 Rust 工具链后调用 cargo
call "C:\Program Files (x86)\Microsoft Visual Studio\2022\BuildTools\VC\Auxiliary\Build\vcvars64.bat" >nul 2>nul
if "%RUSTUP_HOME%"=="" set RUSTUP_HOME=D:\rustup
if "%CARGO_HOME%"=="" set CARGO_HOME=D:\cargo
cargo %*
