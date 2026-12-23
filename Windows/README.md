# MatterFlow для Windows x64

[Скачать MatterFlow](../README.md#установка) · [Документация](../Docs/Windows/) · [Изменения](../CHANGELOG.md)

Здесь находятся исходники клиента на Rust и egui, ресурсы приложения и сценарии сборки установщика.

## Сборка клиента

Подготовьте [инструменты для Windows x64](../Docs/Windows/BUILD.md). Из корня репозитория выполните

```powershell
cd Windows
cargo build --release --locked --no-default-features --bin matterflow
```

Для сборки используйте весь репозиторий. Тесты обновлений обращаются к [versionall.txt](../versionall.txt) в корне, а при упаковке нужны [лицензии](../Docs/Windows/licenses/).

Исходники уже выпущенных версий доступны в соответствующих тегах, например [0.2.1](https://github.com/Bedmah/MatterFlow/tree/v0.2.1/Source).
