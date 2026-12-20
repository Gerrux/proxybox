; Windows-пакет GPUI. Ключи и имена файлов совпадают с выпусками 0.9.2 и 0.10.0.
Unicode true
ManifestDPIAware true
ManifestDPIAwareness PerMonitorV2
RequestExecutionLevel admin
SetCompressor /SOLID lzma

!include MUI2.nsh
!include FileFunc.nsh
!include nsDialogs.nsh
!include hooks.nsh
!include shortcuts.nsh
!addplugindir "${PLUGINS}"

!define PRODUCTNAME "proxybox"
!define BUNDLEID "ru.proxybox.desktop"
!define EXE "pg-desktop.exe"
!define INSTALLKEY "Software\proxybox\proxybox"
!define UNINSTKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\proxybox"
!define DEFAULT_DIR "placeholder\proxybox"

Name "${PRODUCTNAME}"
OutFile "${OUTPUT}"
InstallDir "${DEFAULT_DIR}"
VIProductVersion "${VERSION}.0"
VIAddVersionKey "LegalCopyright" ""
VIAddVersionKey "ProductName" "${PRODUCTNAME}"
VIAddVersionKey "FileDescription" "${PRODUCTNAME}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"

!ifdef THUMBPRINT
  !define SIGN 'signtool sign /sha1 ${THUMBPRINT} /fd SHA256 /tr http://timestamp.digicert.com /td SHA256'
  !uninstfinalize '${SIGN} "%1"' = 0
  !finalize '${SIGN} "%1"' = 0
!endif

Var PassiveMode
Var UpdateMode
Var NoShortcutMode
Var PreviousDir
Var DeleteAppData

!define MUI_LANGDLL_REGISTRY_ROOT "HKCU"
!define MUI_LANGDLL_REGISTRY_KEY "${INSTALLKEY}"
!define MUI_LANGDLL_REGISTRY_VALUENAME "Installer Language"

!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfPassive
!insertmacro MUI_PAGE_WELCOME
!define MUI_PAGE_CUSTOMFUNCTION_PRE ChooseInstallDir
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES

!define MUI_FINISHPAGE_NOAUTOCLOSE
!define MUI_FINISHPAGE_SHOWREADME
!define MUI_FINISHPAGE_SHOWREADME_TEXT "$(createDesktop)"
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION CreateDesktopShortcut
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_FUNCTION RunDesktop
!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipIfPassive
!insertmacro MUI_PAGE_FINISH

!define MUI_PAGE_CUSTOMFUNCTION_PRE un.SkipIfPassive
!define MUI_PAGE_CUSTOMFUNCTION_SHOW un.ShowDeleteAppData
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE un.ReadDeleteAppData
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Russian"
!insertmacro MUI_LANGUAGE "Farsi"
!insertmacro MUI_LANGUAGE "SimpChinese"
!insertmacro MUI_LANGUAGE "Turkish"
!insertmacro MUI_LANGUAGE "Indonesian"
!include setup-languages.nsh

Function .onInit
  SetRegView 64
  SetShellVarContext all
  ${GetOptions} $CMDLINE "/P" $0
  ${IfNot} ${Errors}
    StrCpy $PassiveMode 1
  ${EndIf}
  ${GetOptions} $CMDLINE "/NS" $0
  ${IfNot} ${Errors}
    StrCpy $NoShortcutMode 1
  ${EndIf}
  ${GetOptions} $CMDLINE "/UPDATE" $0
  ${IfNot} ${Errors}
    StrCpy $UpdateMode 1
  ${EndIf}

  ; При обновлении сохраняем путь службы и цели существующих ярлыков.
  ReadRegStr $0 HKLM "${UNINSTKEY}" "UninstallString"
  ${If} $0 != ""
    ReadRegStr $PreviousDir HKLM "${INSTALLKEY}" ""
  ${EndIf}
  ${If} $PreviousDir != ""
    StrCpy $INSTDIR $PreviousDir
  ${ElseIf} $INSTDIR == "${DEFAULT_DIR}"
    ReadRegStr $INSTDIR HKLM "${INSTALLKEY}" ""
    ${If} $INSTDIR == ""
      StrCpy $INSTDIR "$PROGRAMFILES64\${PRODUCTNAME}"
    ${EndIf}
  ${EndIf}
FunctionEnd

Function SkipIfPassive
  ${IfThen} $PassiveMode = 1 ${|} Abort ${|}
FunctionEnd

Function ChooseInstallDir
  Call SkipIfPassive
  ${IfThen} $PreviousDir != "" ${|} Abort ${|}
FunctionEnd

; Окно закрывается до остановки службы: отмена диалога не прерывает туннель.
!macro CloseDesktop
  nsis_tauri_utils::FindProcess "${EXE}"
  Pop $0
  ${If} $0 = 0
    ${If} $PassiveMode != 1
      MessageBox MB_OKCANCEL|MB_ICONEXCLAMATION "$(appRunningOkKill)" /SD IDOK IDOK +3
      SetErrorLevel 1
      Abort
    ${EndIf}
    nsis_tauri_utils::KillProcess "${EXE}"
    Pop $0
    ${If} $0 != 0
    ${AndIf} $0 != 2
      MessageBox MB_OK|MB_ICONSTOP "$(failedToKillApp)" /SD IDOK
      SetErrorLevel 1
      Abort
    ${EndIf}
    Sleep 500
  ${EndIf}
!macroend

Section Install
  !insertmacro CloseDesktop
  !insertmacro NSIS_HOOK_PREINSTALL

  SetOutPath "$INSTDIR"
  File "${PAYLOAD}\${EXE}"
  File "${PAYLOAD}\pg-service.exe"
  File "${PAYLOAD}\proxybox.exe"
  File "${PAYLOAD}\sing-box.exe"
  SetOutPath "$INSTDIR\binaries"
  File "${PAYLOAD}\LICENSE-sing-box.txt"
  File "${PAYLOAD}\LICENSE-browser-icons.txt"
  File "${PAYLOAD}\notification-logo.png"
  SetOutPath "$INSTDIR"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  WriteRegStr HKLM "${INSTALLKEY}" "" "$INSTDIR"
  WriteRegStr HKLM "${UNINSTKEY}" "MainBinaryName" "${EXE}"
  WriteRegStr HKLM "${UNINSTKEY}" "DisplayName" "${PRODUCTNAME}"
  WriteRegStr HKLM "${UNINSTKEY}" "DisplayIcon" '$\"$INSTDIR\${EXE}$\"'
  WriteRegStr HKLM "${UNINSTKEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKLM "${UNINSTKEY}" "Publisher" "${PRODUCTNAME}"
  WriteRegStr HKLM "${UNINSTKEY}" "InstallLocation" '$\"$INSTDIR$\"'
  WriteRegStr HKLM "${UNINSTKEY}" "UninstallString" '$\"$INSTDIR\uninstall.exe$\"'
  WriteRegDWORD HKLM "${UNINSTKEY}" "NoModify" 1
  WriteRegDWORD HKLM "${UNINSTKEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K /G=1" $0 $1 $2
  WriteRegDWORD HKLM "${UNINSTKEY}" "EstimatedSize" $0

  ${If} $UpdateMode != 1
  ${AndIf} $NoShortcutMode != 1
    ; Существующий .lnk уже указывает на тот же путь. Сохраняем его свойства.
    ${Unless} ${FileExists} "$SMPROGRAMS\${PRODUCTNAME}.lnk"
      CreateShortcut "$SMPROGRAMS\${PRODUCTNAME}.lnk" "$INSTDIR\${EXE}"
      !insertmacro SetLnkAppUserModelId "$SMPROGRAMS\${PRODUCTNAME}.lnk"
    ${EndUnless}
    ${If} $PassiveMode = 1
    ${OrIf} ${Silent}
      Call CreateDesktopShortcut
    ${EndIf}
  ${EndIf}

  !insertmacro NSIS_HOOK_POSTINSTALL
  ${IfThen} $PassiveMode = 1 ${|} SetAutoClose true ${|}
SectionEnd

Function CreateDesktopShortcut
  ${If} $NoShortcutMode != 1
  ${AndIf} $UpdateMode != 1
  ${AndIfNot} ${FileExists} "$DESKTOP\${PRODUCTNAME}.lnk"
    CreateShortcut "$DESKTOP\${PRODUCTNAME}.lnk" "$INSTDIR\${EXE}"
    !insertmacro SetLnkAppUserModelId "$DESKTOP\${PRODUCTNAME}.lnk"
  ${EndIf}
FunctionEnd

Function RunDesktop
  nsis_tauri_utils::RunAsUser "$INSTDIR\${EXE}" ""
FunctionEnd

Function .onInstSuccess
  ${If} $PassiveMode = 1
  ${OrIf} ${Silent}
    ${GetOptions} $CMDLINE "/R" $0
    ${IfNot} ${Errors}
      ${GetOptions} $CMDLINE "/ARGS" $0
      nsis_tauri_utils::RunAsUser "$INSTDIR\${EXE}" "$0"
    ${EndIf}
  ${EndIf}
FunctionEnd

Function un.onInit
  SetRegView 64
  SetShellVarContext all
  !insertmacro MUI_UNGETLANGUAGE
  ${GetOptions} $CMDLINE "/P" $0
  ${IfNot} ${Errors}
    StrCpy $PassiveMode 1
  ${EndIf}
  ${GetOptions} $CMDLINE "/UPDATE" $0
  ${IfNot} ${Errors}
    StrCpy $UpdateMode 1
  ${EndIf}
FunctionEnd

Function un.SkipIfPassive
  ${If} $PassiveMode = 1
  ${OrIf} $UpdateMode = 1
    Abort
  ${EndIf}
FunctionEnd

; Подтверждение NSIS использует стандартный диалог, поэтому добавляем флажок
; в его дочернее окно, как в прежнем пакете.
Var DeleteAppDataCheckbox
Function un.ShowDeleteAppData
  FindWindow $1 "#32770" "" $HWNDPARENT
  System::Call "user32::GetDpiForWindow(p r1) i .r2"
  StrCpy $3 "${__NSD_CheckBox_EXSTYLE}"
  StrCpy $4 0
  ${If} $(^RTL) = 1
    IntOp $3 $3 | 0x00400000
    IntOp $4 50 * $2
    IntOp $4 $4 / 96
  ${EndIf}
  IntOp $5 100 * $2
  IntOp $6 400 * $2
  IntOp $7 25 * $2
  IntOp $5 $5 / 96
  IntOp $6 $6 / 96
  IntOp $7 $7 / 96
  System::Call 'user32::CreateWindowEx(i r3, w "${__NSD_CheckBox_CLASS}", w "$(deleteAppData)", i ${__NSD_CheckBox_STYLE}, i r4, i r5, i r6, i r7, p r1, p0, p0, p0) p .s'
  Pop $DeleteAppDataCheckbox
  SendMessage $HWNDPARENT ${WM_GETFONT} 0 0 $1
  SendMessage $DeleteAppDataCheckbox ${WM_SETFONT} $1 1
FunctionEnd

Function un.ReadDeleteAppData
  ${NSD_GetState} $DeleteAppDataCheckbox $DeleteAppData
FunctionEnd

!macro RemoveShortcut PATH
  !insertmacro IsShortcutTarget "${PATH}" "$INSTDIR\${EXE}"
  Pop $0
  ${If} $0 = 1
    !insertmacro UnpinShortcut "${PATH}"
    Delete "${PATH}"
  ${EndIf}
!macroend

Section Uninstall
  !insertmacro CloseDesktop
  !insertmacro NSIS_HOOK_PREUNINSTALL

  Delete "$INSTDIR\${EXE}"
  Delete "$INSTDIR\pg-service.exe"
  Delete "$INSTDIR\proxybox.exe"
  Delete "$INSTDIR\sing-box.exe"
  Delete "$INSTDIR\binaries\LICENSE-sing-box.txt"
  Delete "$INSTDIR\binaries\LICENSE-browser-icons.txt"
  Delete "$INSTDIR\binaries\notification-logo.png"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR\binaries"
  RMDir "$INSTDIR"
  DeleteRegKey HKLM "${UNINSTKEY}"

  ${If} $UpdateMode != 1
    !insertmacro DeleteAppUserModelId
    !insertmacro RemoveShortcut "$SMPROGRAMS\${PRODUCTNAME}.lnk"
    !insertmacro RemoveShortcut "$DESKTOP\${PRODUCTNAME}.lnk"
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${PRODUCTNAME}"
    ${If} $DeleteAppData = ${BST_CHECKED}
      DeleteRegKey HKLM "${INSTALLKEY}"
      DeleteRegValue HKCU "${INSTALLKEY}" "Installer Language"
      SetShellVarContext current
      RMDir /r "$APPDATA\${BUNDLEID}"
      RMDir /r "$LOCALAPPDATA\${BUNDLEID}"
    ${EndIf}
  ${EndIf}

  ${If} $PassiveMode = 1
  ${OrIf} $UpdateMode = 1
    SetAutoClose true
  ${EndIf}
SectionEnd
