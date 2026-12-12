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
; - тихая установка: /S; /S /RUN — ещё и запустить программу после (так обновляется сама программа).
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
!define DATA "$APPDATA\SoundCloud Desktop"
!define WEBDATA "$LOCALAPPDATA\com.github.soundcloud-desktop"
!define UPDATER "$LOCALAPPDATA\soundcloud-desktop-updater"
!define WEBVIEW2 "{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"

Name "${APPNAME}"

; уже установленная версия (пусто — ставим впервые), есть ли WebView2, тексты первой страницы
Var OldVer
Var HasWV2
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
        nsExec::Exec 'taskkill /F /IM "${EXE}"'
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

Function .onInit
  SetShellVarContext current
  ReadRegStr $OldVer HKCU "${UNKEY}" "DisplayVersion"
  ; WebView2 ставится в систему (HKLM) или для пользователя (HKCU); 32-битный установщик сам читает WOW6432Node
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

; Electron-версия 1.x (electron-builder): запись «SoundCloud Desktop 1.x.x» в списке программ.
; Её деинсталлятор запускаем тихо и ждём (_?= — не копировать себя во временную папку),
; данные программы он не трогает: settings.json остаётся и подходит новой версии.
Function RemoveElectron
  StrCpy $0 0
  ${Do}
    EnumRegKey $1 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall" $0
    ${If} $1 == ""
      ${Break}
    ${EndIf}
    IntOp $0 $0 + 1
    ReadRegStr $2 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\$1" "DisplayName"
    StrCpy $3 $2 20
    ${If} $3 == "SoundCloud Desktop 1"
      ReadRegStr $4 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\$1" "QuietUninstallString"
      ; electron-builder пишет путь не в ключ удаления, а в HKCU\Software\<тот же GUID>
      ReadRegStr $5 HKCU "Software\$1" "InstallLocation"
      ${If} $5 == ""
        ; запасной путь: папка деинсталлятора из UninstallString ("C:\...\Uninstall ....exe" /currentuser)
        ReadRegStr $6 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\$1" "UninstallString"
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
      ${EndIf}
      ${If} $4 == ""
        ReadRegStr $4 HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\$1" "UninstallString"
        StrCpy $4 "$4 /S"
      ${EndIf}
      DetailPrint "$(RemovingOld)"
      ${If} $5 != ""
        ExecWait '$4 _?=$5'
        ; _?= оставляет сам деинсталлятор («Uninstall SoundCloud.exe» или «Uninstall SoundCloud Desktop.exe»)
        Delete "$5\Uninstall *.exe"
        ; не /r: всё своё деинсталлятор уже удалил, чужие файлы не трогаем
        RMDir "$5"
      ${Else}
        ExecWait '$4'
      ${EndIf}
      DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\$1"
      StrCpy $0 0 ; список сдвинулся — начать сначала
    ${EndIf}
  ${Loop}
FunctionEnd

; Профиль браузера Electron-версии (вход, кэш — сотни мегабайт) лежит рядом с settings.json.
; Версия 2.x хранит там только файлы, папок не создаёт, поэтому удаляем все папки и служебные файлы Chromium.
Function CleanElectronProfile
  ${IfNot} ${FileExists} "${DATA}\*.*"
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
  Delete "${DATA}\SharedStorage"
  Delete "${DATA}\Trust Tokens"
  Delete "${DATA}\Trust Tokens-journal"
  Delete "${DATA}\debug.log"
  Delete "${DATA}\lockfile"
FunctionEnd

Section "Install"
  SetShellVarContext current
  !insertmacro CLOSE_APP
  Call RemoveElectron
  Call CleanElectronProfile
  ; копия установщика 1.x для автообновления (больше 100 МБ)
  RMDir /r "${UPDATER}"

!ifdef WV2_BOOTSTRAPPER
  ${If} $HasWV2 == 0
    DetailPrint "$(InstallingWV2)"
    InitPluginsDir
    File "/oname=$PLUGINSDIR\MicrosoftEdgeWebview2Setup.exe" "MicrosoftEdgeWebview2Setup.exe"
    ExecWait '"$PLUGINSDIR\MicrosoftEdgeWebview2Setup.exe" /silent /install' $0
    DetailPrint "WebView2: $0"
  ${EndIf}
!endif

  SetOutPath "$INSTDIR"
  SetOverwrite on
  File "/oname=${EXE}" "${EXE_PATH}"
  WriteUninstaller "$INSTDIR\uninstall.exe"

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

  ; тихое обновление из самой программы: /S /RUN — запустить новую версию
  ${If} ${Silent}
    ClearErrors
    ${GetOptions} $CMDLINE "/RUN" $0
    ${IfNot} ${Errors}
      Exec '"$INSTDIR\${EXE}"'
    ${EndIf}
  ${EndIf}
SectionEnd

; ---------- Удаление ----------

Function un.onInit
  SetShellVarContext current
FunctionEnd

Section "un.$(UnProgram)" UnProgram
  SectionIn RO
  !insertmacro CLOSE_APP
  Delete "$INSTDIR\${EXE}"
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
