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

Для упаковки из чистого первого коммита с исходниками выполните в Source `./scripts/release.ps1`. По умолчанию создаётся новый каталог в LocalAppData/MatterFlowBuild. Нужен makensis.exe в PATH или NSIS в Ubuntu WSL. Для распакованного пакета NSIS в WSL переменная MF_NSIS_ROOT указывает на каталог, содержащий usr/bin и usr/share. При этом файлы сборки и источник должны быть доступны пользователю nobody. Для последующих локальных экспериментов независимо от истории Git используйте `./scripts/build.ps1 -OutDir C:\Builds\MatterFlow-test` с новой папкой вне Git. Поддерживаются пути без переноса строк.

Скрипт подготовки проверяет version.txt, манифест, ресурсы, ссылки, автора, состав дерева и исходный архив. Публикация ограничена первым импортом 0.1.0, требует отдельного допуска, GitHub CLI и явного флага. Не публикуйте результаты стендов. Локальный тест последовательности доступен через `./scripts/release-test.ps1`. При смене версии меняйте Cargo.toml и обновляйте Cargo.lock, version.txt, заголовок CHANGELOG и обе версии README. Манифест задаёт номер для EXE и интерфейса. Параметры установщика и SBOM берутся из проверенного version.txt.

Примеры с lab предназначены для одноразового сервера и синтетических пользователей. Не запускайте их с рабочими учётными данными. Для обычной сборки опустите lab.
