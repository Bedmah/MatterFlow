# Структура MatterFlow

[На главную](../README.md) · [Что нового](../CHANGELOG.md) · [Безопасность](../SECURITY.md)

| Платформа | Исходники и документация | Выпуски |
| --- | --- | --- |
| Windows x64 | [Исходники](../Windows/) · [Руководства](Windows/) · [Снимки экрана](Screenshots/Windows/) | [0.2.2 Beta](https://github.com/Bedmah/MatterFlow/releases/tag/v0.2.2) · [0.1.5 Beta](https://github.com/Bedmah/MatterFlow/releases/tag/v0.1.5) |
| Android 9+ | [Исходники и инструкция](../Android/) · [Снимки экрана](Screenshots/Android/) | [0.0.2 Beta](https://github.com/Bedmah/MatterFlow/releases/tag/android-v0.0.2) · [Скачать APK](https://github.com/Bedmah/MatterFlow/releases/download/android-v0.0.2/MatterFlow-0.0.2.apk) |

Логотип и кнопки скачивания для обеих языковых версий README находятся в [Assets](../Assets/).

## Версии и обновления

У платформ независимая нумерация. Для Windows сохраняются теги вида `v0.2.2`. Для Android используется префикс `android-v`.

С версии 0.2.2 MatterFlow для Windows проверяет строку windows в [versionall.txt](../versionall.txt). В этом файле у каждой платформы своя строка. Прежние клиенты проверяют [version.txt](../version.txt), где сохраняется 0.1.5. Для перехода на 0.2.2 нужна ручная установка. [Как работают последующие обновления](Windows/UPDATING.md).

## Обратная связь

В [сообщении об ошибке](https://github.com/Bedmah/MatterFlow/issues) укажите платформу, версию клиента и шаги для воспроизведения на вымышленных данных. О возможных уязвимостях сообщайте [разработчику лично](../SECURITY.md).
