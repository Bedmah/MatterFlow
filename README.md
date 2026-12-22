<div align="center">

<img src="Assets/Logo/mark.svg" width="72" height="72" alt="">

<h1>MatterFlow</h1>
<p><strong>Независимый клиент Mattermost и eXpress</strong></p>
<p>Чаты Mattermost на компьютере и телефоне. eXpress и несколько окон доступны в клиенте Windows.</p>

<p><a href="https://github.com/Bedmah/MatterFlow/releases/download/v0.1.5/MatterFlow-0.1.5-Setup-x64.exe"><img src="Assets/Badges/download-ru-015.svg" width="324" height="66" alt="Скачать MatterFlow 0.1.5 Beta · Windows x64"></a>
<a href="https://github.com/Bedmah/MatterFlow/releases/download/v0.2.1/MatterFlow-0.2.1-Setup-x64.exe"><img src="Assets/Badges/download-ru.svg" width="324" height="66" alt="Скачать MatterFlow 0.2.1 · Windows x64"></a></p>
<p><a href="https://github.com/Bedmah/MatterFlow/releases/download/android-v0.0.1/MatterFlow-0.0.1.apk"><img src="Assets/Badges/download-ru-android.svg" width="324" height="66" alt="Скачать MatterFlow 0.0.1 Beta · Android 9+ · APK"></a></p>
<p><sub>Для использования на корпоративных устройствах выбирайте версию, согласованную с вашей организацией.</sub></p>

<p><img alt="Платформа Windows x64" src="https://img.shields.io/badge/Windows-x64-2264bd">
<a href="LICENSE"><img alt="Лицензия MIT" src="https://img.shields.io/badge/%D0%9B%D0%B8%D1%86%D0%B5%D0%BD%D0%B7%D0%B8%D1%8F-MIT-187a68"></a>
<a href="https://github.com/Bedmah/MatterFlow/releases"><img alt="Суммарные загрузки файлов всех выпусков" src="https://img.shields.io/github/downloads/Bedmah/MatterFlow/total?label=%D0%97%D0%B0%D0%B3%D1%80%D1%83%D0%B7%D0%BA%D0%B8%20%D1%84%D0%B0%D0%B9%D0%BB%D0%BE%D0%B2&amp;color=187a68"></a></p>

<p><a href="CHANGELOG.md">Что нового</a> · <a href="#установка">Установка</a> · <a href="Docs/README.en.md" lang="en">English</a></p>
</div>

| Платформа | Версия | Установка | Файлы выпуска |
| --- | --- | --- | --- |
| Windows x64 | [0.1.5 Beta](https://github.com/Bedmah/MatterFlow/releases/tag/v0.1.5) | Основной канал обновлений | [SHA-256](https://github.com/Bedmah/MatterFlow/releases/download/v0.1.5/SHA256SUMS.txt) · [SBOM](https://github.com/Bedmah/MatterFlow/releases/download/v0.1.5/SBOM.json) |
| Windows x64 | [0.2.1](https://github.com/Bedmah/MatterFlow/releases/tag/v0.2.1) | Предварительный выпуск, вручную | [SHA-256](https://github.com/Bedmah/MatterFlow/releases/download/v0.2.1/SHA256SUMS.txt) · [SBOM](https://github.com/Bedmah/MatterFlow/releases/download/v0.2.1/SBOM.json) |
| Android 9+ | [0.0.1 Beta](https://github.com/Bedmah/MatterFlow/releases/tag/android-v0.0.1) | [Скачать APK](https://github.com/Bedmah/MatterFlow/releases/download/android-v0.0.1/MatterFlow-0.0.1.apk) | [SHA-256](https://github.com/Bedmah/MatterFlow/releases/download/android-v0.0.1/SHA256SUMS.txt) · [SBOM](https://github.com/Bedmah/MatterFlow/releases/download/android-v0.0.1/SBOM.json) |

![MatterFlow в тёмной теме. Слева папки и список чатов, справа переписка в канале](Docs/Screenshots/Windows/chat.png)

<p align="center"><a href="Docs/Screenshots/Windows/light.png">Светлая тема</a> · <a href="Docs/Screenshots/Windows/thread.png">Чат с открытым обсуждением</a></p>

## Возможности Windows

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

## Android 0.0.1 Beta

Первый выпуск для Android 9 и новее. Войдите в Mattermost по адресу своего сервера и выберите команду. В списке чатов смахните в сторону, чтобы сменить папку, или нажмите на её название. Для отложенной отправки удерживайте кнопку отправки. Локальная проверка орфографии работает на русском и английском языках.

<p align="center"><img src="Docs/Screenshots/Android/chats.png" width="30%" alt="Список чатов"> <img src="Docs/Screenshots/Android/conversation.png" width="30%" alt="Переписка"> <img src="Docs/Screenshots/Android/folders.png" width="30%" alt="Перенос чата"></p>

[Скачайте подписанный APK](https://github.com/Bedmah/MatterFlow/releases/download/android-v0.0.1/MatterFlow-0.0.1.apk) и откройте его на телефоне. Уведомления в фоне включаются в настройках. [Руководство и исходники](Android/) · [Что нового](https://github.com/Bedmah/MatterFlow/releases/tag/android-v0.0.1)

## Установка

### Windows x64

1. Выберите версию Windows в таблице выше и запустите скачанный установщик под своей учётной записью. Права администратора не нужны.
2. Откройте MatterFlow из меню «Пуск». Выберите сервис, укажите адрес сервера и войдите.
3. Пройдите быструю настройку или пропустите её. К ней можно вернуться в разделе «Удобства». Для второго аккаунта откройте «Сервисы».

Встроенная проверка в Windows остаётся на **0.1.5 Beta**. Чтобы перейти на 0.2.1, закройте MatterFlow через значок в трее и запустите установщик вручную.

Приложение и установщик пока без цифровой подписи. Для проверки файла используйте SHA-256 выбранного выпуска.

## Что попробовать в 0.2.1

- **Каналы.** Нажмите на число участников, чтобы увидеть администраторов и добавить коллег. В описании канала ссылки открываются по нажатию на подпись.
- **Пересылка.** Нажмите правой кнопкой на сообщение в канале или группе и выберите «Переслать». Ссылка появится в черновике выбранного чата. Перед отправкой можно дописать комментарий.
- **Список чатов.** Выберите сортировку в разделе «Все», отметьте чат непрочитанным или выключите его показ в «Новых» без изменения уведомлений.

- **Jira Data Center.** Добавьте сервер в «Сервисах». Выберите сразу несколько статусов, откройте заявку и прочитайте комментарии. В чатах нажмите на значок Jira на аватарке или сгруппируйте переписки по заявкам в папке Jira.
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
