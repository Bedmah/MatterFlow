<div align="center">

<img src="Assets/Logo/mark.svg" width="72" height="72" alt="">

<h1>MatterFlow</h1>
<p><strong>Независимый клиент Mattermost для Windows, macOS, Android и Linux</strong><br>
Личные чаты, каналы, обсуждения и папки на компьютере и телефоне. В Windows и macOS также доступен eXpress.</p>

<p>
<a href="https://github.com/Bedmah/MatterFlow/releases/download/v0.2.7/MatterFlow-0.2.7-Setup-x64.exe"><img src="https://raw.githubusercontent.com/Bedmah/MatterFlow/v0.2.7/Assets/Badges/download-ru.svg" width="270" alt="Скачать для Windows · 0.2.7 Beta · x64 · EXE"></a>
<a href="https://github.com/Bedmah/MatterFlow/releases/download/android-v0.0.6/MatterFlow-0.0.6.apk"><img src="https://raw.githubusercontent.com/Bedmah/MatterFlow/android-v0.0.6/Assets/Badges/download-ru-android.svg" width="270" alt="Скачать для Android · 0.0.6 Beta · Android 9+ · APK"></a>
<a href="https://github.com/Bedmah/MatterFlow/releases/download/macos-v0.0.6/MatterFlow-0.0.6-universal.zip"><img src="https://raw.githubusercontent.com/Bedmah/MatterFlow/macos-v0.0.6/Assets/Badges/download-ru-macos.svg" width="270" alt="Скачать для macOS · 0.0.6 Beta · Intel + Apple Silicon · ZIP"></a>
<br>
<a href="#macos-12"><img src="Assets/Badges/icon-macos.svg" width="22" height="22" align="absmiddle" alt="Установка для macOS"></a>&nbsp;<strong>macOS</strong> · В ZIP-архиве есть установщик и инструкция. <a href="#macos-12">Не удаётся открыть установщик?</a>
</p>

<p>
<a href="https://github.com/Bedmah/MatterFlow/releases/download/linux-v0.0.6/matterflow_0.0.6_amd64.deb"><img src="https://raw.githubusercontent.com/Bedmah/MatterFlow/linux-v0.0.6/Assets/Badges/download-ru-linux-deb.svg" width="270" alt="Скачать DEB · Linux 0.0.6 Beta · x86-64"></a>
<a href="https://github.com/Bedmah/MatterFlow/releases/download/linux-v0.0.6/matterflow-0.0.6-1.x86_64.rpm"><img src="https://raw.githubusercontent.com/Bedmah/MatterFlow/linux-v0.0.6/Assets/Badges/download-ru-linux-rpm.svg" width="270" alt="Скачать RPM · Linux 0.0.6 Beta · x86-64"></a>
<br>
<a href="#linux-x86-64"><img src="https://raw.githubusercontent.com/Bedmah/MatterFlow/bef6a8f6ef3917a23b928c8198b44e54af45740c/Assets/Badges/icon-linux.svg" width="22" height="22" align="absmiddle" alt="Установка для Linux"></a>&nbsp;<strong>Linux</strong> · DEB проверен на Ubuntu 24.04, RPM адаптирован для Fedora 33–35.<br>Работа в других дистрибутивах не гарантируется. <a href="#linux-x86-64">Установка и обновление</a>
</p>

<hr>

<p><strong>Корневой сертификат Минцифры РФ встроен в MatterFlow для Windows, macOS, Android и Linux.</strong><br>
Настройка доступна на экране входа в Mattermost. В Linux сначала проверяется системное хранилище. Устанавливать встроенный сертификат в систему не нужно.</p>
<p><sub>Для использования на корпоративных устройствах выбирайте версию, согласованную с вашей организацией.</sub></p>

<p><a href="#windows-027-beta">Windows</a> · <a href="#android-006-beta">Android</a> · <a href="#macos-006-beta">macOS</a> · <a href="#linux-006-beta">Linux</a> · <a href="#установка">Установка</a> · <a href="CHANGELOG.md">Что нового</a> · <a href="Docs/README.en.md" lang="en">English</a></p>
<p><a href="LICENSE"><img alt="Лицензия MIT" src="https://img.shields.io/badge/%D0%9B%D0%B8%D1%86%D0%B5%D0%BD%D0%B7%D0%B8%D1%8F-MIT-187a68"></a>
<a href="https://github.com/Bedmah/MatterFlow/releases"><img alt="Загрузки установочных пакетов Windows за все версии" title="Загрузки установочных пакетов Windows за все версии" src="https://raw.githubusercontent.com/Bedmah/MatterFlow/download-badges/windows.svg"></a>
<a href="https://github.com/Bedmah/MatterFlow/releases"><img alt="Загрузки установочных пакетов Android за все версии" title="Загрузки установочных пакетов Android за все версии" src="https://raw.githubusercontent.com/Bedmah/MatterFlow/download-badges/android.svg"></a>
<a href="https://github.com/Bedmah/MatterFlow/releases"><img alt="Загрузки установочных пакетов macOS за все версии" title="Загрузки установочных пакетов macOS за все версии" src="https://raw.githubusercontent.com/Bedmah/MatterFlow/download-badges/macos.svg"></a>
<a href="https://github.com/Bedmah/MatterFlow/releases"><img alt="Загрузки установочных пакетов Linux за все версии" title="Загрузки установочных пакетов Linux за все версии" src="https://raw.githubusercontent.com/Bedmah/MatterFlow/download-badges/linux.svg"></a></p>
</div>

## Windows 0.2.7 Beta

![MatterFlow в тёмной теме. Слева папки и список чатов, справа переписка в канале](Docs/Screenshots/Windows/chat.png)

<p align="center"><a href="Docs/Screenshots/Windows/light.png">Светлая тема</a> · <a href="Docs/Screenshots/Windows/thread.png">Чат с открытым обсуждением</a></p>

MatterFlow — независимая альтернатива Mattermost Desktop. Клиент Mattermost написан на Rust с интерфейсом на egui. Для eXpress открывается официальный веб-клиент через Microsoft WebView2. Если вы пользуетесь только Mattermost, WebView2 не нужен.

| Задача | Как это работает |
| --- | --- |
| Оставить второй чат открытым | Перетащите чат в область переписки. Потяните разделитель, чтобы изменить размер панелей. Чтобы закрыть второй чат, нажмите ×. |
| Разделить рабочие пространства | У каждого аккаунта своя вкладка. Чат или обсуждение можно вынести в отдельное окно. |
| Разобрать непрочитанные | Откройте папку «Новые» или нажмите правой кнопкой на чат и выберите «Прочитал». |
| Упорядочить чаты | Выделите несколько чатов с Ctrl или Shift и перетащите их в папку. Категории Mattermost синхронизируются, умные папки остаются на устройстве. |
| Вернуться к контексту | Нажмите на цитату, чтобы перейти к оригиналу. В личной переписке можно показывать ответы прямо в чате. |
| Отправить снимок экрана | Вставьте его через Ctrl+V и откройте миниатюру. Обрезка, стрелки и выделение применяются к копии. |
| Ответить позже | Выберите «Напомнить» в меню сообщения. Если сервер поддерживает отложенную отправку, её можно настроить через контекстное меню кнопки отправки. |

Возможности в таблице относятся к Mattermost. [Функции eXpress](Docs/Windows/EXPRESS.md) зависят от веб-клиента и настроек вашей организации.

## Android 0.0.6 Beta

Прочитали чат на компьютере? После сверки с Mattermost телефон уберёт уведомление и обновит счётчик. Ответы в обсуждениях учитываются отдельно. Если связь прервалась, приложение проверит, какие сообщения вы пропустили.

<p align="center"><img src="Docs/Screenshots/Android/chats-005.png" width="30%" alt="Список чатов и счётчики"> <img src="Docs/Screenshots/Android/preview-005.png" width="30%" alt="Предпросмотр без отметки о прочтении"> <img src="Docs/Screenshots/Android/second-chat-005.png" width="30%" alt="Быстрый переход ко второму чату"></p>

**Обновляетесь с 0.0.5?** Откройте «Настройки → Обновления» или [скачайте APK](https://github.com/Bedmah/MatterFlow/releases/download/android-v0.0.6/MatterFlow-0.0.6.apk) и установите его поверх текущей версии.

## macOS 0.0.6 Beta

Прочитали сообщение на телефоне или другом компьютере? Mac сверит отметки с Mattermost, обновит счётчик и уберёт уведомление. Ответы в отдельных обсуждениях учитываются независимо от канала.

После обрыва связи MatterFlow проверяет пропущенные сообщения, в том числе в личных чатах без команды. В диагностике уведомлений видно, когда прошла последняя сверка.

**В версиях 0.0.4 и 0.0.5** выберите «Проверить обновления» в MatterFlow. Для первой установки и более ранних версий [скачайте ZIP с установщиком и инструкцией](https://github.com/Bedmah/MatterFlow/releases/download/macos-v0.0.6/MatterFlow-0.0.6-universal.zip).

Один установщик для Intel и Apple Silicon. Синхронизация Active Directory в разработке.

![MatterFlow for macOS](Docs/Screenshots/macOS/chat.png)

## Linux 0.0.6 Beta

Прочитали сообщение на телефоне? После синхронизации в Linux исчезнут счётчик и уведомление об этом сообщении. В поддерживаемых оболочках можно открыть чат или нажать «Прочитано» прямо в уведомлении.

Откройте два чата рядом или удерживайте аватар для предпросмотра без отметки о прочтении. Работают папки, обсуждения, поиск, уведомления и вставка изображений из буфера обмена. При перезапуске клиент напомнит о файлах в черновике и попросит выбрать их заново.

Выберите [DEB](https://github.com/Bedmah/MatterFlow/releases/download/linux-v0.0.6/matterflow_0.0.6_amd64.deb) или [RPM](https://github.com/Bedmah/MatterFlow/releases/download/linux-v0.0.6/matterflow-0.0.6-1.x86_64.rpm). Обе сборки для x86-64 поддерживают X11 и Wayland. [Установка и обновление](#linux-x86-64) выполняются из терминала. Приложение запускается без sudo.

![MatterFlow для Linux](Docs/Screenshots/Linux/chat.png)

## Установка

| Платформа | Выпуск | Исходники | Проверка |
| --- | --- | --- | --- |
| Windows x64 | [0.2.7 Beta](https://github.com/Bedmah/MatterFlow/releases/tag/v0.2.7) | [Rust](Windows/) | [SHA-256](https://github.com/Bedmah/MatterFlow/releases/download/v0.2.7/SHA256SUMS.txt) · [SBOM](https://github.com/Bedmah/MatterFlow/releases/download/v0.2.7/SBOM.json) |
| Android 9+ | [0.0.6 Beta](https://github.com/Bedmah/MatterFlow/releases/tag/android-v0.0.6) | [Kotlin](Android/) | [SHA-256](https://github.com/Bedmah/MatterFlow/releases/download/android-v0.0.6/SHA256SUMS.txt) · [SBOM](https://github.com/Bedmah/MatterFlow/releases/download/android-v0.0.6/SBOM.json) |
| macOS 12+ | [0.0.6 Beta](https://github.com/Bedmah/MatterFlow/releases/tag/macos-v0.0.6) | [Rust](macOS/) | [SHA-256](https://github.com/Bedmah/MatterFlow/releases/download/macos-v0.0.6/SHA256SUMS.txt) |
| Linux x86-64 | [0.0.6 Beta](https://github.com/Bedmah/MatterFlow/releases/tag/linux-v0.0.6) | [Rust](Linux/) | [SHA-256](https://github.com/Bedmah/MatterFlow/releases/download/linux-v0.0.6/SHA256SUMS.txt) · [SBOM](https://github.com/Bedmah/MatterFlow/releases/download/linux-v0.0.6/SBOM.json) |

### Windows x64

1. Выберите версию Windows в таблице выше и запустите скачанный установщик под своей учётной записью. Права администратора не нужны.
2. Откройте MatterFlow из меню «Пуск». Выберите сервис, укажите адрес сервера и войдите.
3. Пройдите быструю настройку или пропустите её. К ней можно вернуться в разделе «Удобства». Для второго аккаунта откройте «Аккаунты и подключения».

В версиях 0.2.2–0.2.6 нажмите кнопку справа вверху и выберите [«Обновить»](Docs/Windows/UPDATING.md). Если у вас 0.2.1 или более ранняя версия, закройте приложение через значок в трее и запустите установщик вручную.

**При обновлении с 0.2.3–0.2.6** правила уведомлений сохраняются. Если вы пропустили 0.2.3, проверьте уведомления и звук. Локальные правила для всех аккаунтов однократно возвращаются к значениям по умолчанию. Настройки приватности и заглушение в Mattermost сохраняются.

Клиент проверяет подпись манифеста обновления и SHA-256 файла. У приложения и установщика нет подписи Authenticode. При ручной установке сверьте SHA-256 с таблицей выше.

### Android 9+

[Скачайте подписанный APK](https://github.com/Bedmah/MatterFlow/releases/download/android-v0.0.6/MatterFlow-0.0.6.apk) и откройте его на телефоне. Уведомления в фоне включаются в настройках. [Руководство и исходники](Android/) · [Что нового](https://github.com/Bedmah/MatterFlow/releases/tag/android-v0.0.6)

### macOS 12+

[Скачайте ZIP с инструкцией](https://github.com/Bedmah/MatterFlow/releases/download/macos-v0.0.6/MatterFlow-0.0.6-universal.zip) · [SHA-256 архива](https://github.com/Bedmah/MatterFlow/releases/download/macos-v0.0.6/MatterFlow-0.0.6-universal.zip.sha256) · [Только PKG](https://github.com/Bedmah/MatterFlow/releases/download/macos-v0.0.6/MatterFlow-0.0.6-universal.pkg)

1. Откройте скачанный ZIP двойным щелчком.
2. Если MatterFlow запущен, закройте его клавишами ⌘Q.
3. Откройте `MatterFlow-0.0.6-universal.pkg` и нажмите «Продолжить» → «Установить».
4. После установки откройте Finder → «Программы» → MatterFlow.

**Если Mac не может проверить разработчика**

Продолжайте, только если скачали файл с GitHub проекта MatterFlow и доверяете ему.

1. Закройте предупреждение. Файл оставьте на диске.
2. Откройте  → «Системные настройки» → «Конфиденциальность и безопасность».
3. Прокрутите вниз до MatterFlow и нажмите **«Всё равно открыть»**. Подтвердите открытие и продолжите установку.

В macOS 12 нужная кнопка находится в разделе «Защита и безопасность» → «Основные».
Если Mac сообщает об угрозе или повреждении файла, не открывайте его.

### Linux x86-64

Закройте MatterFlow, в том числе в трее. Откройте терминал в папке со скачанным пакетом и выполните команду для своей системы.

**Ubuntu 24.04**

```bash
sudo apt install ./matterflow_0.0.6_amd64.deb
```

**Fedora 33–35**

```bash
sudo dnf install ./matterflow-0.0.6-1.x86_64.rpm
```

Для обновления скачайте новый пакет и замените имя файла в команде. Если уже установлена тестовая 0.0.6, используйте [переустановку](Linux/README.md#установка-и-обновление). Запустите MatterFlow из меню приложений или командой `matterflow`.

Пакеты Beta не подписаны. Сверьте SHA-256 по таблице выше. Fedora 33–35 требуется доступ к архивному зеркалу с обновлениями. Для Fedora 33 нужна Mesa 20.3.5 или новее.

## Что нового в 0.2.7 Beta

- **Прочтение на разных устройствах.** После переподключения клиент сверяет с сервером отметки о прочтении чатов и обсуждений, включая ручную отметку «Непрочитано».
- **Загрузка переписки.** На медленном соединении основной и закреплённый чаты дожидаются загрузки нужных сообщений, прежде чем отметить их прочитанными.
- **Черновики и файлы.** Запоздалый ответ сервера больше не сбрасывает новую цитату или вложения. В узком окне файлы можно прокручивать колесом, а ошибки видны на карточках.
- **Обсуждения и встречи.** Поиск учитывает изменения текста и имён участников. Кнопку встречи теперь проще узнать по значку Контур.Толка.
- **Jira.** Исправили потерю связей с сотрудниками при неполном ответе сервера и повторный показ комментариев.

<p align="center"><img src="Docs/Screenshots/Windows/meeting-027.png" width="900" alt="Встречи Контур.Толка в канале и обсуждении рядом"></p>

[Как создать встречу в Толке](Docs/Windows/KTALK.md) · [Быстрая настройка](Docs/Windows/QUICK_SETUP.md) · [Настройки уведомлений](Docs/Screenshots/Windows/notifications.png) · [Обсуждения](Docs/Screenshots/Windows/discussions.png) · [Как считаются непрочитанные](Docs/Windows/NOTIFICATIONS.md)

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

[Исходники Windows](Windows/) · [Руководство Linux](Linux/) · [Сборка Linux](Linux/RELEASE.md) · [Структура проекта](Docs/README.md) · [Сообщить об ошибке](https://github.com/Bedmah/MatterFlow/issues)

[Jira](Docs/Windows/JIRA.md) · [Active Directory](Docs/Windows/AD.md) · [Сетевые обращения и хранение данных](Docs/Windows/SECURITY-AD-JIRA.md)

[Возможности и ограничения](Docs/Windows/COMPATIBILITY_MATRIX.md) · [Развёртывание](Docs/Windows/DEPLOYMENT.md) · [Приватность](Docs/Windows/PRIVACY.md) · [Безопасность](SECURITY.md) · [Сборка](Docs/Windows/BUILD.md) · [Замеры производительности](Docs/Windows/PERFORMANCE.md) · [Лицензии](Docs/Windows/THIRD_PARTY_NOTICES.md)

## Связь с разработчиком

Сообщить об ошибке, задать вопрос или предложить улучшение можно в Telegram — [@bebmah](https://t.me/bebmah).
