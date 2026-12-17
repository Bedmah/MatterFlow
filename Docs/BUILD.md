# Сборка для Windows x64

Нужны PowerShell 7.3+, Git, Rust stable x86_64-pc-windows-gnu с rustfmt и clippy, MinGW-w64 с windres, cargo-deny и NSIS 3 Unicode. Проверены Rust 1.100.1 и cargo-deny 0.22.3. Сборка получает зависимости из crates.io. Cargo.lock фиксирует версии. Загрузчик WebView2 x64 извлекается из пакета webview2-com-sys по ожидаемому SHA-256. Установка Runtime для сборки не нужна.

GNU dlltool требует каталог промежуточных файлов с латинскими символами. Для пути исходников с кириллицей задайте в PowerShell `$env:CARGO_TARGET_DIR = Join-Path $env:LOCALAPPDATA 'MatterFlowBuild\target'` либо другой доступный путь ASCII. Сценарий упаковки задаёт этот каталог автоматически, если переменная не определена.

Из каталога Source выполните

```powershell
cargo fmt --all -- --check
cargo clippy --workspace --all-targets --locked -- -D warnings
cargo clippy --workspace --all-targets --features lab --locked -- -D warnings
cargo test --workspace --locked
cargo test --workspace --locked --features lab
cargo deny check advisories licenses
cargo build --release --locked --no-default-features --bin matterflow
```

Для локальной сборки установщика 0.1.4 из каталога Source выполните в PowerShell

```powershell
$out = Join-Path $env:LOCALAPPDATA ("MatterFlowBuild/" + [guid]::NewGuid().ToString("N"))
./scripts/build.ps1 -OutDir $out
```

Установщик Windows x64, SBOM.json и SHA256SUMS.txt появятся в подпапке release. Нужен makensis.exe в PATH или NSIS в Ubuntu WSL. Для распакованного пакета NSIS в WSL переменная MF_NSIS_ROOT указывает на каталог, содержащий usr/bin и usr/share. При этом файлы сборки и источник должны быть доступны пользователю nobody.

Скрипт release.ps1 рассчитан только на первый импорт 0.1.0. Для следующих версий используйте build.ps1. Скрипт сверяет Cargo.toml и version.txt. Номер для EXE и интерфейса задаётся в Cargo.toml. Обновляйте также Cargo.lock, CHANGELOG и обе версии README.

Примеры с lab предназначены для одноразового сервера и синтетических пользователей. Не запускайте их с рабочими учётными данными. Для обычной сборки опустите lab.

### Ресурсы фона

В `build.rs` из шести локальных SVG в `assets/backgrounds` создаются одноканальные маски 256, 640 и 1280 пикселей. Для преобразования при сборке используется resvg. Клиент загружает подходящую маску по размеру и DPI. Фотографии и отдельные локальные пакеты оформления не участвуют в сборке.

Публичный установщик собирается с `--release --locked --no-default-features --bin matterflow`. Карта сетевых назначений и ограничения хранения данных описаны в [NETWORK.md](NETWORK.md) и [PRIVACY.md](PRIVACY.md).
