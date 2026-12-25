<div align="center">

<img src="Assets/Logo/mark.svg" width="72" height="72" alt="">

<h1>MatterFlow</h1>
<p><strong>Независимый клиент Mattermost для Windows, macOS и Android</strong><br>
Личные чаты, каналы, обсуждения и папки на компьютере и телефоне. В Windows и macOS также доступен eXpress.</p>

<p>
<a href="https://github.com/Bedmah/MatterFlow/releases/download/v0.2.4/MatterFlow-0.2.4-Setup-x64.exe"><img src="https://raw.githubusercontent.com/Bedmah/MatterFlow/v0.2.4/Assets/Badges/download-ru.svg" width="270" alt="Скачать для Windows · 0.2.4 Beta · x64 · EXE"></a>
<a href="https://github.com/Bedmah/MatterFlow/releases/download/macos-v0.0.4/MatterFlow-0.0.4-universal.zip"><img src="https://raw.githubusercontent.com/Bedmah/MatterFlow/macos-v0.0.4/Assets/Badges/download-ru-macos.svg" width="270" alt="Скачать для macOS · 0.0.4 Beta · Intel + Apple Silicon · ZIP"></a>
<a href="https://github.com/Bedmah/MatterFlow/releases/download/android-v0.0.4/MatterFlow-0.0.4.apk"><img src="Assets/Badges/download-ru-android.svg" width="270" alt="Скачать для Android · 0.0.4 Beta · Android 9+ · APK"></a>
</p>
<p>В ZIP для Mac лежат установщик и инструкция. <a href="#macos-12">Что делать, если файл не открывается?</a></p>

<p><strong>Корневой сертификат Минцифры РФ встроен в MatterFlow для Windows, macOS и Android.</strong><br>
Если он нужен для подключения, включите его на экране входа в Mattermost. Устанавливать сертификат в систему не нужно.</p>
<p><sub>Для использования на корпоративных устройствах выбирайте версию, согласованную с вашей организацией.</sub></p>

<p><a href="#windows-024-beta">Windows</a> · <a href="#android-004-beta">Android</a> · <a href="#macos-004-beta">macOS</a> · <a href="#установка">Установка</a> · <a href="CHANGELOG.md">Что нового</a> · <a href="Docs/README.en.md" lang="en">English</a></p>
<p><a href="LICENSE"><img alt="Лицензия MIT" src="https://img.shields.io/badge/%D0%9B%D0%B8%D1%86%D0%B5%D0%BD%D0%B7%D0%B8%D1%8F-MIT-187a68"></a>
<a href="https://github.com/Bedmah/MatterFlow/releases"><img alt="Загрузки установочных пакетов Windows за все версии" title="Загрузки установочных пакетов Windows за все версии" src="https://raw.githubusercontent.com/Bedmah/MatterFlow/download-badges/windows.svg"></a>
<a href="https://github.com/Bedmah/MatterFlow/releases"><img alt="Загрузки установочных пакетов Android за все версии" title="Загрузки установочных пакетов Android за все версии" src="https://raw.githubusercontent.com/Bedmah/MatterFlow/download-badges/android.svg"></a>
<a href="https://github.com/Bedmah/MatterFlow/releases"><img alt="Загрузки установочных пакетов macOS за все версии" title="Загрузки установочных пакетов macOS за все версии" src="https://raw.githubusercontent.com/Bedmah/MatterFlow/download-badges/macos.svg"></a></p>
</div>

## Windows 0.2.4 Beta

![MatterFlow в тёмной теме. Слева папки и список чатов, справа переписка в канале](Docs/Screenshots/Windows/chat.png)

<p align="center"><a href="Docs/Screenshots/Windows/light.png">Светлая тема</a> · <a href="Docs/Screenshots/Windows/thread.png">Чат с открытым обсуждением</a></p>

MatterFlow — независимая альтернатива Mattermost Desktop. Клиент Mattermost написан на Rust с интерфейсом на egui. Для eXpress открывается официальный веб-клиент через Microsoft WebView2. Если вы пользуетесь только Mattermost, WebView2 не нужен.

| Задача | Как это работает |
| --- | --- |
| Разделить рабочие пространства | У каждого аккаунта своя вкладка. Чат или обсуждение можно вынести в отдельное окно. |
| Разобрать непрочитанные | Откройте папку «Новые» или нажмите правой кнопкой на чат и выберите «Прочитал». |
| Упорядочить чаты | Выделите несколько чатов с Ctrl или Shift и перетащите их в папку. Категории Mattermost синхронизируются, умные папки остаются на устройстве. |
| Вернуться к контексту | Нажмите на цитату, чтобы перейти к оригиналу. В личной переписке можно показывать ответы прямо в чате. |
| Отправить снимок экрана | Вставьте его через Ctrl+V и откройте миниатюру. Обрезка, стрелки и выделение применяются к копии. |
| Ответить позже | Выберите «Напомнить» в меню сообщения. Если сервер поддерживает отложенную отправку, её можно настроить через контекстное меню кнопки отправки. |

Возможности в таблице относятся к Mattermost. [Функции eXpress](Docs/Windows/EXPRESS.md) зависят от веб-клиента и настроек вашей организации.

## Android 0.0.4 Beta

Закрепляйте чаты только на телефоне или добавляйте их в избранное Mattermost на всех устройствах. Удерживайте папку, чтобы увидеть, сколько пришло личных сообщений и упоминаний. В настройках можно выбрать вид счётчиков, задать тихие часы и сразу увидеть пример уведомления.

<p align="center"><img src="Docs/Screenshots/Android/compact.png" width="30%" alt="Компактные счётчики в списке чатов"> <img src="Docs/Screenshots/Android/notifications.png" width="30%" alt="Предпросмотр уведомления"> <img src="Docs/Screenshots/Android/folder-settings.png" width="30%" alt="Настройки папок и счётчиков"></p>

**Обновляетесь с 0.0.3?** Откройте «Настройки → Обновления» или [скачайте APK](https://github.com/Bedmah/MatterFlow/releases/download/android-v0.0.4/MatterFlow-0.0.4.apk) и установите его поверх текущей версии.

## macOS 0.0.4 Beta

Счётчики в Dock и строке меню настраиваются отдельно и обновляются после сна. В диагностике уведомлений можно проверить разрешения macOS, стиль баннеров и расписание тишины. В личных сообщениях появились аватары и команда «Прочитать чат».

**Переход с 0.0.3** выполняется вручную через установщик из ZIP. Правила уведомлений и папки сохранятся. Мастер поможет проверить настройки. Следующие версии можно будет скачивать в приложении с проверкой подписи.

Один установщик для Intel и Apple Silicon. Синхронизация Active Directory в разработке.

![MatterFlow for macOS](Docs/Screenshots/macOS/chat.png)

## Установка

| Платформа | Выпуск | Исходники | Проверка |
| --- | --- | --- | --- |
| Windows x64 | [0.2.4 Beta](https://github.com/Bedmah/MatterFlow/releases/tag/v0.2.4) | [Rust](Windows/) | [SHA-256](https://github.com/Bedmah/MatterFlow/releases/download/v0.2.4/SHA256SUMS.txt) · [SBOM](https://github.com/Bedmah/MatterFlow/releases/download/v0.2.4/SBOM.json) |
| Android 9+ | [0.0.4 Beta](https://github.com/Bedmah/MatterFlow/releases/tag/android-v0.0.4) | [Kotlin](Android/) | [SHA-256](https://github.com/Bedmah/MatterFlow/releases/download/android-v0.0.4/SHA256SUMS.txt) · [SBOM](https://github.com/Bedmah/MatterFlow/releases/download/android-v0.0.4/SBOM.json) |
| macOS 12+ | [0.0.4 Beta](https://github.com/Bedmah/MatterFlow/releases/tag/macos-v0.0.4) | [Rust](macOS/) | [SHA-256](https://github.com/Bedmah/MatterFlow/releases/download/macos-v0.0.4/SHA256SUMS.txt) |

### Windows x64

1. Выберите версию Windows в таблице выше и запустите скачанный установщик под своей учётной записью. Права администратора не нужны.
2. Откройте MatterFlow из меню «Пуск». Выберите сервис, укажите адрес сервера и войдите.
3. Пройдите быструю настройку или пропустите её. К ней можно вернуться в разделе «Удобства». Для второго аккаунта откройте «Аккаунты и подключения».

В версиях 0.2.2 и 0.2.3 нажмите кнопку справа вверху и выберите [«Обновить»](Docs/Windows/UPDATING.md). Если у вас 0.2.1 или более ранняя версия, закройте приложение через значок в трее и запустите установщик вручную.

**При обновлении с 0.2.3** правила уведомлений сохраняются. Если вы пропустили 0.2.3, проверьте уведомления и звук. Локальные правила для всех аккаунтов однократно возвращаются к значениям по умолчанию. Настройки приватности и заглушение в Mattermost сохраняются.

Клиент проверяет подпись манифеста обновления и SHA-256 файла. У приложения и установщика нет подписи Authenticode. При ручной установке сверьте SHA-256 с таблицей выше.

### Android 9+

[Скачайте подписанный APK](https://github.com/Bedmah/MatterFlow/releases/download/android-v0.0.4/MatterFlow-0.0.4.apk) и откройте его на телефоне. Уведомления в фоне включаются в настройках. [Руководство и исходники](Android/) · [Что нового](https://github.com/Bedmah/MatterFlow/releases/tag/android-v0.0.4)

### macOS 12+

[Скачайте ZIP с инструкцией](https://github.com/Bedmah/MatterFlow/releases/download/macos-v0.0.4/MatterFlow-0.0.4-universal.zip) · [SHA-256 архива](https://github.com/Bedmah/MatterFlow/releases/download/macos-v0.0.4/MatterFlow-0.0.4-universal.zip.sha256) · [Только PKG](https://github.com/Bedmah/MatterFlow/releases/download/macos-v0.0.4/MatterFlow-0.0.4-universal.pkg)

1. Откройте скачанный ZIP двойным щелчком.
2. Если MatterFlow запущен, закройте его клавишами ⌘Q.
3. Откройте `MatterFlow-0.0.4-universal.pkg` и нажмите «Продолжить» → «Установить».
4. После установки откройте Finder → «Программы» → MatterFlow.

**Если Mac не может проверить разработчика**

Продолжайте, только если скачали файл с GitHub проекта MatterFlow и доверяете ему.

1. Закройте предупреждение. Файл оставьте на диске.
2. Откройте  → «Системные настройки» → «Конфиденциальность и безопасность».
3. Прокрутите вниз до MatterFlow и нажмите **«Всё равно открыть»**. Подтвердите открытие и продолжите установку.

В macOS 12 нужная кнопка находится в разделе «Защита и безопасность» → «Основные».
Если Mac сообщает об угрозе или повреждении файла, не открывайте его.

## Что попробовать в 0.2.4 Beta

- **Быстрая настройка.** Проверьте формат имени на примере, выберите папки и настройте уведомления. Любой шаг можно пропустить и сохранить текущие параметры.
- **Поиск сотрудников.** Если поиск в Active Directory разрешён, он продолжается даже при совпадении в локальном списке. Результаты Mattermost доступны, пока каталог отвечает.
- **Подсказки.** Наведите курсор на аватарку, индикатор присутствия или статус. Видна только подсказка выбранного элемента, длинный текст переносится по строкам.
- **Производительность.** Папки и значки Windows используют уже рассчитанные счётчики. Клиент реже копирует изображения Jira и перерисовывает окно в трее.

<p align="center"><img src="Docs/Screenshots/Windows/setup-ru.png" width="510" alt="Быстрая настройка Windows, пример отображения имени сотрудника"></p>

[Быстрая настройка](Docs/Windows/QUICK_SETUP.md) · [Настройки уведомлений](Docs/Screenshots/Windows/notifications.png) · [Обсуждения](Docs/Screenshots/Windows/discussions.png) · [Как считаются непрочитанные](Docs/Windows/NOTIFICATIONS.md)

## Ещё возможности Windows

- **Графит.** Выберите тему и один из семи акцентов. Фон переписки сохранится при смене темы.
- **Видео.** Откройте ролик по обложке. Воспроизведение поддерживаемых файлов начинается, пока видео ещё загружается.
- **Служебные сообщения.** Откройте меню «…» в чате и выберите, какие события показывать. По нажатию на событие можно перейти в профиль участника.
- **Личные чаты.** Наведите указатель на галочки рядом со временем последнего исходящего сообщения, чтобы увидеть доступное подтверждение.

- **Каналы.** Нажмите на число участников, чтобы увидеть администраторов и добавить коллег. В описании канала ссылки открываются по нажатию на подпись.
- **Пересылка.** Нажмите правой кнопкой на сообщение в канале или группе и выберите «Переслать». Ссылка появится в черновике выбранного чата. Перед отправкой можно дописать комментарий.
- **Список чатов.** Выберите сортировку в разделе «Все», отметьте чат непрочитанным или выключите его показ в «Новых» без изменения уведомлений.

- **Jira Data Center.** Добавьте сервер в «Аккаунты и подключения». Выберите сразу несколько статусов, откройте заявку и прочитайте комментарии. В чатах нажмите на значок Jira на аватарке или сгруппируйте переписки по заявкам в папке Jira.
- **Active Directory.** Ищите сотрудников по имени и логину. Совпадения из каталога добавляются к локальным результатам и ответам Mattermost. Jira и AD подключаются по желанию. Адреса серверов заранее не заданы.
- **Файлы.** Перетащите файл на чат. Чтобы сменить папку, задержите курсор над ней. Удерживайте Shift для переноса всех вложений сообщения. Оригиналы останутся в черновике до отправки.
- **Орфография.** Нажмите правой кнопкой на подчёркнутое слово, чтобы выбрать исправление или добавить его в личный словарь. Проверка русского и английского текста работает локально.
- **Переписка.** Переходите к первому непрочитанному сообщению и возвращайтесь к месту чтения. В списке чатов видны эмодзи. Если известны исходные данные сообщения, отметка об удалении остаётся на его месте.
- **Мастер настройки.** Посмотрите, как будут выглядеть тема, переписка и уведомления. Повторно пройти пять шагов можно в «Настройки → Удобства».

<details>
<summary>Новые экраны на демонстрационных данных</summary>

![Заявки Jira с фильтром по нескольким статусам](Docs/Screenshots/Windows/jira.png)

[Мастер настройки](Docs/Screenshots/Windows/setup.png) · [Поиск сотрудников](Docs/Screenshots/Windows/people.png) · [Орфография](Docs/Screenshots/Windows/spelling.png) · [Перенос файла в чат](Docs/Screenshots/Windows/drag.png)

</details>

<details>
<summary>Настройки чатов и отметки прочтения</summary>

В «Удобствах» можно выбрать папки, избранные реакции и вид переписки. В разделе «Настройки → Внешний вид → Фон чата» доступны шесть узоров, свои цвета и локальные изображения для светлой и тёмной тем.

В разделе «Все» чаты с новыми сообщениями появляются под закреплёнными. Ответы в обсуждениях поднимают только личные диалоги. В папках порядок можно изменить кнопкой справа от поиска.

В Mattermost одна галочка означает, что сервер принял сообщение. Две галочки в личной переписке могут означать, что собеседник отметил чат прочитанным. Это не гарантирует, что он видел конкретную строку. Доступность отметок зависит от сервера.

</details>

## Документация

[Исходники Windows](Windows/) · [Структура проекта](Docs/README.md) · [Сообщить об ошибке](https://github.com/Bedmah/MatterFlow/issues)

[Jira](Docs/Windows/JIRA.md) · [Active Directory](Docs/Windows/AD.md) · [Сетевые обращения и хранение данных](Docs/Windows/SECURITY-AD-JIRA.md)

[Возможности и ограничения](Docs/Windows/COMPATIBILITY_MATRIX.md) · [Развёртывание](Docs/Windows/DEPLOYMENT.md) · [Приватность](Docs/Windows/PRIVACY.md) · [Безопасность](SECURITY.md) · [Сборка](Docs/Windows/BUILD.md) · [Замеры производительности](Docs/Windows/PERFORMANCE.md) · [Лицензии](Docs/Windows/THIRD_PARTY_NOTICES.md)

## Связь с разработчиком

Сообщить об ошибке, задать вопрос или предложить улучшение можно в Telegram — [@bebmah](https://t.me/bebmah).
