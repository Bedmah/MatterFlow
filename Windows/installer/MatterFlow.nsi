Unicode true
!include "MUI2.nsh"
!include "nsDialogs.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"
!include "x64.nsh"
!include "WordFunc.nsh"
!define ARP "Software\Microsoft\Windows\CurrentVersion\Uninstall\MatterFlow"
!define RUN "Software\Microsoft\Windows\CurrentVersion\Run"
Name "MatterFlow ${VERSION}"
OutFile "${OUTPUT}"
RequestExecutionLevel user
SetCompressor /SOLID zlib
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "MatterFlow"
VIAddVersionKey "FileDescription" "MatterFlow Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "MIT"
Var menu
Var desk
Var auto
Var cMenu
Var cDesk
Var cAuto
Var protocol
Var cProtocol
Var inApp
Var trialOK
Var priorVersion
Var failedFile
!define PROG "Software\Classes\MatterFlow.Mattermost"
!define SCHEME "Software\Classes\mattermost"
!define CAP "Software\MatterFlow\Capabilities"
!define REGISTER "Software\RegisteredApplications"
!define URI_CMD "shell\open\command"
; Even an existing key without a command or owner may belong to another application.
!macro RequireFreeOrOwned key
 System::Call 'advapi32::RegOpenKeyExW(p 0x80000001, w "${key}", i 0, i 0x20119, *p .r8)i.r7'
 ${If} $7 == 0
   System::Call 'advapi32::RegCloseKey(p r8)'
   ReadRegStr $7 HKCU "${key}" "MatterFlowOwner"
   ${If} $7 != "$INSTDIR\MatterFlow.exe"
     Goto keepProtocol
   ${EndIf}
 ${ElseIf} $7 != 2
   Goto keepProtocol
 ${EndIf}
!macroend
!macro AddProtocol key
 WriteRegStr HKCU "${key}" "" "URL:MatterFlow"
 WriteRegStr HKCU "${key}\Application" "ApplicationName" "MatterFlow"
 WriteRegStr HKCU "${key}" "URL Protocol" ""
 WriteRegStr HKCU "${key}" "MatterFlowOwner" "$INSTDIR\MatterFlow.exe"
 WriteRegStr HKCU "${key}\DefaultIcon" "" '"$INSTDIR\MatterFlow.exe",0'
 WriteRegStr HKCU "${key}\${URI_CMD}" "" '"$INSTDIR\MatterFlow.exe" --open-uri "%1"'
!macroend
!macro RemoveProtocol key
 ReadRegStr $0 HKCU "${key}" "MatterFlowOwner"
 ReadRegStr $1 HKCU "${key}\${URI_CMD}" ""
 ${If} $0 == "$INSTDIR\MatterFlow.exe"
 ${AndIf} $1 == '"$INSTDIR\MatterFlow.exe" --open-uri "%1"'
   DeleteRegKey HKCU "${key}"
 ${EndIf}
!macroend
!macro DropProtocols
 !insertmacro RemoveProtocol "${SCHEME}"
 !insertmacro RemoveProtocol "${PROG}"
 ReadRegStr $0 HKCU "${CAP}" "MatterFlowOwner"
 ${If} $0 == "$INSTDIR\MatterFlow.exe"
   ReadRegStr $0 HKCU "${REGISTER}" "MatterFlow"
   ${If} $0 == "${CAP}"
     DeleteRegValue HKCU "${REGISTER}" "MatterFlow"
   ${EndIf}
   DeleteRegKey HKCU "${CAP}"
 ${EndIf}
 ClearErrors
!macroend
Page custom OptionsPage OptionsLeave
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\MatterFlow.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Запустить и настроить MatterFlow"
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "Russian"
!insertmacro MUI_LANGUAGE "English"

!macro StopWith code txt
 MessageBox MB_OK|MB_ICONSTOP "${txt}" /SD IDOK
 SetErrorLevel ${code}
 Quit
!macroend

; Validate the absolute path without requiring the installation to exist.
; Check every existing component. Missing directories are allowed only before
; creation, never during extraction or uninstall.
!macro CheckPath prefix mustExist
 StrCpy $2 "$INSTDIR"
 System::Call 'kernel32::GetFullPathNameW(w r2, i ${NSIS_MAX_STRLEN}, w .r3, p 0) i .r4'
 StrCpy $5 "$PROFILE\"
 StrLen $6 $5
 StrCpy $7 $3 $6
 ${If} $4 == 0
 ${OrIf} $4 >= ${NSIS_MAX_STRLEN}
 ${OrIf} $3 != $2
 ${OrIf} "$PROFILE" == ""
 ${OrIf} "$LOCALAPPDATA" == ""
 ${OrIf} $7 != $5
 ${OrIf} $3 == "$LOCALAPPDATA"
  !insertmacro StopWith 87 "Проверьте каталог установки в профиле пользователя."
 ${EndIf}
 ${Do}
  System::Call 'kernel32::GetFileAttributesW(w r2) i .r6 ?e'
  Pop $7
  ${If} $6 == -1
   ; ERROR_FILE_NOT_FOUND or ERROR_PATH_NOT_FOUND on a fresh install.
   ${If} $7 != 2
   ${AndIf} $7 != 3
    !insertmacro StopWith 1603 "Нет доступа к каталогу установки. Проверьте права на папку."
   ${EndIf}
   !if ${mustExist} == 1
    !insertmacro StopWith 1603 "Не удалось открыть каталог установки."
   !endif
  ${Else}
   ; Require FILE_ATTRIBUTE_DIRECTORY and reject FILE_ATTRIBUTE_REPARSE_POINT.
   IntOp $6 $6 & 0x410
   ${If} $6 != 16
    !insertmacro StopWith 1603 "Путь занят файлом или перенаправлен. Установка отменена."
   ${EndIf}
  ${EndIf}
  ${${prefix}GetParent} "$2" $3
  ${If} $3 == ""
  ${OrIf} $3 == $2
   !insertmacro StopWith 87 "Не удалось проверить родительский каталог."
  ${EndIf}
  StrCpy $2 $3
 ${LoopUntil} $2 == "$PROFILE"
!macroend

; Serialize the file transaction. The handle is released on process exit.
!macro SetupLock
 System::Call 'kernel32::CreateMutexW(p 0, i 0, w "Local\MatterFlow.PerUser.Setup.v1")p.r0 ?e'
 Pop $1
 ${If} $0 == 0
 ${OrIf} $1 == 183
   !insertmacro StopWith 1618 "Установка или удаление MatterFlow уже выполняется. Дождитесь окончания и повторите попытку."
 ${EndIf}
!macroend

; Match the per-user rendezvous written by protocol.rs. Never stop a process
; by its name, or send an exit request to another installation.
!macro CloseClient prefix
Function ${prefix}CloseInstalled
 closeAgain:
 ClearErrors
 System::Call 'kernel32::CreateFileW(w "$LOCALAPPDATA\MatterFlow\instance.lock", i 0x80000000, i 7, p 0, i 3, i 0x200000, p 0)p.r0'
 StrCmp $0 -1 doneClose
 System::Call '*(&m96 "")p.r1'
 System::Call 'kernel32::ReadFile(p r0, p r1, i 95, *i .r2, p 0)i.r3'
 System::Call 'kernel32::CloseHandle(p r0)'
 System::Call '*$1(&m96 .r0)'
 System::Free $1
 StrCmp $3 0 doneClose
 ${If} $2 < 36
 ${OrIf} $2 >= 95
    Goto doneClose
 ${EndIf}
 ${${prefix}WordFind} "$0" " " "+1" $1
 ${${prefix}WordFind} "$0" " " "+2" $2
 ${${prefix}WordFind} "$0" " " "+3" $4
 StrCpy $4 $4 32
 StrLen $0 $4
 StrCmp $0 32 0 doneClose
 System::Call 'user32::GetWindowThreadProcessId(p r1, *i .r0)i.r3'
 StrCmp $3 0 doneClose
 StrCmp $0 $2 0 doneClose
 ; SYNCHRONIZE | PROCESS_QUERY_LIMITED_INFORMATION. No terminate access.
 System::Call 'kernel32::OpenProcess(i 0x101000, i 0, i r2)p.r3'
 StrCmp $3 0 doneClose
 StrCpy $5 ${NSIS_MAX_STRLEN}
 System::Call 'kernel32::QueryFullProcessImageNameW(p r3, i 0, w .r6, *i r5)i.r0'
 StrCmp $0 0 releaseProcess
 StrCmp $6 "$INSTDIR\MatterFlow.exe" matchedClient
 StrCmp $6 "$INSTDIR\MatterFlow.exe.old" 0 releaseProcess
 matchedClient:
 System::Call 'user32::GetWindowThreadProcessId(p r1, *i .r0)i'
 StrCmp $0 $2 0 releaseProcess
 DetailPrint "Завершение работы MatterFlow…"
 System::Call '*(&m33 r4)p.r5'
 System::Call '*(p 0x4d465831,i 32,p r5)p.r6'
 System::Call 'user32::SendMessageTimeoutW(p r1,i 0x4a,p 0,p r6,i 0x23,i 2500,*p .r7)p.r0'
 System::Free $6
 System::Free $5
 ${If} $0 != 0
 ${AndIf} $7 != 1
   ; Older clients have no setup command. Ask their main window to close.
   System::Call 'user32::GetWindowThreadProcessId(p r1, *i .r0)i'
   ${If} $0 == $2
     System::Call 'user32::PostMessageW(p r1,i 0x10,p 0,p 0)'
   ${EndIf}
 ${EndIf}
 System::Call 'kernel32::WaitForSingleObject(p r3, i 7000)i.r0'
 StrCmp $0 0 releaseProcess
 System::Call 'kernel32::CloseHandle(p r3)'
 MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "MatterFlow ещё работает. Если предыдущая версия свернулась в трей, выберите «Выйти» в меню значка MatterFlow. Затем нажмите «Повторить»." /SD IDCANCEL IDRETRY closeAgain
 SetErrorLevel 1603
 Quit
 releaseProcess:
 System::Call 'kernel32::CloseHandle(p r3)'
 doneClose:
 ClearErrors
FunctionEnd
!macroend
!insertmacro CloseClient ""
!insertmacro CloseClient "un."

; A silent in-app update is a transaction. Keep the four old files until the
; new client has drawn the UI and is still alive after the startup grace period.
Function TrialLaunch
 StrCpy $trialOK 0
 System::Call 'kernel32::GetCurrentProcessId()i.r7'
 System::Call 'kernel32::CreateEventW(p 0,i 1,i 0,w "Local\MatterFlow.Update.$7")p.r0 ?e'
 Pop $9
 ${If} $0 == 0
    Return
 ${EndIf}
 ${If} $9 == 183
    System::Call 'kernel32::CloseHandle(p r0)'
    Return
 ${EndIf}
 ; The NSIS stub and its STARTUPINFO / PROCESS_INFORMATION structures are x86.
 System::Alloc 68
 Pop $1
 System::Call '*$1(i 68)'
 System::Alloc 16
 Pop $2
 StrCpy $8 '"$INSTDIR\MatterFlow.exe" --updated $7'
 System::Call 'kernel32::CreateProcessW(w "$INSTDIR\MatterFlow.exe", w r8, p 0, p 0, i 0, i 0, p 0, w "$INSTDIR", p r1, p r2)i.r3'
 ${If} $3 != 0
   System::Call '*$2(p .r4,p .r5)'
   System::Call 'kernel32::CloseHandle(p r5)'
   System::Call '*(p r4,p r0)p.r6'
   System::Call 'kernel32::WaitForMultipleObjects(i 2,p r6,i 0,i 45000)i.r3'
   System::Free $6
   ${If} $3 == 1
     System::Call 'kernel32::WaitForSingleObject(p r4,i 1500)i.r3'
     ${If} $3 == 258
       StrCpy $trialOK 1
     ${EndIf}
   ${ElseIf} $3 != 0
     ; Only the child created above. Never terminate an existing user process.
     System::Call 'kernel32::TerminateProcess(p r4,i 1603)'
     System::Call 'kernel32::WaitForSingleObject(p r4,i 5000)'
   ${EndIf}
   System::Call 'kernel32::CloseHandle(p r4)'
 ${EndIf}
 System::Free $1
 System::Free $2
 System::Call 'kernel32::CloseHandle(p r0)'
FunctionEnd
!macro SaveSetting name
 ${If} ${FileExists} "$LOCALAPPDATA\MatterFlow\${name}"
    System::Call 'kernel32::GetFileAttributesW(w "$LOCALAPPDATA\MatterFlow\${name}")i.r0'
    IntOp $0 $0 & 0x410
    ${If} $0 != 0
      Goto failed
    ${EndIf}
    System::Call 'kernel32::CopyFileW(w "$LOCALAPPDATA\MatterFlow\${name}",w "$PLUGINSDIR\${name}",i 1)i.r0'
    ${If} $0 == 0
      Goto failed
    ${EndIf}
 ${EndIf}
!macroend
!macro RestoreSetting name
 ${If} ${FileExists} "$PLUGINSDIR\${name}"
   System::Call 'kernel32::MoveFileExW(w "$PLUGINSDIR\${name}",w "$LOCALAPPDATA\MatterFlow\${name}",i 3)i.r0'
   ${If} $0 == 0
     StrCpy $failedFile "восстановление настроек"
   ${EndIf}
 ${EndIf}
!macroend
Function .onInit
 SetShellVarContext current
 SetRegView 64
 ${IfNot} ${RunningX64}
   !insertmacro StopWith 1633 "Требуется Windows x64"
 ${EndIf}
 ${If} ${FileExists} "$PROGRAMFILES64\MatterFlow\MatterFlow.exe"
   !insertmacro StopWith 1638 "Обнаружена системная копия MatterFlow. Обратитесь к администратору организации."
 ${EndIf}
 ReadRegStr $priorVersion HKCU "${ARP}" "DisplayVersion"
 ReadRegStr $INSTDIR HKCU "${ARP}" "InstallLocation"
 ${If} $INSTDIR == ""
   StrCpy $INSTDIR "$LOCALAPPDATA\Programs\MatterFlow"
 ${EndIf}
 !insertmacro CheckPath "" 0
 ${If} $INSTDIR != "$LOCALAPPDATA\Programs\MatterFlow"
 ${AndIfNot} ${FileExists} "$INSTDIR\Uninstall-MatterFlow.exe"
   !insertmacro StopWith 87 "Не удалось подтвердить предыдущую установку."
 ${EndIf}
 StrCpy $inApp ""
 StrCpy $trialOK 0
 ${GetParameters} $0
 ClearErrors
 ${GetOptions} $0 "/InApp=" $inApp
 ${IfNot} ${Errors}
    ${IfNot} ${Silent}
       !insertmacro StopWith 87 "Требуется тихий режим обновления."
    ${EndIf}
    ${VersionCompare} "$priorVersion" "${VERSION}" $2
    ${If} $inApp == ""
    ${OrIf} $inApp != $priorVersion
    ${OrIf} $2 != 2
    ${OrIfNot} ${FileExists} "$INSTDIR\MatterFlow.exe"
       !insertmacro StopWith 1638 "Требуется ручная установка."
    ${EndIf}
    ReadRegDWORD $1 HKLM "Software\Policies\MatterFlow" "AllowUpdates"
    ${If} $1 == "0"
       !insertmacro StopWith 1625 "Обновление запрещено."
    ${EndIf}
    ReadRegDWORD $1 HKLM "Software\Policies\MatterFlow" "AllowInAppUpdates"
    ${If} $1 == "0"
       !insertmacro StopWith 1625 "Встроенное обновление запрещено."
    ${EndIf}
    ReadRegDWORD $2 HKLM "Software\Policies\MatterFlow" "Managed"
    ${If} $2 == 1
    ${AndIf} $1 != 1
       !insertmacro StopWith 1625 "Обновления предоставляет организация."
    ${EndIf}
 ${Else}
    StrCpy $inApp ""
 ${EndIf}
 ClearErrors
 StrCpy $menu 1
 StrCpy $desk 0
 StrCpy $auto 0
 ; Old builds persisted only registration. An absent preference migrates to on.
 StrCpy $protocol 1
 ReadRegStr $1 HKCU "${ARP}" "MattermostLinks"
 ${If} $1 == "0"
   StrCpy $protocol 0
 ${EndIf}
 ${GetParameters} $0
 ClearErrors
 ${GetOptions} $0 "/MattermostLinks" $1
 IfErrors +2
 StrCpy $protocol 1
 ClearErrors
 ${GetOptions} $0 "/NoMattermostLinks" $1
 IfErrors +2
 StrCpy $protocol 0
 ClearErrors
 ${GetOptions} $0 "/NoMenu" $1
 IfErrors +2
 StrCpy $menu 0
 ClearErrors
 ${GetOptions} $0 "/Desktop" $1
 IfErrors +2
 StrCpy $desk 1
 ClearErrors
 ${GetOptions} $0 "/AutoStart" $1
 IfErrors +2
 StrCpy $auto 1
 ClearErrors
FunctionEnd

Function OptionsPage
 !insertmacro MUI_HEADER_TEXT "Установка MatterFlow" "Только для текущего пользователя"
 nsDialogs::Create 1018
 Pop $0
 ${NSD_CreateLabel} 0 0 100% 32u "Каталог установки$\r$\n$INSTDIR"
 Pop $0
 ${NSD_CreateCheckbox} 0 40u 100% 12u "Ярлык в меню Пуск"
 Pop $cMenu
 ${NSD_SetState} $cMenu $menu
 ${NSD_CreateCheckbox} 0 56u 100% 12u "Ярлык на рабочем столе"
 Pop $cDesk
 ${NSD_SetState} $cDesk $desk
 ${NSD_CreateCheckbox} 0 72u 100% 12u "Включить автозапуск при входе в Windows"
 Pop $cAuto
 ${NSD_SetState} $cAuto $auto
 ${NSD_CreateCheckbox} 0 88u 100% 12u "Открывать ссылки mattermost:// в MatterFlow"
 Pop $cProtocol
 ${NSD_SetState} $cProtocol $protocol
 ${NSD_CreateLabel} 0 103u 100% 21u "Ссылки HTTPS сначала открывает браузер. На странице Mattermost выберите открытие в приложении, если доступно."
 Pop $0
 ${NSD_CreateLabel} 0 124u 100% 12u "Перед обновлением MatterFlow закроется автоматически."
 Pop $0
 nsDialogs::Show
FunctionEnd
Function OptionsLeave
 ${NSD_GetState} $cMenu $menu
 ${NSD_GetState} $cDesk $desk
 ${NSD_GetState} $cAuto $auto
 ${NSD_GetState} $cProtocol $protocol
FunctionEnd

; Only operate on the fixed set of program files. Treat missing as normal,
; but never follow a link, or remove a directory in a reserved file slot.
!macro CheckSlot file
 System::Call 'kernel32::GetFileAttributesW(w "$INSTDIR\${file}")i.r0 ?e'
 Pop $1
 ${If} $0 == -1
   ${If} $1 != 2
     !insertmacro StopWith 1603 "Не удалось проверить файл ${file}. Код Windows $1. Проверьте доступ к папке установки."
   ${EndIf}
 ${Else}
   IntOp $0 $0 & 0x410
   ${If} $0 != 0
     !insertmacro StopWith 1603 "Вместо файла ${file} обнаружен каталог или ссылка. Установка остановлена."
   ${EndIf}
 ${EndIf}
!macroend

!macro CheckSlots file staged
 !insertmacro CheckSlot "${file}"
 !insertmacro CheckSlot "${file}.old"
 !insertmacro CheckSlot "${staged}.new"
!macroend
!macro CheckProgramFiles
 !insertmacro CheckSlots MatterFlow.exe MatterFlow
 !insertmacro CheckSlots LICENSE LICENSE
 !insertmacro CheckSlots THIRD_PARTY_NOTICES.txt NOTICES
 !insertmacro CheckSlots Uninstall-MatterFlow.exe uninstall
!macroend

; Win32 keeps images mapped briefly during shutdown. Retry with a bound,
; then offer retry/cancel without hard-killing the client or any lock owner.
!macro RemoveUnused file
 ${Do}
   StrCpy $2 16
   ${Do}
     System::Call 'kernel32::DeleteFileW(w "$INSTDIR\${file}")i.r0 ?e'
     Pop $1
     ${If} $0 != 0
     ${OrIf} $1 == 2
       ${Break}
     ${EndIf}
     Sleep 125
     IntOp $2 $2 - 1
   ${LoopUntil} $2 == 0
   ${If} $2 != 0
     ${Break}
   ${EndIf}
   MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Не удалось удалить служебный файл ${file}. Код Windows $1. Проверьте, не занят ли файл другой программой, и повторите попытку." /SD IDCANCEL IDRETRY +3
   SetErrorLevel 1603
   Quit
 ${Loop}
!macroend
!macro RemoveStaging
 !insertmacro RemoveUnused MatterFlow.new
 !insertmacro RemoveUnused LICENSE.new
 !insertmacro RemoveUnused NOTICES.new
 !insertmacro RemoveUnused uninstall.new
!macroend

!macro MoveSlot from to onError
 StrCpy $failedFile "${from}"
 StrCpy $2 16
 ${Do}
   System::Call 'kernel32::MoveFileExW(w "$INSTDIR\${from}",w "$INSTDIR\${to}",i 0)i.r0 ?e'
   Pop $1
   ${If} $0 != 0
     ${Break}
   ${EndIf}
   Sleep 125
   IntOp $2 $2 - 1
 ${LoopUntil} $2 == 0
 ${If} $0 == 0
   StrCpy $failedFile "${from} (код Windows $1)"
   Goto ${onError}
 ${EndIf}
!macroend

; At this point no current transaction has started. If the primary is
; missing its .old is the only recoverable copy. Never discard it.
!macro PrepareSlot file
 ${If} ${FileExists} "$INSTDIR\${file}.old"
   ${If} ${FileExists} "$INSTDIR\${file}"
     !insertmacro RemoveUnused "${file}.old"
   ${Else}
     !insertmacro MoveSlot "${file}.old" "${file}" failed
   ${EndIf}
 ${EndIf}
!macroend

!macro Backup file
 ${If} ${FileExists} "$INSTDIR\${file}"
   !insertmacro MoveSlot "${file}" "${file}.old" failed
 ${EndIf}
!macroend
!macro Recover file
 ${If} ${FileExists} "$INSTDIR\${file}.old"
   ${IfNot} ${FileExists} "$INSTDIR\${file}"
     Rename "$INSTDIR\${file}.old" "$INSTDIR\${file}"
   ${EndIf}
 ${EndIf}
!macroend

!macro WaitForClient prefix
 ${If} ${FileExists} "$INSTDIR\MatterFlow.exe"
 ${OrIf} ${FileExists} "$INSTDIR\MatterFlow.exe.old"
   ${Do}
     Call ${prefix}CloseInstalled
     ${IfNot} ${FileExists} "$INSTDIR\MatterFlow.exe"
       ${Break}
     ${EndIf}
     StrCpy $2 16
     ${Do}
       ; An exclusive read alone may succeed on a running image. Request
       ; write access with OPEN_EXISTING, without writing or truncating.
       System::Call 'kernel32::CreateFileW(w "$INSTDIR\MatterFlow.exe",i 0x40000000,i 0,p 0,i 3,i 0x200000,p 0)p.r0 ?e'
       Pop $1
       ${If} $0 != -1
         System::Call 'kernel32::CloseHandle(p r0)'
         ${Break}
       ${EndIf}
       Sleep 125
       IntOp $2 $2 - 1
     ${LoopUntil} $2 == 0
     ${If} $2 != 0
       ${Break}
     ${EndIf}
     MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Не удаётся заменить MatterFlow.exe. Код Windows $1. Проверьте доступ к файлу или дождитесь его освобождения." /SD IDCANCEL IDRETRY +3
     SetErrorLevel 1603
     Quit
   ${Loop}
 ${EndIf}
 ClearErrors
!macroend

Section
 !insertmacro SetupLock
 SetRegView 64
 SetShellVarContext current
 ; Revalidate after the options page and create missing parents on demand.
 !insertmacro CheckPath "" 0
 ClearErrors
 CreateDirectory "$INSTDIR"
 ${If} ${Errors}
  !insertmacro StopWith 1603 "Не удалось создать каталог MatterFlow. Проверьте доступ к папке."
 ${EndIf}
 !insertmacro CheckPath "" 1
 ClearErrors
 SetOutPath "$INSTDIR"
 ${If} ${Errors}
  !insertmacro StopWith 1603 "Не удалось открыть каталог MatterFlow для установки."
 ${EndIf}
 !insertmacro CheckProgramFiles
 !insertmacro RemoveStaging
 !insertmacro WaitForClient ""
 !insertmacro CheckPath "" 1
 !insertmacro CheckProgramFiles
 ${If} $inApp != ""
    InitPluginsDir
    StrCpy $failedFile "резервная копия настроек"
    !insertmacro SaveSetting window.json
    !insertmacro SaveSetting updates.json
 ${EndIf}
 !insertmacro PrepareSlot MatterFlow.exe
 !insertmacro PrepareSlot LICENSE
 !insertmacro PrepareSlot THIRD_PARTY_NOTICES.txt
 !insertmacro PrepareSlot Uninstall-MatterFlow.exe
 ClearErrors
 StrCpy $failedFile "MatterFlow.new"
 File "/oname=MatterFlow.new" "${BINDIR}/MatterFlow.exe"
 IfErrors failed
 StrCpy $failedFile "LICENSE.new"
 File "/oname=LICENSE.new" "${BINDIR}/LICENSE"
 IfErrors failed
 StrCpy $failedFile "NOTICES.new"
 File "/oname=NOTICES.new" "${BINDIR}/THIRD_PARTY_NOTICES.txt"
 IfErrors failed
 StrCpy $failedFile "uninstall.new"
 WriteUninstaller "$INSTDIR\uninstall.new"
 IfErrors failed
 !insertmacro Backup MatterFlow.exe
 !insertmacro Backup LICENSE
 !insertmacro Backup THIRD_PARTY_NOTICES.txt
 !insertmacro Backup Uninstall-MatterFlow.exe
 !insertmacro MoveSlot MatterFlow.new MatterFlow.exe rollback
 !insertmacro MoveSlot LICENSE.new LICENSE rollback
 !insertmacro MoveSlot NOTICES.new THIRD_PARTY_NOTICES.txt rollback
 !insertmacro MoveSlot uninstall.new Uninstall-MatterFlow.exe rollback
 ClearErrors
 ${If} $inApp != ""
    StrCpy $failedFile "регистрация обновления"
    WriteRegStr HKCU "${ARP}" "DisplayVersion" "${VERSION}"
    IfErrors rollback
    StrCpy $failedFile "проверка запуска"
    Call TrialLaunch
    ${If} $trialOK != 1
      Goto rollback
    ${EndIf}
    Goto commit
 ${EndIf}
 StrCpy $failedFile "регистрация приложения и создание ярлыков"
 WriteRegStr HKCU "${ARP}" "DisplayName" "MatterFlow"
 WriteRegStr HKCU "${ARP}" "DisplayVersion" "${VERSION}"
 WriteRegStr HKCU "${ARP}" "InstallLocation" "$INSTDIR"
 WriteRegStr HKCU "${ARP}" "DisplayIcon" "$INSTDIR\MatterFlow.exe"
 WriteRegStr HKCU "${ARP}" "UninstallString" '"$INSTDIR\Uninstall-MatterFlow.exe"'
 WriteRegStr HKCU "${ARP}" "QuietUninstallString" '"$INSTDIR\Uninstall-MatterFlow.exe" /S'
 ${If} $menu == 1
   CreateShortcut "$SMPROGRAMS\MatterFlow.lnk" "$INSTDIR\MatterFlow.exe"
 ${EndIf}
 ${If} $desk == 1
   CreateShortcut "$DESKTOP\MatterFlow.lnk" "$INSTDIR\MatterFlow.exe"
 ${EndIf}
 ${If} $auto == 1
   WriteRegStr HKCU "${RUN}" "MatterFlow" '"$INSTDIR\MatterFlow.exe" --autostart'
 ${EndIf}
 IfErrors rollback
 WriteRegStr HKCU "${ARP}" "MattermostLinks" "$protocol"
 ${If} $protocol == 1
   ReadRegStr $0 HKCU "${PROG}" "MatterFlowOwner"
   ReadRegStr $1 HKCU "${PROG}\${URI_CMD}" ""
   ReadRegStr $2 HKCU "${CAP}" "MatterFlowOwner"
   ReadRegStr $3 HKCU "${REGISTER}" "MatterFlow"
   ${If} $0 != ""
   ${AndIf} $0 != "$INSTDIR\MatterFlow.exe"
     Goto keepProtocol
   ${EndIf}
   ${If} $1 != ""
   ${AndIf} $1 != '"$INSTDIR\MatterFlow.exe" --open-uri "%1"'
     Goto keepProtocol
   ${EndIf}
   ${If} $2 != ""
   ${AndIf} $2 != "$INSTDIR\MatterFlow.exe"
     Goto keepProtocol
   ${EndIf}
   ${If} $3 != ""
   ${AndIf} $3 != "${CAP}"
     Goto keepProtocol
   ${EndIf}
   !insertmacro RequireFreeOrOwned "${PROG}"
   !insertmacro RequireFreeOrOwned "${CAP}"
   !insertmacro AddProtocol "${PROG}"
   WriteRegStr HKCU "${CAP}" "ApplicationName" "MatterFlow"
   WriteRegStr HKCU "${CAP}" "ApplicationIcon" '"$INSTDIR\MatterFlow.exe",0'
   WriteRegStr HKCU "${CAP}" "ApplicationDescription" "Mattermost"
   WriteRegStr HKCU "${CAP}" "MatterFlowOwner" "$INSTDIR\MatterFlow.exe"
   WriteRegStr HKCU "${CAP}\URLAssociations" "mattermost" "MatterFlow.Mattermost"
   WriteRegStr HKCU "${REGISTER}" "MatterFlow" "${CAP}"
   ReadRegStr $0 HKCU "${SCHEME}" "MatterFlowOwner"
   ReadRegStr $1 HKCU "${SCHEME}\${URI_CMD}" ""
   System::Call 'advapi32::RegOpenKeyExW(p 0x80000000, w "mattermost", i 0, i 0x20019, *p .r3)i.r2'
   ${If} $2 == 0
     System::Call 'advapi32::RegCloseKey(p r3)'
   ${EndIf}
   ; Query the choice that Explorer actually resolves, not UserChoice internals.
   System::Call 'shell32::SHChangeNotify(i 0x8000000, i 0, p 0, p 0)'
   StrCpy $4 ""
   System::Call 'shlwapi::AssocQueryStringW(i 0x1000, i 1, w "mattermost", w "open", w .r4, *i 1024) i.r5'
   ${If} $2 == 2
     !insertmacro AddProtocol "${SCHEME}"
   ${ElseIf} $0 == "$INSTDIR\MatterFlow.exe"
     ReadRegStr $6 HKCU "${SCHEME}\DefaultIcon" ""
     ClearErrors
     ReadRegStr $7 HKCU "${SCHEME}\${URI_CMD}" "DelegateExecute"
     ${If} ${Errors}
       ${If} $1 == '"$INSTDIR\MatterFlow.exe" --open-uri "%1"'
         !insertmacro AddProtocol "${SCHEME}"
       ${ElseIf} $6 == '"$INSTDIR\MatterFlow.exe",0'
       ${AndIf} $5 == 0
       ${AndIf} $4 == '"$INSTDIR\MatterFlow.exe" --open-uri "%1"'
         ; Repair a split registration only when the user chose this very copy.
         !insertmacro AddProtocol "${SCHEME}"
       ${EndIf}
     ${EndIf}
   ${EndIf}
   keepProtocol:
   System::Call 'shell32::SHChangeNotify(i 0x8000000, i 0, p 0, p 0)'
   ${IfNot} ${Silent}
     StrCpy $4 ""
     System::Call 'shlwapi::AssocQueryStringW(i 0x1000, i 1, w "mattermost", w "open", w .r4, *i 1024) i.r5'
     ${If} $5 != 0
     ${OrIf} $4 != '"$INSTDIR\MatterFlow.exe" --open-uri "%1"'
       MessageBox MB_YESNO "Чтобы открывать ссылки mattermost:// в MatterFlow, выберите его для протокола MATTERMOST. Открыть параметры Windows?" IDNO +2
       ExecShell "open" "ms-settings:defaultapps?registeredAppUser=MatterFlow"
     ${EndIf}
   ${EndIf}
 ${Else}
   !insertmacro DropProtocols
 ${EndIf}
 System::Call 'shell32::SHChangeNotify(i 0x8000000, i 0, p 0, p 0)'
 commit:
 ClearErrors
 Delete "$INSTDIR\MatterFlow.exe.old"
 Delete "$INSTDIR\LICENSE.old"
 Delete "$INSTDIR\THIRD_PARTY_NOTICES.txt.old"
 Delete "$INSTDIR\Uninstall-MatterFlow.exe.old"
 ${If} $inApp != ""
    WriteRegStr HKCU "${ARP}" "QuickSetup" "update-${VERSION}"
    SetErrorLevel 0
    Goto done
 ${EndIf}
 System::Call 'kernel32::GetSystemTimeAsFileTime(*l .r0)'
 ${If} $priorVersion == ""
   ${If} ${FileExists} "$LOCALAPPDATA\MatterFlow\window.json"
     WriteRegStr HKCU "${ARP}" "QuickSetup" "again-$0"
   ${Else}
     WriteRegStr HKCU "${ARP}" "QuickSetup" "new-$0"
   ${EndIf}
 ${ElseIf} $priorVersion != "${VERSION}"
   WriteRegStr HKCU "${ARP}" "QuickSetup" "update-${VERSION}"
 ${EndIf}
 SetErrorLevel 0
 Goto done
 rollback:
 ${If} $inApp != ""
    WriteRegStr HKCU "${ARP}" "DisplayVersion" "$priorVersion"
    !insertmacro RestoreSetting window.json
    !insertmacro RestoreSetting updates.json
 ${EndIf}
 Delete "$INSTDIR\MatterFlow.exe"
 Delete "$INSTDIR\LICENSE"
 Delete "$INSTDIR\THIRD_PARTY_NOTICES.txt"
 Delete "$INSTDIR\Uninstall-MatterFlow.exe"
 failed:
 !insertmacro Recover MatterFlow.exe
 !insertmacro Recover LICENSE
 !insertmacro Recover THIRD_PARTY_NOTICES.txt
 !insertmacro Recover Uninstall-MatterFlow.exe
 Delete "$INSTDIR\MatterFlow.new"
 Delete "$INSTDIR\LICENSE.new"
 Delete "$INSTDIR\NOTICES.new"
 Delete "$INSTDIR\uninstall.new"
 ${If} $inApp != ""
   Exec '"$INSTDIR\MatterFlow.exe" --update-failed'
 ${EndIf}
 !insertmacro StopWith 1603 "Не удалось завершить установку. Этап — $failedFile. Проверьте доступ к папке установки и повторите попытку."
 done:
SectionEnd

Function un.onInit
 SetRegView 64
 SetShellVarContext current
 ReadRegStr $0 HKCU "${ARP}" "InstallLocation"
 ${If} $0 != "$INSTDIR"
   !insertmacro StopWith 87 "Неизвестный каталог программы."
 ${EndIf}
 !insertmacro CheckPath "un." 1
FunctionEnd

!macro PurgeProfile name
 System::Call 'kernel32::GetFileAttributesW(w "$1\${name}")i.r2'
 IntOp $2 $2 & 0x400
 ${If} $2 == 0
   RMDir /r "$1\${name}"
 ${EndIf}
!macroend
Section "Uninstall"
 !insertmacro SetupLock
 SetRegView 64
 !insertmacro CheckPath "un." 1
 !insertmacro CheckProgramFiles
 !insertmacro WaitForClient "un."
 !insertmacro CheckPath "un." 1
 !insertmacro CheckProgramFiles
 !insertmacro RemoveStaging
 !insertmacro RemoveUnused MatterFlow.exe.old
 !insertmacro RemoveUnused LICENSE.old
 !insertmacro RemoveUnused THIRD_PARTY_NOTICES.txt.old
 !insertmacro RemoveUnused Uninstall-MatterFlow.exe.old
 ClearErrors
 Delete "$INSTDIR\MatterFlow.exe"
 IfFileExists "$INSTDIR\MatterFlow.exe" 0 +3
 SetErrorLevel 1603
 Quit
 Delete "$SMPROGRAMS\MatterFlow.lnk"
 Delete "$DESKTOP\MatterFlow.lnk"
 ReadRegStr $0 HKCU "${RUN}" "MatterFlow"
 StrCmp $0 '"$INSTDIR\MatterFlow.exe" --autostart' +2 0
 StrCmp $0 '"$INSTDIR\MatterFlow.exe"' 0 +2
 DeleteRegValue HKCU "${RUN}" "MatterFlow"
 !insertmacro DropProtocols
 System::Call 'shell32::SHChangeNotify(i 0x8000000, i 0, p 0, p 0)'
 DeleteRegKey HKCU "${ARP}"
 Delete "$INSTDIR\LICENSE"
 Delete "$INSTDIR\THIRD_PARTY_NOTICES.txt"
 Delete "$INSTDIR\Uninstall-MatterFlow.exe"
 RMDir "$INSTDIR"
 ${IfNot} ${Silent}
  MessageBox MB_YESNO|MB_DEFBUTTON2 "Стереть настройки и сохранённые сеансы MatterFlow этого пользователя, включая профили eXpress? Это затронет и другие копии программы." IDNO preserve
  MessageBox MB_YESNO|MB_DEFBUTTON2 "Удалить локальные данные без возможности отмены?" IDNO preserve
  System::Call 'advapi32::CredDeleteW(w "MatterFlow/Jira/v1",i 1,i 0)'
  System::Call 'advapi32::CredDeleteW(w "MatterFlow/Session/v1",i 1,i 0)'
  StrCpy $0 1
  loop:
  System::Call 'advapi32::CredDeleteW(w "MatterFlow/Session/v1/$0",i 1,i 0)'
  IntOp $0 $0 + 1
  IntCmp $0 8 preserveFiles loop preserveFiles
  preserveFiles:
  StrCpy $1 "$LOCALAPPDATA\MatterFlow"
  System::Call 'kernel32::GetFileAttributesW(w r1)i.r2'
  IntOp $2 $2 & 0x400
  ${If} $2 == 0
   Delete "$1\window.json"
   Delete "$1\updates.json"
   StrCpy $0 0
   ${Do}
    Delete "$1\drafts-$0.dat"
    Delete "$1\removed-$0.dat"
    Delete "$1\edits-$0.dat"
    Delete "$1\words-$0.dat"
    Delete "$1\directory-$0.dat"
    Delete "$1\directory-$0.tmp"
    Delete "$1\directory-manual-$0-*.dat"
    Delete "$1\directory-manual-$0-*.tmp"
    Delete "$1\downloads-$0.dat"
    Delete "$1\progress-$0.dat"
    IntOp $0 $0 + 1
   ${LoopUntil} $0 == 8
   !insertmacro PurgeProfile Instances
   !insertmacro PurgeProfile eXpress
   !insertmacro PurgeProfile Loader
   RMDir "$1"
  ${EndIf}
  preserve:
 ${EndIf}
 SetErrorLevel 0
SectionEnd
