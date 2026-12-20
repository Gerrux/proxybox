@echo off
rem ===========================================================================
rem  proxybox - launcher для Windows: проверка окружения + запуск.
rem  Двойной клик или: run.bat
rem ===========================================================================
chcp 65001 >nul
setlocal enabledelayedexpansion
cd /d "%~dp0"
set "SINGBOX=%CD%\src-tauri\binaries\sing-box.exe"
set "MISSING="
if /i "%~1"=="gpui" goto :gpui
if /i "%~1"=="dev-tauri" goto :dev_tauri
if /i "%~1"=="dev-browser" goto :dev_browser
title proxybox launcher

echo ==========================================================
echo   proxybox  -  проверка окружения и запуск
echo ==========================================================
echo.
echo Что запустить?
echo ==========================================================
echo     [1] Окно GPUI для уже запущенной службы
echo     [2] Служба + интерфейс в браузере ^(http://127.0.0.1:5173^)
echo     [3] Собрать установщик ^(NSIS^)
echo     [4] Тесты ядра ^(cargo test^)
echo     [5] Проверка окружения ^(proxybox doctor^)
echo     [6] Служба + прежнее окно WebView ^(Tauri dev^)
echo ==========================================================
set "CHOICE="
set /p "CHOICE=Выбор [1]: "
if "!CHOICE!"=="" set "CHOICE=1"

if "!CHOICE!"=="1" goto :gpui
if "!CHOICE!"=="2" goto :dev_browser
if "!CHOICE!"=="3" goto :build
if "!CHOICE!"=="4" goto :test
if "!CHOICE!"=="5" goto :doctor
if "!CHOICE!"=="6" goto :dev_tauri
echo Неизвестный выбор.
cmd /c exit 1
goto :end

rem ---------------------------------------------------------------------------
:service
rem Служба поднимается в отдельном окне: она должна жить, пока работает интерфейс.
call cargo build -p pg-service -p pg-cli
if errorlevel 1 ( echo   ОШИБКА сборки службы. & exit /b 1 )
echo   - служба запускается в отдельном окне ^(закройте его, чтобы остановить^)
rem chcp в новом окне обязателен: без него русский вывод службы превращается
rem в мусор — окно от start наследует кодовую страницу системы, а не эту.
start "proxybox - служба" cmd /k "chcp 65001 >nul && set PG_SINGBOX=%SINGBOX%&& target\debug\pg-service.exe"
rem Дать службе занять порт до первого запроса от интерфейса.
timeout /t 2 >nul
exit /b 0

:gpui
call "%~dp0run-gpui.bat"
exit /b %errorlevel%

:dev_tauri
call :dev_precheck dev-tauri
if errorlevel 2 exit /b 0
if errorlevel 1 goto :end
call :tauri_precheck
if errorlevel 1 goto :end
call :service
if errorlevel 1 goto :end
echo. & echo Окно Tauri ^(dev^). Ctrl+C - выход.
call cargo tauri dev
goto :end

:dev_browser
call :dev_precheck dev-browser
if errorlevel 2 exit /b 0
if errorlevel 1 goto :end
call :service
if errorlevel 1 goto :end
echo.
echo Откройте http://127.0.0.1:5173/  - дев-сервер сам ходит в службу.
echo Ctrl+C - выход.
echo.
call pnpm --filter app-shell dev
goto :end

:build
call :require_cargo
if errorlevel 1 goto :end
echo. & echo Сборка установщика...
powershell -NoProfile -ExecutionPolicy Bypass -File "installer\build.ps1"
goto :end

:test
call :require_cargo
if errorlevel 1 goto :end
call cargo test --workspace
goto :end

:doctor
call :require_cargo
if errorlevel 1 goto :end
call cargo build -p pg-cli
if errorlevel 1 goto :end
set "PG_SINGBOX=%SINGBOX%"
echo.
call target\debug\proxybox.exe doctor
goto :end

rem ---------------------------------------------------------------------------
:dev_precheck
set "MISSING="
call :require_cargo
call :check "Node.js" "node -v" "https://nodejs.org  (LTS 20+)"
call :check "pnpm"    "pnpm -v" "npm i -g pnpm"
if defined MISSING exit /b 1
rem --- права: службе нужны админские (TUN и правила брандмауэра) ---
net session >nul 2>nul
if errorlevel 1 (
  echo   [ ! ]  права обычного пользователя - служба НЕ поднимет TUN и не
  echo          поставит правила брандмауэра. Приватный режим не заработает.
  set "ASK="
  set /p "ASK=         Перезапустить от имени администратора? [Y/n]: "
  if /i not "!ASK!"=="n" (
    powershell -NoProfile -Command "Start-Process -FilePath '%~f0' -ArgumentList '%~1' -Verb RunAs"
    exit /b 2
  )
) else (
  echo   [OK]   права администратора
)

echo   - sing-box...
powershell -NoProfile -ExecutionPolicy Bypass -File "installer\get-singbox.ps1"
if errorlevel 1 ( echo   ОШИБКА подготовки sing-box. & exit /b 1 )
echo   - зависимости ^(pnpm install^)...
call pnpm install
if errorlevel 1 ( echo   ОШИБКА pnpm install. & exit /b 1 )
exit /b 0

:require_cargo
call :check "Rust/cargo" "cargo --version" "https://rustup.rs"
if defined MISSING exit /b 1
exit /b 0

:tauri_precheck
rem Tauri проверяет наличие sidecar-бинарников и на dev, не только на сборке.
powershell -NoProfile -ExecutionPolicy Bypass -File "installer\sidecars.ps1" -Config debug
if errorlevel 1 (
  echo.
  echo  Не удалось подготовить sidecar-бинарники ^(src-tauri\binaries^).
  echo.
  exit /b 1
)
cargo tauri --version >nul 2>nul
if errorlevel 1 (
  echo.
  echo  Tauri CLI не найден. Установите:
  echo      cargo install tauri-cli --version "^^2"
  echo  Также нужны WebView2 Runtime ^(на Win11 обычно есть^) и
  echo  VS Build Tools ^(MSVC, C++^).  Подробности: src-tauri\BUILD-WINDOWS.md
  echo.
  exit /b 1
)
exit /b 0

rem ---------------------------------------------------------------------------
:check
rem %~1=имя  %~2=команда-версии  %~3=подсказка по установке
for /f "delims=" %%v in ('%~2 2^>nul') do (
  echo   [OK]   %~1: %%v
  exit /b 0
)
echo   [НЕТ]  %~1 - установка: %~3
set "MISSING=1"
exit /b 0

rem ---------------------------------------------------------------------------
:end
set "RESULT=%errorlevel%"
echo.
pause
exit /b %RESULT%
