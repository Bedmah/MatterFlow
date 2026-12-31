MatterFlow для Linux x86-64 · X11 и Wayland

- Исправили синхронизацию прочтения между устройствами. После перебоев связи клиент повторно сверяет счётчики с Mattermost.
- Уведомления о прочитанных и удалённых сообщениях снимаются. Исправили потерю кликов по баннерам и обработку уведомлений после смены команды.
- Исправили восстановление черновиков с вложениями, поиск в обсуждениях и отображение вложений в узких окнах.

[Скачать DEB](https://github.com/Bedmah/MatterFlow/releases/download/linux-v0.0.6/matterflow_0.0.6_amd64.deb) · [Скачать RPM](https://github.com/Bedmah/MatterFlow/releases/download/linux-v0.0.6/matterflow-0.0.6-1.x86_64.rpm) · [Исходники Linux](https://github.com/Bedmah/MatterFlow/tree/linux-v0.0.6/Linux)

### Установка и обновление

Версию 0.0.2 можно обновить без удаления профиля. Закройте MatterFlow, включая значок в трее, и выполните команду для своей системы в каталоге со скачанным пакетом.

```bash
# Ubuntu 24.04
sudo apt install ./matterflow_0.0.6_amd64.deb

# Fedora 33–35
sudo dnf install ./matterflow-0.0.6-1.x86_64.rpm
```

Запускайте приложение без sudo. Если уже стоит тестовая 0.0.6, используйте [переустановку](https://github.com/Bedmah/MatterFlow/blob/linux-v0.0.6/Linux/README.md#установка-и-обновление). Для Fedora 33 нужна Mesa 20.3.5 или новее из репозитория обновлений.

Пакеты Beta не подписаны. [Контрольные суммы SHA-256](https://github.com/Bedmah/MatterFlow/releases/download/linux-v0.0.6/SHA256SUMS.txt) · [Состав сборки](https://github.com/Bedmah/MatterFlow/releases/download/linux-v0.0.6/SBOM.json)
