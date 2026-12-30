Первый публичный выпуск MatterFlow для Linux x86-64. Поддерживаются X11 и Wayland.

- Два чата рядом, предпросмотр без отметки о прочтении, папки, обсуждения и уведомления.
- После перезапуска клиент напоминает о вложениях в черновике. Текст не уйдёт без файлов, пока вы не подтвердите отправку без них.
- Клиент учитывает локальные списки отзыва CRL и переподключается при изменении доверенных сертификатов.

[Скачать DEB для Ubuntu 24.04](https://github.com/Bedmah/MatterFlow/releases/download/linux-v0.0.2/matterflow_0.0.2_amd64.deb) · [Скачать RPM для Fedora 33–35](https://github.com/Bedmah/MatterFlow/releases/download/linux-v0.0.2/matterflow-0.0.2-1.x86_64.rpm)

### Установка и обновление

Закройте MatterFlow и выполните команду для своей системы в папке со скачанным файлом.

```bash
# Ubuntu 24.04
sudo apt install ./matterflow_0.0.2_amd64.deb

# Fedora 33–35
sudo dnf install ./matterflow-0.0.2-1.x86_64.rpm
```

Запускайте приложение без sudo. Если уже стоит тестовая 0.0.2, используйте [переустановку](https://github.com/Bedmah/MatterFlow/blob/linux-v0.0.2/Linux/README.md#установка-и-обновление). Для Fedora 33 нужна Mesa 20.3.5 или новее из репозитория обновлений.

Пакеты Beta не подписаны. [Контрольные суммы SHA-256](https://github.com/Bedmah/MatterFlow/releases/download/linux-v0.0.2/SHA256SUMS.txt) · [Состав сборки](https://github.com/Bedmah/MatterFlow/releases/download/linux-v0.0.2/SBOM.json)
