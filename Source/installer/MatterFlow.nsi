Unicode true
!include "MUI2.nsh"
!include "nsDialogs.nsh"
!include "LogicLib.nsh"
!include "FileFunc.nsh"
!include "x64.nsh"
!define ARP "Software\Microsoft\Windows\CurrentVersion\Uninstall\MatterFlow"
!define RUN "Software\Microsoft\Windows\CurrentVersion\Run"
Name "MatterFlow ${VERSION} Beta"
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
Page custom OptionsPage OptionsLeave
!insertmacro MUI_PAGE_INSTFILES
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

Function .onInit
 SetShellVarContext current
 SetRegView 64
 ${IfNot} ${RunningX64}
   !insertmacro StopWith 1633 "Требуется Windows x64"
 ${EndIf}
 ${If} ${FileExists} "$PROGRAMFILES64\MatterFlow\MatterFlow.exe"
   !insertmacro StopWith 1638 "Обнаружена системная копия MatterFlow. Обратитесь к администратору организации."
 ${EndIf}
 ReadRegStr $INSTDIR HKCU "${ARP}" "InstallLocation"
 ${If} $INSTDIR == ""
   StrCpy $INSTDIR "$LOCALAPPDATA\Programs\MatterFlow"
 ${EndIf}
 !insertmacro CheckPath "" 0
 ${If} $INSTDIR != "$LOCALAPPDATA\Programs\MatterFlow"
 ${AndIfNot} ${FileExists} "$INSTDIR\Uninstall-MatterFlow.exe"
   !insertmacro StopWith 87 "Не удалось подтвердить предыдущую установку."
 ${EndIf}
 StrCpy $menu 1
 StrCpy $desk 0
 StrCpy $auto 0
 ${GetParameters} $0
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
 ${NSD_CreateLabel} 0 92u 100% 24u "Закройте MatterFlow перед обновлением. Действующий автозапуск сохранится."
 Pop $0
 nsDialogs::Show
FunctionEnd
Function OptionsLeave
 ${NSD_GetState} $cMenu $menu
 ${NSD_GetState} $cDesk $desk
 ${NSD_GetState} $cAuto $auto
FunctionEnd

!macro Backup file
 ${If} ${FileExists} "$INSTDIR\${file}"
   Rename "$INSTDIR\${file}" "$INSTDIR\${file}.old"
   IfErrors failed
 ${EndIf}
!macroend
!macro Recover file
 ${If} ${FileExists} "$INSTDIR\${file}.old"
   ${IfNot} ${FileExists} "$INSTDIR\${file}"
     Rename "$INSTDIR\${file}.old" "$INSTDIR\${file}"
   ${EndIf}
 ${EndIf}
!macroend

Section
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
 ; Recover interrupted moves before staging any replacements.
 !insertmacro Recover MatterFlow.exe
 !insertmacro Recover LICENSE
 !insertmacro Recover THIRD_PARTY_NOTICES.txt
 !insertmacro Recover Uninstall-MatterFlow.exe
 ClearErrors
 Delete "$INSTDIR\MatterFlow.new"
 Delete "$INSTDIR\LICENSE.new"
 Delete "$INSTDIR\NOTICES.new"
 Delete "$INSTDIR\uninstall.new"
 IfErrors failed
 ${If} ${FileExists} "$INSTDIR\MatterFlow.exe"
   System::Call 'kernel32::CreateFileW(w "$INSTDIR\MatterFlow.exe", i 0x80000000, i 0, p 0, i 3, i 0, p 0)p.r0'
   ${If} $0 == -1
      !insertmacro StopWith 1603 "Закройте MatterFlow перед обновлением."
   ${EndIf}
   System::Call 'kernel32::CloseHandle(p r0)'
 ${EndIf}
 ClearErrors
 File "/oname=MatterFlow.new" "${BINDIR}/MatterFlow.exe"
 File "/oname=LICENSE.new" "${BINDIR}/LICENSE"
 File "/oname=NOTICES.new" "${BINDIR}/THIRD_PARTY_NOTICES.txt"
 WriteUninstaller "$INSTDIR\uninstall.new"
 IfErrors failed
 !insertmacro Backup MatterFlow.exe
 !insertmacro Backup LICENSE
 !insertmacro Backup THIRD_PARTY_NOTICES.txt
 !insertmacro Backup Uninstall-MatterFlow.exe
 Rename "$INSTDIR\MatterFlow.new" "$INSTDIR\MatterFlow.exe"
 IfErrors rollback
 Rename "$INSTDIR\LICENSE.new" "$INSTDIR\LICENSE"
 Rename "$INSTDIR\NOTICES.new" "$INSTDIR\THIRD_PARTY_NOTICES.txt"
 Rename "$INSTDIR\uninstall.new" "$INSTDIR\Uninstall-MatterFlow.exe"
 IfErrors rollback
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
   WriteRegStr HKCU "${RUN}" "MatterFlow" '"$INSTDIR\MatterFlow.exe"'
 ${EndIf}
 IfErrors rollback
 Delete "$INSTDIR\MatterFlow.exe.old"
 Delete "$INSTDIR\LICENSE.old"
 Delete "$INSTDIR\THIRD_PARTY_NOTICES.txt.old"
 Delete "$INSTDIR\Uninstall-MatterFlow.exe.old"
 SetErrorLevel 0
 Goto done
 rollback:
 Delete "$INSTDIR\MatterFlow.exe"
 Delete "$INSTDIR\LICENSE"
 Delete "$INSTDIR\THIRD_PARTY_NOTICES.txt"
 Delete "$INSTDIR\Uninstall-MatterFlow.exe"
 failed:
 !insertmacro Recover MatterFlow.exe
 !insertmacro Recover LICENSE
 !insertmacro Recover THIRD_PARTY_NOTICES.txt
 !insertmacro Recover Uninstall-MatterFlow.exe
 !insertmacro StopWith 1603 "Не удалось завершить установку. Закройте MatterFlow и проверьте доступ к каталогу."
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
 SetRegView 64
 !insertmacro CheckPath "un." 1
 ClearErrors
 Delete "$INSTDIR\MatterFlow.exe"
 IfFileExists "$INSTDIR\MatterFlow.exe" 0 +3
 SetErrorLevel 1603
 Quit
 Delete "$SMPROGRAMS\MatterFlow.lnk"
 Delete "$DESKTOP\MatterFlow.lnk"
 ReadRegStr $0 HKCU "${RUN}" "MatterFlow"
 StrCmp $0 '"$INSTDIR\MatterFlow.exe"' 0 +2
 DeleteRegValue HKCU "${RUN}" "MatterFlow"
 DeleteRegKey HKCU "${ARP}"
 Delete "$INSTDIR\LICENSE"
 Delete "$INSTDIR\THIRD_PARTY_NOTICES.txt"
 Delete "$INSTDIR\Uninstall-MatterFlow.exe"
 RMDir "$INSTDIR"
 ${IfNot} ${Silent}
  MessageBox MB_YESNO|MB_DEFBUTTON2 "Стереть настройки и сохранённые сеансы MatterFlow этого пользователя, включая профили eXpress? Это затронет и другие копии программы." IDNO preserve
  MessageBox MB_YESNO|MB_DEFBUTTON2 "Удалить локальные данные без возможности отмены?" IDNO preserve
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
    Delete "$1\downloads-$0.dat"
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
