# Лицензии компонентов

Знак приложения рисуется кодом [mark.rs](../../Windows/assets/mark.rs). Собственный код распространяется по [MIT](../../LICENSE). Список пакетов для Windows GNU, включая зависимости сборки и тестов, приведён в [DEPENDENCIES.md](DEPENDENCIES.md). В установку входит THIRD_PARTY_NOTICES.txt с текстами лицензий из закреплённых пакетов и дополнительными уведомлениями из [licenses](licenses/). В приложении откройте «О программе».

- Атлас Lucide Static 1.91.0 поставляется по [ISC и MIT](licenses/Lucide.txt).
- Для WebView2Loader.dll x64 из Microsoft.Web.WebView2 1.0.3800.47 применяются [лицензия](licenses/WebView2-LICENSE.txt) и [уведомления](licenses/WebView2-NOTICE.txt). Runtime устанавливается отдельно.
- Шрифты epaint_default_fonts имеют собственные условия, включённые в уведомления. Системные шрифты Windows не распространяются с приложением.
- Установщик собран средствами [NSIS](https://nsis.sourceforge.io/License). Набор инструментов и компилятор в поставку не входят.

SBOM.json охватывает разрешённый Cargo граф обычных зависимостей для x86_64-pc-windows-gnu, загрузчик и Lucide. Это список пакетов, а не отчёт о байтах, оставшихся после линковки. Windows, браузерный Runtime, серверы, их веб-клиенты и внешние плагины в дистрибутив не входят. Названия Mattermost и eXpress принадлежат их владельцам.

## Орфография

- Изменённый [Hunspell 1.7.3](https://github.com/hunspell/hunspell/tree/v1.7.3) распространяется по [MPL 1.1](../../Windows/assets/spell/COPYING.MPL). Первоначальный разработчик — Németh László. Hunspell основан на MySpell Кевина Хендрикса. Для чтения встроенных словарей изменён FileMgr. [Исходники этой версии](https://github.com/Bedmah/MatterFlow/tree/v0.2.0/Source/assets/spell) и [перечень изменений](../../Windows/assets/spell/MODIFICATIONS.md) доступны вместе с выпуском.
- Неизменённые словари из [LibreOffice](https://github.com/LibreOffice/dictionaries) сохраняют исходные уведомления и условия распространения для [ru_RU](../../Windows/assets/spell/README_ru_RU.txt) и [en_US](../../Windows/assets/spell/README_en_US.txt).
- Частотные таблицы основаны на [FrequencyWords](https://github.com/hermitdave/FrequencyWords) Hermit Dave, OPUS OpenSubtitles2018. [Отфильтрованные данные](../../Windows/assets/spell/FREQUENCY.txt) распространяются по [CC BY-SA 4.0](https://creativecommons.org/licenses/by-sa/4.0/). Исходные частоты слов сохранены.
