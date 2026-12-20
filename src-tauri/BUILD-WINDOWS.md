# Сборка на Windows

Окно Windows собирается из `src-gpui`. Пакет собирает MakeNSIS напрямую
из `installer/proxybox.nsi`. Для этого достаточно Rust, Go и инструментов
Windows. WebView2, Node.js, pnpm и Tauri CLI нужны для разработки оболочки
WebView.

## Что нужно

- rustup, MSVC Build Tools и Windows SDK
- Go 1.26 или новее для сборки закреплённой версии sing-box

## Сборка

```powershell
pwsh installer\build.ps1
```

Скрипт собирает окно, службу, CLI и sing-box. В установщик входит
`pg-desktop.exe` из GPUI, `pg-service.exe`, `proxybox.exe`, `sing-box.exe`
и `binaries/LICENSE-sing-box.txt`. На первом запуске скрипт скачивает
закреплённые NSIS 3.11 и плагин NSIS для закрытия и запуска окна. Их контрольные
суммы проверяются перед использованием. Готовый файл находится в
`target/nsis/proxybox_<версия>_<архитектура>-setup.exe`.
Для arm64 запускайте сборку на Windows arm64 с соответствующим Rust toolchain.

Версия sing-box и набор модулей закреплены в `installer/sing-box.env`.
Ядро собирается без отладочных символов и встроенного модуля Tailscale.
Установленный отдельно клиент Tailscale использует свою службу.

## Выпуск

Синхронизируйте версии в `src-gpui/Cargo.toml`, `src-gpui/Cargo.lock` и
`src-tauri/tauri.conf.json`. Тег выпуска имеет вид `vX.Y.Z`.

При push в master и в pull request за тесты GPUI и сборку пакета отвечает
`windows-gpui` в обычном CI. После тега `.github/workflows/release.yml` на windows-latest прогоняет тесты,
собирает тем же `installer/build.ps1` (sing-box собирается из исходников) и кладёт
установщик в релиз GitHub. Тег обязан совпадать с версией из `tauri.conf.json` —
иначе сборка падает первым же шагом, до долгой части.

Подписи в CI нет: сертификат — свойство машины сборки. Нужна подписанная
сборка — собирайте `build.ps1 -Thumbprint …` у себя и заливайте файл в релиз
руками.

## Что делает установщик

Ставит per-machine в `Program Files`, кладёт рядом окно, службу, CLI и sing-box,
затем вызывает `pg-service.exe install` — регистрация службы `proxybox`
(LocalSystem, автозапуск) и её немедленный старт. Установка идемпотентна: если
служба уже в SCM (обновление поверх, остановленная служба от прошлой версии),
ей переписываются настройки и она запускается, а не считается ошибкой. Удаление вызывает
`pg-service.exe uninstall`: остановка службы, снятие блокирующих правил
брандмауэра, удаление из SCM.

При обновлении с 0.9.2 и 0.10.0 установщик берёт каталог из записи Windows,
останавливает службу и заменяет файлы на месте. Существующие ярлыки,
закрепление, автозапуск и данные пользователя сохраняются.

## Проверка после установки

```powershell
sc query proxybox
"C:\Program Files\proxybox\proxybox.exe" doctor
"C:\Program Files\proxybox\proxybox.exe" status
```

## Подпись

```powershell
# отпечаток сертификата в хранилище машины
Get-ChildItem Cert:\CurrentUser\My -CodeSigningCert | Select-Object Thumbprint, Subject
pwsh installer\build.ps1 -Thumbprint 0123456789ABCDEF0123456789ABCDEF01234567
```

Отпечаток передаётся параметром, а не лежит в `tauri.conf.json`: сертификат —
свойство машины сборки, а не репозитория. `sidecars.ps1` подписывает службу и
CLI, а `build.ps1` подписывает копию окна. MakeNSIS вызывает `signtool` для
деинсталлятора и готового установщика. Нужен Windows SDK с `signtool` в `PATH`.

Без `-Thumbprint` сборка проходит, но SmartScreen предупредит при установке —
скрипт об этом скажет. Подпись вложенного `sing-box.exe` зависит от
того, собран ли он из исходников скриптом или передан через `-SingBox`.
