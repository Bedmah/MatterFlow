# Сборка и выпуск Linux

Все команды ниже запускаются из `Linux/`. Для сравнения с будущим выпуском Windows используйте `git diff --no-index ../Windows/src src`. Изменения общего протокола и интерфейса нужно переносить явно, как в отдельном каталоге macOS.

## Локальная сборка для Ubuntu 24.04

Нужны Rust с поддержкой edition 2024 и Cargo, проверялись с 1.101.0. Сборку и тесты запускайте обычным пользователем. Для установки системных зависимостей используйте терминал.

```bash
sudo apt install build-essential pkg-config libgstreamer1.0-dev libgstreamer-plugins-base1.0-dev libxkbcommon-dev libwayland-dev python3 desktop-file-utils
cargo build --locked
cargo test --locked
./package.sh deb
```

Для Fedora при сборке из исходников нужны gcc-c++, make, pkgconf-pkg-config, gstreamer1-devel, gstreamer1-plugins-base-devel, libxkbcommon-devel, wayland-devel, python3, binutils и rpm-build. Условия запуска описаны в README.md. Для проверки взаимодействия с Secret Service используйте отдельный тестовый профиль. Не запускайте тесты на рабочем сервере.

## Два пакета из одного бинарного файла

Fedora 33 использует glibc 2.32. Бинарный файл, скомпилированный на Ubuntu 24.04, может требовать glibc 2.39. Скрипт проверяет версию символов перед сборкой RPM. Собирайте в окружении с достаточно старым ABI, например Debian Bullseye. Используйте изолированный сборочный узел, ограничьте права и проверьте базовый образ по политике компании.

```bash
docker build --platform linux/amd64 -t matterflow-linux-builder -f packaging/Dockerfile ..
id=$(docker create matterflow-linux-builder)
mkdir -p releases
docker cp "$id:/home/builder/project/Linux/releases/." releases/
docker rm "$id"
./packaging/verify.sh
```

Внутри готового окружения можно напрямую запустить `./package.sh`. Переменная MF_BINARY задаёт уже собранный бинарный файл для упаковки. Скрипт проверяет его версию. Для проверки пакетов нужны rpm, rpm2cpio, cpio, dpkg-deb, desktop-file-utils и readelf. Скрипт проверки исполняет файлы из пакетов, применяйте его только к доверенной сборке. После сборки проверьте вывод `rpm -qpR releases/*.rpm`, наличие библиотек и запуск на каждой целевой ОС. Старый ABI сам по себе не гарантирует работу графического стека.

## Версии и публикация

1. Обновите только версию пакета в Linux/Cargo.toml, соответствующую запись в Linux/Cargo.lock, примеры имён файлов, CHANGELOG.md и RELEASE-NOTES.md внутри Linux. Проверьте кнопки на обеих языковых версиях главной страницы и таблицу Docs/README.md. Проверьте `git status --short`. Приложение берёт версию из Cargo. Не коммитьте target, releases, локальные данные и ключи.
2. Запустите тесты и соберите оба пакета за один запуск в чистом окружении. Установите предыдущую сборку на тестовые машины, войдите в тестовый аккаунт, создайте черновик, закройте клиент и установите новую поверх. Проверьте сохранение настроек и восстановление сессии, работу через корпоративный прокси, уведомления и отсутствие запросов повышения прав из GUI.
3. Для корпоративной поставки подпишите пакеты или манифест по принятой в компании схеме. Если подпись меняет файлы, пересчитайте SHA256SUMS. Публичный ключ для проверки распространяйте независимо. Публичные пакеты Beta 0.0.6 не подписаны. Укажите это в описании выпуска.
4. После слияния в main и разрешения на публикацию подготовьте **отдельный** тег `linux-vX.Y.Z` на проверенном коммите. Windows использует `vX.Y.Z`, macOS и Android используют свои префиксы. Не перемещайте уже опубликованный тег. Следующий пример предназначен для будущего выпуска из проверенного чистого checkout на нужном коммите.

```bash
./packaging/verify.sh
./packaging/release-files.sh
v=0.0.6
tag="linux-v$v"
git tag -a "$tag" -m "MatterFlow Linux $v"
git push origin "refs/tags/$tag"
gh release create "$tag" --repo Bedmah/MatterFlow --verify-tag --draft --prerelease --latest=false \
  --title "MatterFlow для Linux $v Beta" --notes-file RELEASE-NOTES.md \
  "releases/matterflow_${v}_amd64.deb" "releases/matterflow-$v-1.x86_64.rpm" releases/SBOM.json releases/SHA256SUMS.txt
```

5. Сверьте файлы черновика, приложите подпись при её наличии, затем выпустите через GitHub с флагами prerelease и latest=false. Проверьте загрузку, контрольные суммы и имеющиеся подписи обеих сборок. Только после этого добавьте или замените **одну** строку `linux - "0.0.6"` в корневом versionall.txt отдельным коммитом. Не меняйте остальные строки, устаревший version.txt, теги других платформ или их загрузчики. Счётчик downloads.yml учитывает DEB и RPM с тегами linux-v и пропускает служебные файлы. Не используйте общий releases/latest.
6. В клиенте проверьте ручной запрос номера Linux и ссылку на нужный тег. Источник номера версии не авторизует установку. Для исправления выпуска подготовьте новый номер и новый тег.

## Приёмка

- Ubuntu 24.04 и Fedora 33, 34, 35 с актуальными для них обновлениями графики. На каждой машине проверить GNOME Wayland, X11, масштаб 100 и 150 процентов, обычный сеанс без GUI sudo.
- Первый запуск, русский и английский интерфейс, темы, отсутствие AD, повторный запуск и mattermost:// при одном и нескольких аккаунтах.
- Тестовый Mattermost, MFA или SSO по правилам организации, переподключение после сна, приватные каналы, два чата, треды, реакции, отправка вложений и их скачивание. Отдельно проверить Jira и Контур.Толк.
- Закрытая связка ключей, смена учётной записи, поведение при блокировке экрана, тишина, клик по уведомлению, работа с треем и без него, открытие eXpress в браузере.
- Для теста видео подготовьте два локальных синтетических H.264 MP4 длиной 24 секунды с кадрами 480×270, ключевым кадром раз в секунду и размером около 14 МБ. У front.mp4 индекс должен быть в начале, у tail.mp4 в конце. Выполните `MF_VIDEO_QA=/путь/к/роликам cargo test --locked --bin matterflow native_video_ -- --ignored --test-threads=1`.

## Автоматические проверки готовой сборки

Для проверки запуска в X11 нужны Xvfb, xauth, xdotool, dbus-run-session, gnome-keyring и поддержка программного OpenGL. Тест использует временный профиль и отдельный D-Bus. Он проверяет появление окна и запуск второй копии. Запускайте обычным пользователем на доверенной сборке.

```bash
./packaging/verify.sh
./packaging/smoke-x11.sh target/release/matterflow
```

При наличии только пакетов можно распаковать их во временный каталог.

```bash
work=$(mktemp -d)
dpkg-deb -x releases/matterflow_0.0.6_amd64.deb "$work/deb"
mkdir "$work/rpm"
rpm2cpio releases/matterflow-0.0.6-1.x86_64.rpm | (cd "$work/rpm" && cpio -id --no-absolute-filenames)
./packaging/smoke-x11.sh "$work/deb/usr/bin/matterflow"
./packaging/smoke-x11.sh "$work/rpm/usr/bin/matterflow"
```

Результаты пилотной сборки и границы проведённых проверок приведены в [TESTING.md](TESTING.md).

Создать временные тестовые ролики можно локально с помощью gst-launch-1.0, x264enc и mp4mux. Для воспроизведения нужен также декодер H.264.

```bash
fixtures=$(mktemp -d)
for name in front tail
do
    faststart=false
    if [ "$name" = front ]
    then
        faststart=true
    fi
    gst-launch-1.0 -q videotestsrc num-buffers=600 pattern=snow \
        ! video/x-raw,width=480,height=270,framerate=25/1,format=I420 \
        ! x264enc key-int-max=25 tune=zerolatency bitrate=4800 speed-preset=ultrafast threads=1 \
        ! mp4mux faststart="$faststart" ! filesink location="$fixtures/$name.mp4"
done
MF_VIDEO_QA="$fixtures" cargo test --locked --bin matterflow native_video_ -- --ignored --test-threads=1
```
