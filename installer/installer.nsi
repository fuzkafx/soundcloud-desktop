; Установщик и деинсталлятор SoundCloud Desktop 2.x (Rust-версия).
; Собирается в GitHub Actions (.github/workflows/build-rust.yml):
;   makensis /INPUTCHARSET UTF8 /DVERSION=2.1.0 /DVIVERSION=2.1.0.0 /DEXE_PATH=...\SoundCloud.exe /DOUTFILE=...\Setup.exe installer.nsi
;
; Что делает установщик:
; - ставит программу для текущего пользователя, без прав администратора: %LOCALAPPDATA%\Programs\SoundCloud Desktop;
; - ярлык только в меню «Пуск», на рабочий стол — нет;
; - закрывает запущенную копию программы (просьба quit.request, через 6 секунд — принудительно);
; - удаляет Electron-версию 1.x и её профиль браузера (сотни мегабайт), настройки сохраняются;
; - если программа уже стоит, сразу предлагает обновить её, без выбора папки;
; - ставит Microsoft Edge WebView2, если его нет (установщик WebView2 от Microsoft вложен при сборке в GitHub);
; - сначала кладёт новый файл рядом и только потом меняет его со старым: если что-то не так, остаётся прежняя версия;
; - тихая установка: /S; /S /RUN — ещё и запустить программу после (так обновляется сама программа);
;   /HIDDEN — запустить сразу в трее, /RESUME — продолжить музыку.
; Деинсталлятор по умолчанию удаляет всё: программу, ярлык, записи в реестре, автозапуск,
; настройки, данные входа и журналы. Галочку «Настройки и данные входа» можно снять.

Unicode True
ManifestDPIAware true
SetCompressor /SOLID lzma
RequestExecutionLevel user

!include MUI2.nsh
!include LogicLib.nsh
!include FileFunc.nsh

!ifndef VERSION
  !define VERSION "0.0.0"
!endif
!ifndef VIVERSION
  !define VIVERSION "0.0.0.0"
!endif
!ifndef EXE_PATH
  !define EXE_PATH "..\target\release\soundcloud-desktop.exe"
!endif
!ifndef OUTFILE
  !define OUTFILE "SoundCloud-Desktop-Setup-${VERSION}.exe"
!endif

!define APPNAME "SoundCloud Desktop"
!define EXE "SoundCloud.exe"
!define SHORTCUT "$SMPROGRAMS\SoundCloud.lnk"
!define UNKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\SoundCloudDesktop"
!define APPKEY "Software\SoundCloud Desktop"
!define RUNKEY "Software\Microsoft\Windows\CurrentVersion\Run"
!define RUNVALUE "com.github.soundcloud-desktop"
!define APPROVEDKEY "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"
; настройки (общие с Electron-версией) и профиль WebView2 (вход в аккаунт, кэш, журнал)
; запись Electron-версии 1.x (electron-builder). Ищем по ней, а не по названию: «SoundCloud Desktop» есть и у чужой программы
!define OLDKEY "33c7d056-55e4-5808-83aa-31dc09646a3a"
!define DATA "$APPDATA\SoundCloud Desktop"
!define WEBDATA "$LOCALAPPDATA\com.github.soundcloud-desktop"
!define UPDATER "$LOCALAPPDATA\soundcloud-desktop-updater"
!define WEBVIEW2 "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"

Name "${APPNAME}"

; уже установленная версия (пусто — ставим впервые), есть ли WebView2, тексты первой страницы
Var OldVer
Var HasWV2
Var OldLeft
Var WelcomeTitleV
Var WelcomeTextV

; установщик WebView2 (Evergreen Bootstrapper, ~2 МБ) кладёт рядом сборка в GitHub Actions
!if /FileExists "MicrosoftEdgeWebview2Setup.exe"
  !define WV2_BOOTSTRAPPER
!endif
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\SoundCloud Desktop"
InstallDirRegKey HKCU "${APPKEY}" "InstallDir"
BrandingText "${APPNAME} ${VERSION}"

VIProductVersion "${VIVERSION}"
VIFileVersion "${VIVERSION}"
VIAddVersionKey /LANG=0 "ProductName" "${APPNAME}"
VIAddVersionKey /LANG=0 "ProductVersion" "${VERSION}"
VIAddVersionKey /LANG=0 "FileVersion" "${VERSION}"
VIAddVersionKey /LANG=0 "FileDescription" "${APPNAME} Setup"
VIAddVersionKey /LANG=0 "CompanyName" "fuzkafx"
VIAddVersionKey /LANG=0 "LegalCopyright" "MIT License"

; ---------- Оформление ----------
!define MUI_ICON "..\assets\icon.ico"
!define MUI_UNICON "..\assets\icon.ico"
!define MUI_WELCOMEFINISHPAGE_BITMAP "..\assets\installer\sidebar.bmp"
!define MUI_UNWELCOMEFINISHPAGE_BITMAP "..\assets\installer\sidebar.bmp"
!define MUI_HEADERIMAGE
!define MUI_HEADERIMAGE_RIGHT
!define MUI_HEADERIMAGE_BITMAP "..\assets\installer\header.bmp"
!define MUI_HEADERIMAGE_UNBITMAP "..\assets\installer\header.bmp"
!define MUI_ABORTWARNING
!define MUI_UNABORTWARNING
!define MUI_COMPONENTSPAGE_NODESC

!define MUI_WELCOMEPAGE_TITLE "$WelcomeTitleV"
!define MUI_WELCOMEPAGE_TEXT "$WelcomeTextV"
!define MUI_PAGE_CUSTOMFUNCTION_PRE WelcomePre
!insertmacro MUI_PAGE_WELCOME
!define MUI_PAGE_CUSTOMFUNCTION_PRE DirectoryPre
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\${EXE}"
!define MUI_FINISHPAGE_RUN_TEXT "$(RunNow)"
!define MUI_FINISHPAGE_LINK "github.com/fuzkafx/soundcloud-desktop"
!define MUI_FINISHPAGE_LINK_LOCATION "https://github.com/fuzkafx/soundcloud-desktop"
!insertmacro MUI_PAGE_FINISH

!insertmacro MUI_UNPAGE_WELCOME
!insertmacro MUI_UNPAGE_COMPONENTS
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_UNPAGE_FINISH

; язык выбирается сам по языку Windows
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Russian"

LangString WelcomeTitle ${LANG_ENGLISH} "Install ${APPNAME} ${VERSION}"
LangString WelcomeTitle ${LANG_RUSSIAN} "Установка ${APPNAME} ${VERSION}"
LangString WelcomeText ${LANG_ENGLISH} "Unofficial desktop client for SoundCloud with a mini player, global hotkeys and Discord status.$\r$\n$\r$\nThe program is installed for your account only and does not need administrator rights. A shortcut is added to the Start menu, not to the desktop.$\r$\n$\r$\nIf the program is running, it will be closed. Version 1.x is removed automatically; your settings are kept."
LangString WelcomeText ${LANG_RUSSIAN} "Неофициальный клиент SoundCloud для компьютера: мини-плеер, глобальные горячие клавиши и статус в Discord.$\r$\n$\r$\nПрограмма ставится только для вашей учётной записи и не просит прав администратора. Ярлык появится в меню «Пуск», на рабочем столе — нет.$\r$\n$\r$\nЕсли программа запущена, она закроется. Версия 1.x удалится сама, настройки сохранятся."
LangString UpgradeTitle ${LANG_ENGLISH} "Update ${APPNAME}"
LangString UpgradeTitle ${LANG_RUSSIAN} "Обновление ${APPNAME}"
LangString UpgradeText ${LANG_ENGLISH} "Version $OldVer will be replaced with ${VERSION} in the same folder. Your settings and SoundCloud sign-in are kept.$\r$\n$\r$\nIf the program is running, it will be closed."
LangString UpgradeText ${LANG_RUSSIAN} "Версия $OldVer будет заменена на ${VERSION} в той же папке. Настройки и вход в SoundCloud сохранятся.$\r$\n$\r$\nЕсли программа запущена, она закроется."
LangString InstallingWV2 ${LANG_ENGLISH} "Installing Microsoft Edge WebView2…"
LangString InstallingWV2 ${LANG_RUSSIAN} "Устанавливаю Microsoft Edge WebView2…"
LangString RunNow ${LANG_ENGLISH} "Launch SoundCloud"
LangString RunNow ${LANG_RUSSIAN} "Запустить SoundCloud"
LangString Closing ${LANG_ENGLISH} "Closing the running SoundCloud…"
LangString Closing ${LANG_RUSSIAN} "Закрываю запущенный SoundCloud…"
LangString RemovingOld ${LANG_ENGLISH} "Removing SoundCloud Desktop 1.x…"
LangString RemovingOld ${LANG_RUSSIAN} "Удаляю SoundCloud Desktop 1.x…"
LangString CleaningOld ${LANG_ENGLISH} "Removing the browser profile of version 1.x…"
LangString CleaningOld ${LANG_RUSSIAN} "Удаляю профиль браузера версии 1.x…"
LangString NeedWebView2 ${LANG_ENGLISH} "SoundCloud Desktop needs Microsoft Edge WebView2 Runtime, and it was not found.$\r$\n$\r$\nOpen the download page? Install it, then launch SoundCloud."
LangString NeedWebView2 ${LANG_RUSSIAN} "Для работы SoundCloud Desktop нужен Microsoft Edge WebView2 Runtime, а его нет в системе.$\r$\n$\r$\nОткрыть страницу загрузки? Установите его, затем запустите SoundCloud."
LangString CantWrite ${LANG_ENGLISH} "Could not replace the program file. The previous version is still in place.$\r$\n$\r$\nClose SoundCloud, make sure the disk has free space and run the installer again."
LangString CantWrite ${LANG_RUSSIAN} "Не получилось заменить файл программы. Прежняя версия осталась на месте.$\r$\n$\r$\nЗакройте SoundCloud, проверьте, есть ли место на диске, и запустите установщик ещё раз."
LangString OldForAll ${LANG_ENGLISH} "SoundCloud Desktop 1.x is also installed for all users of this computer. Removing it needs administrator rights: Windows Settings, Apps, SoundCloud Desktop 1."
LangString OldForAll ${LANG_RUSSIAN} "На компьютере есть ещё SoundCloud Desktop 1.x, установленный для всех пользователей. Удалить его можно с правами администратора: Параметры Windows, Приложения, SoundCloud Desktop 1."
LangString UnProgram ${LANG_ENGLISH} "Program, Start menu shortcut and autostart"
LangString UnProgram ${LANG_RUSSIAN} "Программа, ярлык в «Пуске» и автозапуск"
LangString UnData ${LANG_ENGLISH} "Settings, sign-in data, cache and logs"
LangString UnData ${LANG_RUSSIAN} "Настройки, данные входа, кэш и журналы"

; ---------- Общее для установщика и деинсталлятора ----------

; Запущенная копия держит instance.lock открытым без совместного доступа: пока файл не открыть, программа работает.
; Просим закрыться через quit.request; версия, которая этого не умеет (2.0.x), закрывается принудительно через 6 секунд.
!macro CLOSE_APP
  ${If} ${FileExists} "${DATA}\instance.lock"
    StrCpy $R1 0
    ${Do}
      ClearErrors
      FileOpen $R0 "${DATA}\instance.lock" a
      ${IfNot} ${Errors}
        FileClose $R0
        ${Break}
      ${EndIf}
      ${If} $R1 == 0
        DetailPrint "$(Closing)"
        FileOpen $R0 "${DATA}\quit.request" w
        FileWrite $R0 "quit"
        FileClose $R0
      ${EndIf}
      IntOp $R1 $R1 + 1
      ${If} $R1 > 30
        ; только наша копия: SoundCloud.exe может быть и у чужой программы
        System::Call 'kernel32::SetEnvironmentVariable(t "SCD_EXE", t "$INSTDIR\${EXE}")'
        nsExec::Exec `powershell -NoProfile -NonInteractive -Command "Get-CimInstance Win32_Process | Where-Object { $$_.ExecutablePath -eq $$env:SCD_EXE } | ForEach-Object { Stop-Process -Id $$_.ProcessId -Force }"`
        Pop $R0
        Sleep 1000
        ${Break}
      ${EndIf}
      Sleep 200
    ${Loop}
    Delete "${DATA}\quit.request"
  ${EndIf}
!macroend

; ---------- Установка ----------

; WebView2 ставится в систему (HKLM) или для пользователя (HKCU); 32-битный установщик сам читает WOW6432Node
Function FindWebView2
  StrCpy $HasWV2 1
  ReadRegStr $0 HKLM "SOFTWARE\Microsoft\EdgeUpdate\Clients\${WEBVIEW2}" "pv"
  ${If} $0 == ""
  ${OrIf} $0 == "0.0.0.0"
    ReadRegStr $0 HKCU "Software\Microsoft\EdgeUpdate\Clients\${WEBVIEW2}" "pv"
  ${EndIf}
  ${If} $0 == ""
  ${OrIf} $0 == "0.0.0.0"
    StrCpy $HasWV2 0
  ${EndIf}
FunctionEnd

Function .onInit
  SetShellVarContext current
  ReadRegStr $OldVer HKCU "${UNKEY}" "DisplayVersion"
  Call FindWebView2
!ifndef WV2_BOOTSTRAPPER
  ; сборка без вложенного установщика WebView2: только подсказываем, где его взять
  ${If} $HasWV2 == 0
  ${AndIfNot} ${Silent}
    ${If} ${Cmd} `MessageBox MB_YESNO|MB_ICONEXCLAMATION "$(NeedWebView2)" IDYES`
      ExecShell "open" "https://go.microsoft.com/fwlink/p/?LinkId=2124703"
    ${EndIf}
  ${EndIf}
!endif
FunctionEnd

Function WelcomePre
  ${If} $OldVer == ""
    StrCpy $WelcomeTitleV "$(WelcomeTitle)"
    StrCpy $WelcomeTextV "$(WelcomeText)"
  ${Else}
    StrCpy $WelcomeTitleV "$(UpgradeTitle)"
    StrCpy $WelcomeTextV "$(UpgradeText)"
  ${EndIf}
FunctionEnd

; обновление: папка уже выбрана при первой установке
Function DirectoryPre
  ${If} $OldVer != ""
    Abort
  ${EndIf}
FunctionEnd

; Electron-версия 1.x. Её деинсталлятор запускаем тихо и ждём (_?= — не копировать себя во временную папку),
; данные программы он не трогает: settings.json остаётся и подходит новой версии.
; $OldLeft = 1 — удалить не получилось: её запись и профиль не трогаем.
Function RemoveElectron
  StrCpy $OldLeft 0
  ReadRegStr $2 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${OLDKEY}" "DisplayName"
  ${If} $2 == ""
    Return
  ${EndIf}
  ReadRegStr $4 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${OLDKEY}" "QuietUninstallString"
  ${If} $4 == ""
    ReadRegStr $4 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${OLDKEY}" "UninstallString"
    StrCpy $4 "$4 /S"
  ${EndIf}
  Call OldFolder
  DetailPrint "$(RemovingOld)"
  ClearErrors
  ${If} $5 != ""
    ExecWait '$4 _?=$5' $6
  ${Else}
    ExecWait '$4' $6
  ${EndIf}
  ${If} ${Errors}
    ; деинсталлятора уже нет: папку удалили вручную, осталась одна запись
    ${If} $5 != ""
    ${AndIf} ${FileExists} "$5\*.exe"
      StrCpy $OldLeft 1
    ${EndIf}
  ${ElseIf} $6 != 0
    StrCpy $OldLeft 1
  ${EndIf}
  ${If} $OldLeft == 1
    DetailPrint "1.x: $6"
    Return
  ${EndIf}
  ${If} $5 != ""
    ; _?= оставляет сам деинсталлятор («Uninstall SoundCloud.exe» или «Uninstall SoundCloud Desktop.exe»)
    Delete "$5\Uninstall *.exe"
    ; не /r: всё своё деинсталлятор уже удалил, чужие файлы не трогаем
    RMDir "$5"
  ${EndIf}
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${OLDKEY}"
FunctionEnd

; Папка версии 1.x в $5; пусто — не нашли
Function OldFolder
  ; electron-builder пишет путь не в ключ удаления, а в HKCU\Software\<тот же GUID>
  ReadRegStr $5 HKCU "Software\${OLDKEY}" "InstallLocation"
  ${If} $5 != ""
    Return
  ${EndIf}
  ; запасной путь: папка деинсталлятора из UninstallString ("C:\...\Uninstall ....exe" /currentuser)
  ReadRegStr $6 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${OLDKEY}" "UninstallString"
  StrCpy $7 $6 1
  ${If} $7 == '"'
    StrCpy $6 $6 "" 1
    StrCpy $8 0
    ${Do}
      StrCpy $7 $6 1 $8
      ${If} $7 == '"'
      ${OrIf} $7 == ""
        ${Break}
      ${EndIf}
      IntOp $8 $8 + 1
    ${Loop}
    StrCpy $6 $6 $8
    ${GetParent} $6 $5
  ${EndIf}
FunctionEnd

; 1.x, установленная для всех: удалить её без прав администратора нельзя, поэтому только говорим о ней
Function MentionOldForAll
  SetRegView 64
  ReadRegStr $0 HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\${OLDKEY}" "DisplayName"
  SetRegView 32
  ${If} $0 == ""
    ReadRegStr $0 HKLM "Software\Microsoft\Windows\CurrentVersion\Uninstall\${OLDKEY}" "DisplayName"
  ${EndIf}
  ${If} $0 != ""
    DetailPrint "$(OldForAll)"
    MessageBox MB_OK|MB_ICONINFORMATION "$(OldForAll)" /SD IDOK
  ${EndIf}
FunctionEnd

; Профиль браузера Electron-версии (вход, кэш — сотни мегабайт) лежит рядом с settings.json.
; Версия 2.x хранит там только файлы, папок не создаёт, поэтому удаляем все папки и служебные файлы Chromium.
Function CleanElectronProfile
  ${IfNot} ${FileExists} "${DATA}\Local State"
    Return
  ${EndIf}
  DetailPrint "$(CleaningOld)"
  FindFirst $0 $1 "${DATA}\*.*"
  ${DoWhile} $1 != ""
    ${If} $1 != "."
    ${AndIf} $1 != ".."
    ${AndIf} ${FileExists} "${DATA}\$1\*.*"
      RMDir /r "${DATA}\$1"
    ${EndIf}
    FindNext $0 $1
  ${Loop}
  FindClose $0
  Delete "${DATA}\Local State"
  Delete "${DATA}\Preferences"
  Delete "${DATA}\Network Persistent State"
  Delete "${DATA}\TransportSecurity"
  Delete "${DATA}\Cookies"
  Delete "${DATA}\Cookies-journal"
  Delete "${DATA}\DIPS"
  Delete "${DATA}\DIPS-journal"
  Delete "${DATA}\DIPS-wal"
  Delete "${DATA}\DIPS-shm"
  Delete "${DATA}\declarative_performance_observer.db*"
  Delete "${DATA}\SharedStorage"
  Delete "${DATA}\Trust Tokens"
  Delete "${DATA}\Trust Tokens-journal"
  Delete "${DATA}\debug.log"
  Delete "${DATA}\lockfile"
FunctionEnd

; Запустить программу после тихого обновления: /RUN, с теми же условиями, что были до него
Function StartAfterUpdate
  ${IfNot} ${Silent}
    Return
  ${EndIf}
  ClearErrors
  ${GetOptions} $CMDLINE "/RUN" $0
  ${If} ${Errors}
    Return
  ${EndIf}
  StrCpy $1 ""
  ClearErrors
  ${GetOptions} $CMDLINE "/HIDDEN" $0
  ${IfNot} ${Errors}
    StrCpy $1 "$1 --hidden"
  ${EndIf}
  ClearErrors
  ${GetOptions} $CMDLINE "/RESUME" $0
  ${IfNot} ${Errors}
    StrCpy $1 "$1 --resume"
  ${EndIf}
  Exec '"$INSTDIR\${EXE}"$1'
FunctionEnd

; Обновить не вышло: возвращаем человеку прежнюю программу, а не пустое место
Function .onInstFailed
  Delete "$INSTDIR\${EXE}.new"
  ${If} ${FileExists} "$INSTDIR\${EXE}"
    Call StartAfterUpdate
  ${EndIf}
FunctionEnd

; Новый файл пишем рядом и меняем местами со старым: при нехватке места или занятом файле остаётся прежняя версия
Function PutProgram
  SetOutPath "$INSTDIR"
  Delete "$INSTDIR\${EXE}.old"
  ClearErrors
  SetOverwrite try
  File "/oname=${EXE}.new" "${EXE_PATH}"
  SetOverwrite on
  ${If} ${Errors}
    Goto failed
  ${EndIf}
  StrCpy $R1 0
  ${Do}
    ClearErrors
    ${If} ${FileExists} "$INSTDIR\${EXE}"
      Rename "$INSTDIR\${EXE}" "$INSTDIR\${EXE}.old"
    ${EndIf}
    ${IfNot} ${Errors}
      ${Break}
    ${EndIf}
    IntOp $R1 $R1 + 1
    ${If} $R1 > 20 ; файл держит, например, антивирус
      Goto failed
    ${EndIf}
    Sleep 500
  ${Loop}
  ClearErrors
  Rename "$INSTDIR\${EXE}.new" "$INSTDIR\${EXE}"
  ${If} ${Errors}
    Rename "$INSTDIR\${EXE}.old" "$INSTDIR\${EXE}"
    Goto failed
  ${EndIf}
  Delete "$INSTDIR\${EXE}.old"
  Return
failed:
  DetailPrint "$(CantWrite)"
  MessageBox MB_OK|MB_ICONSTOP "$(CantWrite)" /SD IDOK
  Abort
FunctionEnd

Section "Install"
  SetShellVarContext current
  !insertmacro CLOSE_APP
  ; 1.x в той же папке удаляем заранее, иначе её деинсталлятор сотрёт и новую программу
  Call OldFolder
  StrCpy $R9 $5
  ${If} $R9 == $INSTDIR
    Call RemoveElectron
  ${EndIf}
  Call PutProgram
  WriteUninstaller "$INSTDIR\uninstall.exe"
  ${If} $R9 != $INSTDIR
    Call RemoveElectron
  ${EndIf}
  ${If} $OldLeft == 0
    Call CleanElectronProfile
    ; копия установщика 1.x для автообновления (больше 100 МБ)
    RMDir /r "${UPDATER}"
  ${EndIf}
  Call MentionOldForAll

!ifdef WV2_BOOTSTRAPPER
  ${If} $HasWV2 == 0
    DetailPrint "$(InstallingWV2)"
    InitPluginsDir
    File "/oname=$PLUGINSDIR\MicrosoftEdgeWebview2Setup.exe" "MicrosoftEdgeWebview2Setup.exe"
    ExecWait '"$PLUGINSDIR\MicrosoftEdgeWebview2Setup.exe" /silent /install' $0
    DetailPrint "WebView2: $0"
    Call FindWebView2
    ${If} $HasWV2 == 0
    ${AndIfNot} ${Silent}
      ${If} ${Cmd} `MessageBox MB_YESNO|MB_ICONEXCLAMATION "$(NeedWebView2)" IDYES`
        ExecShell "open" "https://go.microsoft.com/fwlink/p/?LinkId=2124703"
      ${EndIf}
    ${EndIf}
  ${EndIf}
!endif

  CreateShortcut "${SHORTCUT}" "$INSTDIR\${EXE}" "" "$INSTDIR\${EXE}" 0 SW_SHOWNORMAL "" "${APPNAME}"

  WriteRegStr HKCU "${APPKEY}" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${UNKEY}" "DisplayName" "${APPNAME}"
  WriteRegStr HKCU "${UNKEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNKEY}" "DisplayIcon" "$INSTDIR\${EXE},0"
  WriteRegStr HKCU "${UNKEY}" "Publisher" "fuzkafx"
  WriteRegStr HKCU "${UNKEY}" "URLInfoAbout" "https://github.com/fuzkafx/soundcloud-desktop"
  WriteRegStr HKCU "${UNKEY}" "HelpLink" "https://github.com/fuzkafx/soundcloud-desktop/issues"
  WriteRegStr HKCU "${UNKEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNKEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNKEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNKEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNKEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  IntFmt $0 "0x%08X" $0
  WriteRegDWORD HKCU "${UNKEY}" "EstimatedSize" "$0"

  ; автозапуск был включён в прежней версии — путь к программе обновится при её первом запуске

  Call StartAfterUpdate
SectionEnd

; ---------- Удаление ----------

Function un.onInit
  SetShellVarContext current
FunctionEnd

Section "un.$(UnProgram)" UnProgram
  SectionIn RO
  !insertmacro CLOSE_APP
  Delete "$INSTDIR\${EXE}"
  Delete "$INSTDIR\${EXE}.old"
  Delete "$INSTDIR\${EXE}.new"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "${SHORTCUT}"
  ; ярлык, закреплённый на панели задач или в «Пуске»
  Delete "$APPDATA\Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar\SoundCloud.lnk"
  Delete "$APPDATA\Microsoft\Internet Explorer\Quick Launch\User Pinned\StartMenu\SoundCloud.lnk"
  Delete "$APPDATA\Microsoft\Internet Explorer\Quick Launch\User Pinned\TaskBar\SoundCloud Desktop.lnk"
  Delete "$APPDATA\Microsoft\Internet Explorer\Quick Launch\User Pinned\StartMenu\SoundCloud Desktop.lnk"
  DeleteRegValue HKCU "${RUNKEY}" "${RUNVALUE}"
  DeleteRegValue HKCU "${APPROVEDKEY}" "${RUNVALUE}"
  DeleteRegValue HKCU "${RUNKEY}" "electron.app.SoundCloud Desktop"
  DeleteRegValue HKCU "${APPROVEDKEY}" "electron.app.SoundCloud Desktop"
  DeleteRegKey HKCU "${UNKEY}"
  DeleteRegKey HKCU "${APPKEY}"
  RMDir /r "${UPDATER}"
SectionEnd

Section "un.$(UnData)" UnData
  ; настройки и остатки Electron-версии
  RMDir /r "${DATA}"
  ; профиль WebView2: вход в аккаунт, кэш, журнал spike.log.
  ; Процессы WebView2 закрываются чуть позже самой программы — если папка ещё занята, повторяем.
  StrCpy $R1 0
  ${Do}
    RMDir /r "${WEBDATA}"
    ${IfNot} ${FileExists} "${WEBDATA}\*.*"
    ${OrIf} $R1 > 10
      ${Break}
    ${EndIf}
    IntOp $R1 $R1 + 1
    Sleep 500
  ${Loop}
SectionEnd
