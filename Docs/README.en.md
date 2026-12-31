<div align="center">

<img src="../Assets/Logo/mark.svg" width="72" height="72" alt="">

<h1>MatterFlow</h1>
<p><strong>Independent Mattermost client for Windows, macOS, Android and Linux</strong><br>
Chat, follow threads and organize your conversations in folders. Windows and macOS also support eXpress.</p>

<p>
<a href="https://github.com/Bedmah/MatterFlow/releases/download/v0.2.7/MatterFlow-0.2.7-Setup-x64.exe"><img src="https://raw.githubusercontent.com/Bedmah/MatterFlow/v0.2.7/Assets/Badges/download-en.svg" width="270" alt="Download for Windows · 0.2.7 Beta · x64 · EXE"></a>
<a href="https://github.com/Bedmah/MatterFlow/releases/download/android-v0.0.6/MatterFlow-0.0.6.apk"><img src="https://raw.githubusercontent.com/Bedmah/MatterFlow/android-v0.0.6/Assets/Badges/download-en-android.svg" width="270" alt="Download for Android · 0.0.6 Beta · Android 9+ · APK"></a>
<a href="https://github.com/Bedmah/MatterFlow/releases/download/macos-v0.0.6/MatterFlow-0.0.6-universal.zip"><img src="https://raw.githubusercontent.com/Bedmah/MatterFlow/macos-v0.0.6/Assets/Badges/download-en-macos.svg" width="270" alt="Download for macOS · 0.0.6 Beta · Intel + Apple Silicon · ZIP"></a>
<br>
<a href="#macos-12"><img src="../Assets/Badges/icon-macos.svg" width="22" height="22" align="absmiddle" alt="Installation on macOS"></a>&nbsp;<strong>macOS</strong> · The ZIP includes the installer and a guide. <a href="#macos-12">Can’t open the installer?</a>
</p>

<p>
<a href="https://github.com/Bedmah/MatterFlow/releases/download/linux-v0.0.6/matterflow_0.0.6_amd64.deb"><img src="https://raw.githubusercontent.com/Bedmah/MatterFlow/linux-v0.0.6/Assets/Badges/download-en-linux-deb.svg" width="270" alt="Download DEB · Linux 0.0.6 Beta · x86-64"></a>
<a href="https://github.com/Bedmah/MatterFlow/releases/download/linux-v0.0.6/matterflow-0.0.6-1.x86_64.rpm"><img src="https://raw.githubusercontent.com/Bedmah/MatterFlow/linux-v0.0.6/Assets/Badges/download-en-linux-rpm.svg" width="270" alt="Download RPM · Linux 0.0.6 Beta · x86-64"></a>
<br>
<a href="#linux-x86-64"><img src="https://raw.githubusercontent.com/Bedmah/MatterFlow/bef6a8f6ef3917a23b928c8198b44e54af45740c/Assets/Badges/icon-linux.svg" width="22" height="22" align="absmiddle" alt="Installation on Linux"></a>&nbsp;<strong>Linux</strong> · DEB tested on Ubuntu 24.04. RPM adapted for Fedora 33–35.<br>Compatibility with other distributions is not guaranteed. <a href="#linux-x86-64">Installation and updates</a>
</p>

<hr>

<p><strong>MatterFlow for Windows, macOS, Android and Linux includes the Russian Trusted Root CA certificate.</strong><br>
You can configure it on the Mattermost sign-in screen. Linux checks the system trust store first. No system-wide installation is needed.</p>
<p><sub>For corporate devices, choose the version approved by your organization.</sub></p>

<p><a href="#windows-027-beta">Windows</a> · <a href="#android-006-beta">Android</a> · <a href="#macos-006-beta">macOS</a> · <a href="#linux-006-beta">Linux</a> · <a href="#installation">Installation</a> · <a href="../CHANGELOG.md">Changelog (RU)</a> · <a href="../README.md" lang="ru">Русский</a></p>
<p><a href="../LICENSE"><img alt="MIT license" src="https://img.shields.io/badge/License-MIT-187a68"></a>
<a href="https://github.com/Bedmah/MatterFlow/releases"><img alt="Package downloads for Windows across all releases" title="Package downloads for Windows across all releases" src="https://raw.githubusercontent.com/Bedmah/MatterFlow/download-badges/windows.svg"></a>
<a href="https://github.com/Bedmah/MatterFlow/releases"><img alt="Package downloads for Android across all releases" title="Package downloads for Android across all releases" src="https://raw.githubusercontent.com/Bedmah/MatterFlow/download-badges/android.svg"></a>
<a href="https://github.com/Bedmah/MatterFlow/releases"><img alt="Package downloads for macOS across all releases" title="Package downloads for macOS across all releases" src="https://raw.githubusercontent.com/Bedmah/MatterFlow/download-badges/macos.svg"></a>
<a href="https://github.com/Bedmah/MatterFlow/releases"><img alt="Package downloads for Linux across all releases" title="Package downloads for Linux across all releases" src="https://raw.githubusercontent.com/Bedmah/MatterFlow/download-badges/linux.svg"></a></p>
</div>

## Windows 0.2.7 Beta

![MatterFlow in dark mode with folders, chat list and a sample channel](Screenshots/Windows/chat.png)

<p align="center"><a href="Screenshots/Windows/light.png">Light theme</a> · <a href="Screenshots/Windows/thread.png">Open thread</a> · <a href="Screenshots/Windows/settings-en.png">English settings</a></p>

MatterFlow is an independent alternative to Mattermost Desktop. The native Mattermost client uses Rust and egui. For eXpress, MatterFlow hosts the official web client in Microsoft WebView2. You can use Mattermost without installing WebView2.

| Task | How to do it |
| --- | --- |
| Keep a second chat open | Drag a chat into the conversation area. Use the divider to resize the panes or × to close the second chat. |
| Separate workspaces | Open each account in its own tab. Move a chat or thread into a separate window. |
| Catch up | Open the unread folder or right-click a chat to mark it as read. |
| Organize chats | Select chats with Ctrl or Shift and drag them into folders. Mattermost categories sync across clients. Smart folders stay on this device. |
| Find context | Click a quote to jump to the original message. Show replies inline in direct messages if you prefer. |
| Share a screenshot | Paste with Ctrl+V and click the thumbnail. Cropping, highlighting and arrows apply to a copy. |
| Reply later | Set a reminder from a message menu. If your server supports scheduled posts, right-click the send button. |

The table describes Mattermost. [eXpress features](Windows/EXPRESS.md) depend on the web client and your organization's settings.

## Android 0.0.6 Beta

Read a chat on your computer? Once MatterFlow syncs with Mattermost, your phone clears the notification and updates the unread count. Thread replies are tracked separately. After a connection loss, the app checks for missed messages.

<p align="center"><img src="Screenshots/Android/chats-005.png" width="30%" alt="Chat list and unread counts"> <img src="Screenshots/Android/preview-005.png" width="30%" alt="Chat preview without marking messages as read"> <img src="Screenshots/Android/second-chat-005.png" width="30%" alt="Quick access to a second chat"></p>

**Updating from 0.0.5?** Open Settings → Updates or [download the APK](https://github.com/Bedmah/MatterFlow/releases/download/android-v0.0.6/MatterFlow-0.0.6.apk) and install it over the existing app.

## macOS 0.0.6 Beta

When you read a message on your phone or another computer, your Mac checks with Mattermost, updates the unread count and clears the notification. Opening a channel keeps unread replies in separate threads.

After a disconnect, MatterFlow checks for missed messages, including direct messages for accounts without a team. Notification diagnostics show when the last sync succeeded.

**On 0.0.4 or 0.0.5**, choose **Check for updates** in MatterFlow. For a first install or an earlier version, [download the installer ZIP](https://github.com/Bedmah/MatterFlow/releases/download/macos-v0.0.6/MatterFlow-0.0.6-universal.zip).

One installer supports Intel and Apple Silicon. Active Directory sync is in development.

![MatterFlow for macOS](Screenshots/macOS/chat.png)

## Linux 0.0.6 Beta

Read a message on your phone? Once Linux syncs, it clears the unread count and notification for that message. On supported desktops, you can open the chat or mark it as read directly from the notification.

Open two chats side by side or hold a chat avatar to preview messages without marking them as read. Folders, threads, search, notifications and clipboard images are supported. After a restart, the app reminds you to reselect files attached to a draft.

Choose the [DEB](https://github.com/Bedmah/MatterFlow/releases/download/linux-v0.0.6/matterflow_0.0.6_amd64.deb) or the [RPM](https://github.com/Bedmah/MatterFlow/releases/download/linux-v0.0.6/matterflow-0.0.6-1.x86_64.rpm). Both x86-64 builds support X11 and Wayland. [Install and update](#linux-x86-64) from the terminal. Run MatterFlow as your regular user.

![MatterFlow for Linux](Screenshots/Linux/chat.png)

## Installation

| Platform | Release | Source | Verification |
| --- | --- | --- | --- |
| Windows x64 | [0.2.7 Beta](https://github.com/Bedmah/MatterFlow/releases/tag/v0.2.7) | [Rust](../Windows/) | [SHA-256](https://github.com/Bedmah/MatterFlow/releases/download/v0.2.7/SHA256SUMS.txt) · [SBOM](https://github.com/Bedmah/MatterFlow/releases/download/v0.2.7/SBOM.json) |
| Android 9+ | [0.0.6 Beta](https://github.com/Bedmah/MatterFlow/releases/tag/android-v0.0.6) | [Kotlin](../Android/) | [SHA-256](https://github.com/Bedmah/MatterFlow/releases/download/android-v0.0.6/SHA256SUMS.txt) · [SBOM](https://github.com/Bedmah/MatterFlow/releases/download/android-v0.0.6/SBOM.json) |
| macOS 12+ | [0.0.6 Beta](https://github.com/Bedmah/MatterFlow/releases/tag/macos-v0.0.6) | [Rust](../macOS/) | [SHA-256](https://github.com/Bedmah/MatterFlow/releases/download/macos-v0.0.6/SHA256SUMS.txt) |
| Linux x86-64 | [0.0.6 Beta](https://github.com/Bedmah/MatterFlow/releases/tag/linux-v0.0.6) | [Rust](../Linux/) | [SHA-256](https://github.com/Bedmah/MatterFlow/releases/download/linux-v0.0.6/SHA256SUMS.txt) · [SBOM](https://github.com/Bedmah/MatterFlow/releases/download/linux-v0.0.6/SBOM.json) |

### Windows x64

1. Choose a Windows version above and run the installer under your Windows account. No administrator privileges are required.
2. Open MatterFlow from the Start menu, choose a service, enter your server address and sign in.
3. Complete or skip quick setup. Reopen it from Convenience or add another account under Accounts and connections.

On 0.2.2–0.2.6, select **Update** in the top-right [update menu](Windows/UPDATING.md). On 0.2.1 or earlier, exit from the system tray and run the installer manually.

**Upgrading from 0.2.3–0.2.6** keeps your notification rules. If you skipped 0.2.3, review your notifications and sounds. Local alert rules reset once across all accounts. Privacy and Mattermost mute settings are preserved.

The updater verifies the signed manifest and the SHA-256 digest. The application and installer have no Authenticode signature. For manual installs, check the SHA-256 digest using the table above.

### Android 9+

[Download the signed APK](https://github.com/Bedmah/MatterFlow/releases/download/android-v0.0.6/MatterFlow-0.0.6.apk) and open it on your phone. Background notifications are optional. [Android guide and source](../Android/) · [Release notes](https://github.com/Bedmah/MatterFlow/releases/tag/android-v0.0.6)

### macOS 12+

[Download ZIP with instructions](https://github.com/Bedmah/MatterFlow/releases/download/macos-v0.0.6/MatterFlow-0.0.6-universal.zip) · [ZIP checksum](https://github.com/Bedmah/MatterFlow/releases/download/macos-v0.0.6/MatterFlow-0.0.6-universal.zip.sha256) · [PKG only](https://github.com/Bedmah/MatterFlow/releases/download/macos-v0.0.6/MatterFlow-0.0.6-universal.pkg)

1. Unzip the download and open **Как установить.txt** (in Russian). Verify the installer against the [published SHA-256](https://github.com/Bedmah/MatterFlow/releases/download/macos-v0.0.6/SHA256SUMS.txt). Quit MatterFlow with ⌘Q.
2. Open the PKG and follow the installer. Administrator approval may be required. Launch MatterFlow from Applications.

**If macOS cannot verify the developer**, this beta lacks Developer ID signing and Apple notarization. Only proceed if you trust the source and the checksum matches. Dismiss the warning, then open **Apple menu → System Settings → Privacy & Security**. Under Security, locate MatterFlow, click **Open Anyway** and confirm. On macOS 12, use System Preferences → Security & Privacy → General.

Stop if the file is damaged or macOS reports malware. For managed devices, contact your administrator. [Apple’s guidance](https://support.apple.com/en-us/102445)

### Linux x86-64

Quit MatterFlow, including the tray icon. In the folder containing the downloaded package, run the command for your distribution.

**Ubuntu 24.04**

```bash
sudo apt install ./matterflow_0.0.6_amd64.deb
```

**Fedora 33–35**

```bash
sudo dnf install ./matterflow-0.0.6-1.x86_64.rpm
```

For updates, download the new package and change the filename in the command. If you already have a test build of 0.0.6, use `sudo apt install --reinstall` or `sudo dnf reinstall` with the package path. Launch MatterFlow from the applications menu or run `matterflow`.

These beta packages are unsigned. Check the SHA-256 sums in the table above. Fedora 33–35 require an archive mirror with updates. Fedora 33 needs Mesa 20.3.5 or later.

## What’s new in 0.2.7 Beta

- **Read status across devices.** After reconnecting, MatterFlow checks chat and thread read status with the server, including conversations you manually marked as unread.
- **Chat loading.** On slow connections, the main and pinned chats wait for the relevant messages to load before marking them as read.
- **Drafts and files.** Late server responses no longer clear a new quote or attachments. In narrow windows, scroll through files with the mouse wheel and see errors directly on the file cards.
- **Threads and meetings.** Search results reflect changes to messages and participant names. Look for the Kontur Talk icon to start a meeting.
- **Jira.** Fixed lost links to users after partial server responses and duplicate comments.

<p align="center"><img src="Screenshots/Windows/meeting-027.png" width="900" alt="Kontur Talk meetings in a channel and a thread side by side"></p>

[Kontur Talk guide (RU)](Windows/KTALK.md) · [Quick setup guide (RU)](Windows/QUICK_SETUP.md) · [Notification settings](Screenshots/Windows/notifications.png) · [Threads](Screenshots/Windows/discussions.png) · [Badge rules in Russian](Windows/NOTIFICATIONS.md)

## More Windows features

- **Graphite.** Try the theme with seven accent colors. Switching themes keeps your chat wallpaper.
- **Video.** Select a thumbnail to start watching supported videos while they download.
- **System messages.** Open the chat’s three-dot menu to choose which events to show. Select a membership event to view the participant’s profile when available.
- **Direct messages.** Hover over the check marks next to the time of your last outgoing message to see its status.

- **Channels.** Select the member count to see channel admins and add teammates. Links in the channel description now open when you click their labels.
- **Forwarding.** Right-click a channel or group message and choose Forward. A link goes into the destination chat draft so you can add a comment before sending.
- **Chat list.** Choose the sort order in All, mark a chat as unread or hide it from Unread without changing notifications.

- **Jira Data Center.** Connect a server under Accounts and connections to see your issues, filter by several statuses and read comments. Select a Jira badge on an avatar or group conversations by issue in the Jira folder.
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

[Windows source](../Windows/) · [Linux guide](../Linux/) · [Linux build instructions](../Linux/RELEASE.md) · [Project structure](README.md) · [Report an issue](https://github.com/Bedmah/MatterFlow/issues)

[Jira](Windows/JIRA.md) · [Active Directory](Windows/AD.md) · [Network access and data storage](Windows/SECURITY-AD-JIRA.md)

[Capabilities and limits](Windows/COMPATIBILITY_MATRIX.md) · [Deployment](Windows/DEPLOYMENT.md) · [Privacy](Windows/PRIVACY.md) · [Security](../SECURITY.md) · [Build](Windows/BUILD.md) · [Performance testing](Windows/PERFORMANCE.md) · [Notices](Windows/THIRD_PARTY_NOTICES.md)

## Contact the developer

For questions, bug reports and suggestions, contact [@bebmah](https://t.me/bebmah) on Telegram.
