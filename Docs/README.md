# Структура MatterFlow

[На главную](../README.md) · [Что нового](../CHANGELOG.md) · [Безопасность](../SECURITY.md)

| Платформа | Исходники и документация | Выпуски |
| --- | --- | --- |
| Windows x64 | [Исходники](../Windows/) · [Руководства](Windows/) · [Снимки экрана](Screenshots/Windows/) | [0.2.6 Beta](https://github.com/Bedmah/MatterFlow/releases/tag/v0.2.6) · [0.1.5 Beta](https://github.com/Bedmah/MatterFlow/releases/tag/v0.1.5) |
| Android 9+ | [Исходники и инструкция](../Android/) · [Снимки экрана](Screenshots/Android/) | [0.0.5 Beta](https://github.com/Bedmah/MatterFlow/releases/tag/android-v0.0.5) · [Скачать APK](https://github.com/Bedmah/MatterFlow/releases/download/android-v0.0.5/MatterFlow-0.0.5.apk) |
| macOS 12+ | [Исходники и инструкция](../macOS/) · [Снимок экрана](Screenshots/macOS/chat.png) | [0.0.5 Beta](https://github.com/Bedmah/MatterFlow/releases/tag/macos-v0.0.5) · [Скачать ZIP](https://github.com/Bedmah/MatterFlow/releases/download/macos-v0.0.5/MatterFlow-0.0.5-universal.zip) · [0.0.4 Beta](https://github.com/Bedmah/MatterFlow/releases/tag/macos-v0.0.4) · [0.0.3 Beta](https://github.com/Bedmah/MatterFlow/releases/tag/macos-v0.0.3) · [0.0.2 Beta](https://github.com/Bedmah/MatterFlow/releases/tag/macos-v0.0.2) · [0.0.1 Beta](https://github.com/Bedmah/MatterFlow/releases/tag/macos-v0.0.1) |

Логотип и кнопки скачивания для обеих языковых версий README находятся в [Assets](../Assets/).

## Версии и обновления

У платформ независимая нумерация. Для Windows сохраняются теги вида `v0.2.6`. Для Android используется префикс `android-v`. Для macOS используются теги вида `macos-v0.0.5` и строка `macos` в `versionall.txt`.

С версии 0.2.2 MatterFlow для Windows проверяет строку windows в [versionall.txt](../versionall.txt). В этом файле у каждой платформы своя строка. Прежние клиенты проверяют [version.txt](../version.txt), где сохраняется 0.1.5. Обновиться с версий 0.2.2–0.2.5 до 0.2.6 можно из приложения. Для 0.2.1 и более ранних версий нужна ручная установка. [Как работают последующие обновления](Windows/UPDATING.md).

## Обратная связь

В [сообщении об ошибке](https://github.com/Bedmah/MatterFlow/issues) укажите платформу, версию клиента и шаги для воспроизведения на вымышленных данных. О возможных уязвимостях сообщайте [разработчику лично](../SECURITY.md).
