# Сборка на Windows

Окно Windows собирается из `src-gpui`. Tauri CLI упаковывает готовый
исполняемый файл в NSIS. Для этого не требуются WebView2, Node.js и pnpm.

## Что нужно

- rustup, MSVC Build Tools и Windows SDK
- `cargo install tauri-cli --version "^2" --locked`
- Go для сборки закреплённой версии sing-box

## Сборка

```powershell
pwsh installer\build.ps1
```

Скрипт собирает окно, службу, CLI и sing-box. В установщик входит
`pg-desktop.exe` из GPUI. Готовый установщик находится в
`src-tauri\target\gpui\release\bundle\nsis\`.
Для arm64 запускайте сборку на Windows arm64 с соответствующим Rust toolchain.

## Выпуск

Синхронизируйте версии в `src-gpui/Cargo.toml`, `src-gpui/Cargo.lock` и
`src-tauri/tauri.conf.json`. Тег выпуска имеет вид `vX.Y.Z`.

Дальше `.github/workflows/release.yml` на windows-latest прогоняет тесты,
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
CLI до упаковки, Tauri — окно и сам установщик. Нужен `signtool` из Windows SDK
в `PATH`.

Без `-Thumbprint` сборка проходит, но SmartScreen предупредит при установке —
скрипт об этом скажет. `sing-box.exe` подписан своим издателем; пересобирать и
подписывать его самим вы вправе, это GPL-бинарник.
