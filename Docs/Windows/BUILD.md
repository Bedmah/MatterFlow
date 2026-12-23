# Сборка для Windows x64

Нужны PowerShell 7.3+, Git, Rust stable x86_64-pc-windows-gnu с rustfmt и clippy, MinGW-w64 с windres, cargo-deny и NSIS 3 Unicode. Проверены Rust 1.100.1 и cargo-deny 0.22.3. Сборка получает зависимости из crates.io. Cargo.lock фиксирует версии. Загрузчик WebView2 x64 извлекается из пакета webview2-com-sys по ожидаемому SHA-256. Установка Runtime для сборки не нужна.

GNU dlltool требует каталог промежуточных файлов с латинскими символами. Для пути исходников с кириллицей задайте в PowerShell `$env:CARGO_TARGET_DIR = Join-Path $env:LOCALAPPDATA 'MatterFlowBuild\target'` либо другой доступный путь ASCII. Сценарий упаковки задаёт этот каталог автоматически, если переменная не определена.

Из каталога Windows выполните

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo clippy --workspace --all-targets --features lab --locked -- -D warnings
cargo test --workspace --locked
cargo test --workspace --locked --features lab
cargo deny check advisories licenses
cargo build --release --locked --no-default-features --bin matterflow
```

Для локальной сборки установщика 0.2.2 из каталога Windows выполните в PowerShell

```powershell
$out = Join-Path $env:LOCALAPPDATA ("MatterFlowBuild/" + [guid]::NewGuid().ToString("N"))
./scripts/build.ps1 -OutDir $out
```

Установщик Windows x64, SBOM.json и SHA256SUMS.txt появятся в подпапке release. Нужен makensis.exe в PATH или NSIS в Ubuntu WSL. Для распакованного пакета NSIS в WSL переменная MF_NSIS_ROOT указывает на каталог, содержащий usr/bin и usr/share. При этом файлы сборки и источник должны быть доступны пользователю nobody.

Скрипт release.ps1 рассчитан только на первый импорт 0.1.0. Для следующих версий используйте build.ps1. Скрипт читает версию пакета из Cargo.toml через cargo metadata. Её используют EXE, интерфейс, установщик и SBOM. При выпуске обновляйте Cargo.lock, CHANGELOG и обе версии README. С версии 0.2.2 клиент Windows проверяет запись windows в корневом versionall.txt. Устаревший version.txt предназначен для прежних клиентов. Локальная сборка не меняет эти файлы.

Примеры с lab предназначены для одноразового сервера и синтетических пользователей. Не запускайте их с рабочими учётными данными. Для обычной сборки опустите lab.

### Ресурсы фона

В `build.rs` из шести локальных SVG в `assets/backgrounds` создаются одноканальные маски 256, 640 и 1280 пикселей. Для преобразования при сборке используется resvg. Клиент загружает подходящую маску по размеру и DPI. Фотографии и отдельные локальные пакеты оформления не участвуют в сборке.

Публичный установщик собирается с `--release --locked --no-default-features --bin matterflow`. Карта сетевых назначений и ограничения хранения данных описаны в [NETWORK.md](NETWORK.md) и [PRIVACY.md](PRIVACY.md).

Для 0.2.2 также нужны g++ с C++17, GNU ar и статическая libstdc++ из комплекта MinGW-w64. Библиотека Hunspell 1.7.3 взята из https://github.com/hunspell/hunspell/releases/tag/v1.7.3 по MPL 1.1. Исходники входят в Windows/assets/spell/hunspell. В filemgr.cxx и filemgr.hxx чтение с диска заменено чтением ресурсов EXE. Неизменённые словари ru_RU и en_US взяты из https://github.com/LibreOffice/dictionaries. Тексты лицензий поставляются с исходниками и в THIRD_PARTY_NOTICES.txt.
Для сортировки исправлений используются локальные частотные таблицы RU и EN. Источники и условия CC BY-SA 4.0 приведены в Windows/assets/spell/FREQUENCY.txt и в уведомлениях о сторонних компонентах.

Для выпуска с возможностью установки из клиента добавьте флаг -SignUpdate. [Порядок подписания и проверки](UPDATING.md).
