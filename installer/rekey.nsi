; Rekey's setup program: a per-user install with no admin prompt.
;
; installer/build.ps1 passes VERSION, STAGE (the folder with the files to install), ICON,
; WIZARD (the finish page's bitmap), OUTFILE, and UPGRADE_CODE. A test build also passes
; NAME, INSTANCE, and DATA_DIR, so it never touches the user's own Rekey, its startup
; entry, or its files.
;
; Command line: /S installs silently. /AUTOSTART turns Start with Windows on in a silent
; install, and /RELAUNCH starts Rekey after one. /D=<folder> picks the folder and must come
; last. The uninstaller takes /S and /DELETEDATA.

Unicode true
ManifestDPIAware true
SetCompressor /SOLID lzma
RequestExecutionLevel user

!include MUI2.nsh
!include LogicLib.nsh
!include FileFunc.nsh

!ifndef NAME
  !define NAME "Rekey"
!endif
!ifndef INSTANCE
  !define INSTANCE "default"
!endif

; The same names rekey-core's ipc.rs and rekey-settings' autostart.rs give an instance.
!if "${INSTANCE}" == "default"
  !define RUN_VALUE "rekey"
  !define CONFIG_DIR "$APPDATA\rekey"
  !define LOCAL_DIR "$LOCALAPPDATA\rekey"
!else
  !ifndef DATA_DIR
    !error "A named instance needs DATA_DIR, so it keeps off the user's own files"
  !endif
  !define RUN_VALUE "rekey.${INSTANCE}"
  !define CONFIG_DIR "${DATA_DIR}"
  !define LOCAL_DIR "${DATA_DIR}"
!endif
!define DAEMON_CLASS "rekey.daemon.${INSTANCE}"
!define SETTINGS_CLASS "rekey.settings.${INSTANCE}"
!define RUN_KEY "Software\Microsoft\Windows\CurrentVersion\Run"
!define APPROVED_KEY "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"
!define UNINSTALL_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${NAME}"
; rekey.exe's updater reads InstallKind and InstallDir here to pick the asset to run.
!define INSTALL_KEY "Software\${NAME}"
!define URL "https://github.com/uvw/rekey"

Name "${NAME}"
OutFile "${OUTFILE}"
InstallDir "$LOCALAPPDATA\Programs\${NAME}"
InstallDirRegKey HKCU "${UNINSTALL_KEY}" "InstallLocation"
BrandingText "${NAME} ${VERSION}"

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${NAME}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "FileDescription" "${NAME} Setup"
VIAddVersionKey "CompanyName" "Max Kostovetski"
VIAddVersionKey "LegalCopyright" "Copyright (c) 2026 Max Kostovetski"

Var Upgrade
Var WasRunning
Var Autostart
Var Relaunch
Var DeleteData
Var DeleteDataBox

!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_WELCOMEFINISHPAGE_BITMAP "${WIZARD}"

!define MUI_PAGE_CUSTOMFUNCTION_SHOW DirectoryShow
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN
!define MUI_FINISHPAGE_RUN_TEXT "Start ${NAME} now"
!define MUI_FINISHPAGE_RUN_FUNCTION Launch
; The second checkbox MUI2 offers is meant for a readme; FinishLeave reads it instead.
!define MUI_FINISHPAGE_SHOWREADME
!define MUI_FINISHPAGE_SHOWREADME_TEXT "Start ${NAME} with Windows"
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION Nothing
!define MUI_PAGE_CUSTOMFUNCTION_SHOW FinishShow
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE FinishLeave
!insertmacro MUI_PAGE_FINISH

UninstPage custom un.OptionsPage un.OptionsLeave
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"

; Quits a running Rekey, then waits until rekey.exe can be overwritten. The settings window
; is a second rekey.exe process, so it goes too. An elevated Rekey ignores WM_CLOSE from
; this unelevated process, so after five seconds the user quits it by hand. With no Rekey
; window there's nothing to wait for, and the wait would trip over an antivirus scan of a
; freshly installed rekey.exe.
!macro QUIT_REKEY un
  Function ${un}QuitRekey
    StrCpy $WasRunning 0
    StrCpy $3 0
    FindWindow $0 "${SETTINGS_CLASS}"
    ${If} $0 <> 0
      StrCpy $3 1
      SendMessage $0 ${WM_CLOSE} 0 0 /TIMEOUT=5000
    ${EndIf}
    FindWindow $0 "${DAEMON_CLASS}"
    ${If} $0 <> 0
      StrCpy $3 1
      StrCpy $WasRunning 1
      DetailPrint "Quitting ${NAME}"
      SendMessage $0 ${WM_CLOSE} 0 0 /TIMEOUT=5000
    ${EndIf}
    ${If} $3 = 0
    ${OrIfNot} ${FileExists} "$INSTDIR\rekey.exe"
      Return
    ${EndIf}
    StrCpy $1 0
    ${Do}
      ClearErrors
      FileOpen $2 "$INSTDIR\rekey.exe" a
      ${IfNot} ${Errors}
        FileClose $2
        Return
      ${EndIf}
      IntOp $1 $1 + 1
      ${If} $1 >= 50
        MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION \
          "${NAME} is still running. Quit it from its tray menu, then select Retry." \
          /SD IDCANCEL IDRETRY retry
        Abort "${NAME} is still running."
        retry:
        StrCpy $1 0
      ${EndIf}
      Sleep 100
    ${Loop}
  FunctionEnd
!macroend
!insertmacro QUIT_REKEY ""
!insertmacro QUIT_REKEY "un."

; Sets $0 to 1 when the Run value starts this copy.
!macro AUTOSTART_IS_OURS un
  Function ${un}AutostartIsOurs
    ReadRegStr $1 HKCU "${RUN_KEY}" "${RUN_VALUE}"
    StrCpy $0 0
    ${If} $1 == '"$INSTDIR\rekey.exe"'
    ${OrIf} $1 == "$INSTDIR\rekey.exe"
      StrCpy $0 1
    ${EndIf}
  FunctionEnd
!macroend
!insertmacro AUTOSTART_IS_OURS ""
!insertmacro AUTOSTART_IS_OURS "un."

; Removes the Run value only when it starts this copy, so a portable copy keeps its own.
!macro REMOVE_AUTOSTART un
  Function ${un}RemoveAutostart
    Call ${un}AutostartIsOurs
    ${If} $0 = 1
      DeleteRegValue HKCU "${RUN_KEY}" "${RUN_VALUE}"
      DeleteRegValue HKCU "${APPROVED_KEY}" "${RUN_VALUE}"
    ${EndIf}
  FunctionEnd
!macroend
!insertmacro REMOVE_AUTOSTART ""
!insertmacro REMOVE_AUTOSTART "un."

Function .onInit
  ; Two installs in one folder would fight over the files and the uninstall entry.
  System::Call 'msi::MsiEnumRelatedProductsW(w "{${UPGRADE_CODE}}", i 0, i 0, w .r1) i .r0'
  ${If} $0 = 0
    MessageBox MB_ICONSTOP \
      "${NAME} is already installed from its MSI package. Uninstall it in Settings > Apps first." \
      /SD IDOK
    Abort
  ${EndIf}
  ReadRegStr $0 HKCU "${UNINSTALL_KEY}" "InstallLocation"
  ${If} $0 != ""
    StrCpy $Upgrade 1
  ${EndIf}
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/AUTOSTART" $1
  ${IfNot} ${Errors}
    StrCpy $Autostart 1
  ${EndIf}
  ClearErrors
  ${GetOptions} $0 "/RELAUNCH" $1
  ${IfNot} ${Errors}
    StrCpy $Relaunch 1
  ${EndIf}
FunctionEnd

; An update keeps the folder it found, since the Run value and the shortcut point there.
Function DirectoryShow
  ${If} $Upgrade = 1
    EnableWindow $mui.DirectoryPage.Directory 0
    EnableWindow $mui.DirectoryPage.BrowseButton 0
  ${EndIf}
FunctionEnd

Section
  SetOutPath "$INSTDIR"
  Call QuitRekey
  File "${STAGE}\rekey.exe"
  File "${STAGE}\WebView2Loader.dll"
  File "${STAGE}\LICENSE"
  File "${STAGE}\README.md"
  File "${STAGE}\third-party-notices.md"
  WriteUninstaller "$INSTDIR\uninstall.exe"

  CreateShortcut "$SMPROGRAMS\${NAME}.lnk" "$INSTDIR\rekey.exe"

  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayName" "${NAME}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "DisplayIcon" '"$INSTDIR\rekey.exe"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "Publisher" "Max Kostovetski"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "URLInfoAbout" "${URL}"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${UNINSTALL_KEY}" "EstimatedSize" $0
  WriteRegStr HKCU "${INSTALL_KEY}" "InstallKind" "setup"
  WriteRegStr HKCU "${INSTALL_KEY}" "InstallDir" "$INSTDIR"

  ${If} ${Silent}
  ${AndIf} $Autostart = 1
    Call EnableAutostart
  ${EndIf}
SectionEnd

; A silent update starts Rekey again if it quit one or /RELAUNCH asks for it.
Function .onInstSuccess
  ${IfNot} ${Silent}
    Return
  ${EndIf}
  ${If} $WasRunning = 1
  ${OrIf} $Relaunch = 1
    Call Launch
  ${EndIf}
FunctionEnd

; A failed install, including the abort when Rekey won't quit, starts the copy that was
; there before, so the keyboard isn't left without Rekey. An abort happens before any
; file is replaced.
Function .onInstFailed
  ${If} $WasRunning = 1
  ${OrIf} $Relaunch = 1
    Call Launch
  ${EndIf}
FunctionEnd

Function Launch
  ; A Rekey that never quit is still running, and a second start would only open its
  ; settings.
  FindWindow $0 "${DAEMON_CLASS}"
  ${If} $0 <> 0
  ${OrIfNot} ${FileExists} "$INSTDIR\rekey.exe"
    Return
  ${EndIf}
  !if "${INSTANCE}" != "default"
    System::Call 'kernel32::SetEnvironmentVariable(w "REKEY_INSTANCE", w "${INSTANCE}")'
    System::Call 'kernel32::SetEnvironmentVariable(w "REKEY_DATA_DIR", w "${DATA_DIR}")'
  !endif
  Exec '"$INSTDIR\rekey.exe"'
FunctionEnd

; The value the settings switch writes: the quoted path, with Task Manager's off marker
; cleared.
Function EnableAutostart
  WriteRegStr HKCU "${RUN_KEY}" "${RUN_VALUE}" '"$INSTDIR\rekey.exe"'
  DeleteRegValue HKCU "${APPROVED_KEY}" "${RUN_VALUE}"
FunctionEnd

Function Nothing
FunctionEnd

; The box starts checked on a new install and shows the current state on an update.
Function FinishShow
  ${If} $Upgrade = 1
    Call AutostartIsOurs
    ${NSD_SetState} $mui.FinishPage.ShowReadme $0
  ${EndIf}
FunctionEnd

Function FinishLeave
  ${NSD_GetState} $mui.FinishPage.ShowReadme $0
  ${If} $0 = ${BST_CHECKED}
    Call EnableAutostart
  ${Else}
    Call RemoveAutostart
  ${EndIf}
FunctionEnd

Function un.onInit
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/DELETEDATA" $1
  ${IfNot} ${Errors}
    StrCpy $DeleteData 1
  ${EndIf}
FunctionEnd

Function un.OptionsPage
  !insertmacro MUI_HEADER_TEXT "Uninstall ${NAME}" "Remove ${NAME} from this computer."
  nsDialogs::Create 1018
  Pop $0
  ${NSD_CreateLabel} 0 0 100% 20u "Uninstalling quits ${NAME} and deletes it from $INSTDIR."
  Pop $0
  ${NSD_CreateCheckbox} 0 30u 100% 10u "Also delete my settings and log"
  Pop $DeleteDataBox
  ${NSD_CreateLabel} 12u 42u -12u 20u "${CONFIG_DIR} and ${LOCAL_DIR}"
  Pop $0
  GetDlgItem $0 $HWNDPARENT 1
  SendMessage $0 ${WM_SETTEXT} 0 "STR:$(^UninstallBtn)"
  nsDialogs::Show
FunctionEnd

Function un.OptionsLeave
  ${NSD_GetState} $DeleteDataBox $0
  ${If} $0 = ${BST_CHECKED}
    StrCpy $DeleteData 1
  ${EndIf}
FunctionEnd

Section Uninstall
  Call un.QuitRekey
  Delete "$INSTDIR\rekey.exe"
  Delete "$INSTDIR\WebView2Loader.dll"
  Delete "$INSTDIR\LICENSE"
  Delete "$INSTDIR\README.md"
  Delete "$INSTDIR\third-party-notices.md"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${NAME}.lnk"

  Call un.RemoveAutostart

  DeleteRegKey HKCU "${UNINSTALL_KEY}"
  DeleteRegKey HKCU "${INSTALL_KEY}"

  ${If} $DeleteData = 1
    RMDir /r "${CONFIG_DIR}"
    RMDir /r "${LOCAL_DIR}"
  ${EndIf}
SectionEnd
