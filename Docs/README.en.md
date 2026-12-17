<div align="center">

<img src="mark.svg" width="72" height="72" alt="">

<h1>MatterFlow</h1>
<p><strong>Mattermost and eXpress desktop client for Windows</strong></p>
<p>Switch work accounts in tabs or move a conversation to a second monitor.</p>

<p><a href="https://github.com/Bedmah/MatterFlow/releases/download/v0.1.5/MatterFlow-0.1.5-Setup-x64.exe"><img src="download-en.svg" alt="Download MatterFlow for Windows x64"></a></p>

<p><a href="https://github.com/Bedmah/MatterFlow/releases/tag/v0.1.5"><img alt="Version 0.1.5 Beta" src="https://img.shields.io/badge/Version-0.1.5%20Beta-2264bd"></a>
<img alt="Windows x64" src="https://img.shields.io/badge/Windows-x64-2264bd">
<a href="../LICENSE"><img alt="MIT license" src="https://img.shields.io/badge/License-MIT-187a68"></a>
<a href="https://github.com/Bedmah/MatterFlow/releases"><img alt="File downloads across all releases" src="https://img.shields.io/github/downloads/Bedmah/MatterFlow/total?label=File%20downloads&amp;color=187a68"></a></p>

<p><a href="../CHANGELOG.md">Changelog (RU)</a> · <a href="#installation">Installation</a> · <a href="../README.md" lang="ru">Русский</a></p>
</div>

![MatterFlow in dark mode with folders, chat list and a sample channel](screenshots/chat.png)

<p align="center"><a href="screenshots/light.png">Light theme</a> · <a href="screenshots/thread.png">Open thread</a> · <a href="screenshots/settings-en.png">English settings</a></p>

## How it works

MatterFlow is an independent alternative to Mattermost Desktop. The native Mattermost client uses Rust and egui. For eXpress, MatterFlow hosts the official web client in Microsoft WebView2. You can use Mattermost without installing WebView2.

| Task | How to do it |
| --- | --- |
| Separate workspaces | Open each account in its own tab. Move a chat or thread into a separate window. |
| Catch up | Open the unread folder or right-click a chat to mark it as read. |
| Organize chats | Select chats with Ctrl or Shift and drag them into folders. Mattermost categories sync across clients. Smart folders stay on this device. |
| Find context | Click a quote to jump to the original message. Show replies inline in direct messages if you prefer. |
| Share a screenshot | Paste with Ctrl+V and click the thumbnail. Cropping, highlighting and arrows apply to a copy. |
| Reply later | Set a reminder from a message menu. If your server supports scheduled posts, use the calendar next to the message box. |

The table describes Mattermost. [eXpress features](EXPRESS.md) depend on the web client and your organization's settings.

## Installation

1. [Download the Windows x64 installer](https://github.com/Bedmah/MatterFlow/releases/download/v0.1.5/MatterFlow-0.1.5-Setup-x64.exe) and run it under your Windows account. No administrator privileges are required.
2. Open MatterFlow from the Start menu, choose a service, enter your server address and sign in.
3. Complete or skip quick setup. Reopen it from Convenience or add another account under Services.

**Updating.** Quit MatterFlow from the system tray and run the installer over the previous version. Local themes are stored separately. You can disable GitHub update checks in settings.

**Security.** The app and installer are unsigned. [SHA-256 checksums](https://github.com/Bedmah/MatterFlow/releases/download/v0.1.5/SHA256SUMS.txt) · [Software bill of materials](https://github.com/Bedmah/MatterFlow/releases/download/v0.1.5/SBOM.json)

## Try in 0.1.5

- Select part of a message and right-click to copy the selection or the whole message.
- Enable mouse wheel zoom for photos under Convenience. By default, hold Ctrl while scrolling to zoom.
- Turn off interface animations in Settings → General. MatterFlow also respects the Windows animation setting.

<details>
<summary>Chat settings and read indicators</summary>

Open Convenience to choose folders, favorite reactions and chat layout. Under Settings → Appearance → Chat background, choose from six patterns, custom colors or local images for light and dark themes.

In All, new messages move a chat just below your pins. Thread replies move direct messages up the list but leave groups and channels in place. Use the button next to search to change the order in a folder.

In Mattermost, one check means the server accepted the message. Two checks in a direct message can mean the recipient marked the conversation as read. This does not guarantee they saw a specific line. Availability depends on your server.

</details>

## Documentation in Russian

[Capabilities and limits](COMPATIBILITY_MATRIX.md) · [Deployment](DEPLOYMENT.md) · [Privacy](PRIVACY.md) · [Security](SECURITY.md) · [Build](BUILD.md) · [Performance testing](PERFORMANCE.md) · [Notices](THIRD_PARTY_NOTICES.md)

## Contact the developer

For questions, bug reports and suggestions, contact [@bebmah](https://t.me/bebmah) on Telegram.
