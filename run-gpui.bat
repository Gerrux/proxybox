@echo off
setlocal
cd /d "%~dp0src-gpui" || exit /b 1
cargo run --release --locked -- %*
exit /b %errorlevel%
