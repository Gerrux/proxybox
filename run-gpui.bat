@echo off
chcp 65001 >nul
setlocal
cd /d "%~dp0src-gpui" || exit /b 1
call cargo --version >nul 2>nul
if errorlevel 1 (
  echo Rust/cargo не найден. Установите Rust с https://rustup.rs
  exit /b 1
)
call cargo run --release --locked -- %*
exit /b %errorlevel%
