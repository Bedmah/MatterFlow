<div align="center">

<img src="../Assets/Logo/mark.svg" width="72" height="72" alt="">

<h1>MatterFlow</h1>
<p><strong>Independent client for Mattermost and eXpress</strong></p>
<p>Mattermost chats on your desktop and phone. The Windows client also supports eXpress and multiple windows.</p>

<p><a href="https://github.com/Bedmah/MatterFlow/releases/download/v0.1.5/MatterFlow-0.1.5-Setup-x64.exe"><img src="../Assets/Badges/download-en-015.svg" width="324" height="66" alt="Download MatterFlow 0.1.5 Beta · Windows x64"></a>
<a href="https://github.com/Bedmah/MatterFlow/releases/download/v0.2.1/MatterFlow-0.2.1-Setup-x64.exe"><img src="../Assets/Badges/download-en.svg" width="324" height="66" alt="Download MatterFlow 0.2.1 · Windows x64"></a></p>
<p><a href="https://github.com/Bedmah/MatterFlow/releases/download/android-v0.0.1/MatterFlow-0.0.1.apk"><img src="../Assets/Badges/download-en-android.svg" width="324" height="66" alt="Download MatterFlow 0.0.1 Beta · Android 9+ · APK"></a></p>
<p><sub>For corporate devices, choose the version approved by your organization.</sub></p>

<p><img alt="Windows x64" src="https://img.shields.io/badge/Windows-x64-2264bd">
<a href="../LICENSE"><img alt="MIT license" src="https://img.shields.io/badge/License-MIT-187a68"></a>
<a href="https://github.com/Bedmah/MatterFlow/releases"><img alt="File downloads across all releases" src="https://img.shields.io/github/downloads/Bedmah/MatterFlow/total?label=File%20downloads&amp;color=187a68"></a></p>

<p><a href="../CHANGELOG.md">Changelog (RU)</a> · <a href="#installation">Installation</a> · <a href="../README.md" lang="ru">Русский</a></p>
</div>

| Platform | Version | Installation | Release files |
| --- | --- | --- | --- |
| Windows x64 | [0.1.5 Beta](https://github.com/Bedmah/MatterFlow/releases/tag/v0.1.5) | Default update channel | [SHA-256](https://github.com/Bedmah/MatterFlow/releases/download/v0.1.5/SHA256SUMS.txt) · [SBOM](https://github.com/Bedmah/MatterFlow/releases/download/v0.1.5/SBOM.json) |
| Windows x64 | [0.2.1](https://github.com/Bedmah/MatterFlow/releases/tag/v0.2.1) | Pre-release, manual installation | [SHA-256](https://github.com/Bedmah/MatterFlow/releases/download/v0.2.1/SHA256SUMS.txt) · [SBOM](https://github.com/Bedmah/MatterFlow/releases/download/v0.2.1/SBOM.json) |
| Android 9+ | [0.0.1 Beta](https://github.com/Bedmah/MatterFlow/releases/tag/android-v0.0.1) | [Download APK](https://github.com/Bedmah/MatterFlow/releases/download/android-v0.0.1/MatterFlow-0.0.1.apk) | [SHA-256](https://github.com/Bedmah/MatterFlow/releases/download/android-v0.0.1/SHA256SUMS.txt) · [SBOM](https://github.com/Bedmah/MatterFlow/releases/download/android-v0.0.1/SBOM.json) |

![MatterFlow in dark mode with folders, chat list and a sample channel](Screenshots/Windows/chat.png)

<p align="center"><a href="Screenshots/Windows/light.png">Light theme</a> · <a href="Screenshots/Windows/thread.png">Open thread</a> · <a href="Screenshots/Windows/settings-en.png">English settings</a></p>

## Windows features

MatterFlow is an independent alternative to Mattermost Desktop. The native Mattermost client uses Rust and egui. For eXpress, MatterFlow hosts the official web client in Microsoft WebView2. You can use Mattermost without installing WebView2.

| Task | How to do it |
| --- | --- |
| Separate workspaces | Open each account in its own tab. Move a chat or thread into a separate window. |
| Catch up | Open the unread folder or right-click a chat to mark it as read. |
| Organize chats | Select chats with Ctrl or Shift and drag them into folders. Mattermost categories sync across clients. Smart folders stay on this device. |
| Find context | Click a quote to jump to the original message. Show replies inline in direct messages if you prefer. |
| Share a screenshot | Paste with Ctrl+V and click the thumbnail. Cropping, highlighting and arrows apply to a copy. |
| Reply later | Set a reminder from a message menu. If your server supports scheduled posts, right-click the send button. |

The table describes Mattermost. [eXpress features](Windows/EXPRESS.md) depend on the web client and your organization's settings.

## Android 0.0.1 Beta

The first Android release supports Mattermost chats, channels, threads, scheduled messages, server folders and local spelling checks in Russian and English. The interface is in Russian. Swipe or tap to switch folders. Hold the send button to schedule a message.

<p align="center"><img src="Screenshots/Android/chats.png" width="30%" alt="Chat list"> <img src="Screenshots/Android/conversation.png" width="30%" alt="Conversation"> <img src="Screenshots/Android/folders.png" width="30%" alt="Moving a chat"></p>

[Download the signed APK](https://github.com/Bedmah/MatterFlow/releases/download/android-v0.0.1/MatterFlow-0.0.1.apk) and open it on your phone. Background notifications are optional. [Android guide and source](../Android/) · [Release notes](https://github.com/Bedmah/MatterFlow/releases/tag/android-v0.0.1)

## Installation

### Windows x64

1. Choose a Windows version above and run the installer under your Windows account. No administrator privileges are required.
2. Open MatterFlow from the Start menu, choose a service, enter your server address and sign in.
3. Complete or skip quick setup. Reopen it from Convenience or add another account under Services.

The Windows updater stays on **0.1.5 Beta**. To switch to 0.2.1, exit MatterFlow from the system tray and run the installer manually.

The application and installer are unsigned. Check the SHA-256 digest for your chosen release.

## What to try in 0.2.1

- **Channels.** Select the member count to see channel admins and add teammates. Links in the channel description now open when you click their labels.
- **Forwarding.** Right-click a channel or group message and choose Forward. A link goes into the destination chat draft so you can add a comment before sending.
- **Chat list.** Choose the sort order in All, mark a chat as unread or hide it from Unread without changing notifications.

- **Jira Data Center.** Connect a server under Services to see your issues, filter by several statuses and read comments. Select a Jira badge on an avatar or group conversations by issue in the Jira folder.
- **Active Directory.** Find colleagues by name or login. Directory results appear alongside local and Mattermost matches. Jira and AD are optional and have no preset server.
- **Files.** Drag a file onto a conversation. Hover over a folder to switch to it. Hold Shift to select the attachments of one post. The originals stay in the draft until you send it.
- **Spelling.** Right-click an underlined word to choose a correction or add it to your personal dictionary. Russian and English spelling checks run locally.
- **Chats.** Jump to the first unread post, return to where you were reading and see emoji in sidebar previews. A deleted post keeps its place when the original metadata is available.
- **Setup.** Preview the theme, chat layout and notifications. Reopen the five-step wizard from Settings → Convenience.

<details>
<summary>Explore the new screens with sample data</summary>

![Jira issues and status filters](Screenshots/Windows/jira.png)

[Quick setup](Screenshots/Windows/setup.png) · [Employee search](Screenshots/Windows/people.png) · [Spelling](Screenshots/Windows/spelling.png) · [Drag to a chat](Screenshots/Windows/drag.png)

</details>

<details>
<summary>Chat settings and read indicators</summary>

Open Convenience to choose folders, favorite reactions and chat layout. Under Settings → Appearance → Chat background, choose from six patterns, custom colors or local images for light and dark themes.

In All, new messages move a chat just below your pins. Thread replies move direct messages up the list but leave groups and channels in place. Use the button next to search to change the order in a folder.

In Mattermost, one check means the server accepted the message. Two checks in a direct message can mean the recipient marked the conversation as read. This does not guarantee they saw a specific line. Availability depends on your server.

</details>

## Documentation in Russian

[Windows source](../Windows/) · [Project structure](README.md) · [Report an issue](https://github.com/Bedmah/MatterFlow/issues)

[Jira](Windows/JIRA.md) · [Active Directory](Windows/AD.md) · [Network access and data storage](Windows/SECURITY-AD-JIRA.md)

[Capabilities and limits](Windows/COMPATIBILITY_MATRIX.md) · [Deployment](Windows/DEPLOYMENT.md) · [Privacy](Windows/PRIVACY.md) · [Security](../SECURITY.md) · [Build](Windows/BUILD.md) · [Performance testing](Windows/PERFORMANCE.md) · [Notices](Windows/THIRD_PARTY_NOTICES.md)

## Contact the developer

For questions, bug reports and suggestions, contact [@bebmah](https://t.me/bebmah) on Telegram.
