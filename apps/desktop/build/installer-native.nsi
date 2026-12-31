Unicode true
!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "x64.nsh"
!include "FileFunc.nsh"
Name "${PRODUCT_NAME}"
VIProductVersion "${FILE_VERSION}"
VIAddVersionKey /LANG=1033 "ProductName" "${PRODUCT_NAME}"
VIAddVersionKey /LANG=1033 "CompanyName" "Moonshot AI"
VIAddVersionKey /LANG=1033 "FileDescription" "${PRODUCT_NAME} Installer"
VIAddVersionKey /LANG=1033 "FileVersion" "${APP_VERSION}"
VIAddVersionKey /LANG=1033 "ProductVersion" "${APP_VERSION}"
OutFile "${INSTALLER}"
InstallDir "$LOCALAPPDATA\Programs\${APP_ID}.native"
InstallDirRegKey HKCU "Software\${APP_ID}.native" "InstallLocation"
RequestExecutionLevel user
SetCompressor /SOLID lzma
Icon "${PAYLOAD}\build\icon.ico"
UninstallIcon "${PAYLOAD}\build\icon.ico"
Var installMode
Var updateParent
Var runAfterInstall
!define APP_EXECUTABLE_FILENAME "${EXECUTABLE}"
!ifdef PROTOCOL
  !define KIMI_PROTOCOL_REGISTRY_KEY "Software\Classes\${PROTOCOL}"
  !define KIMI_PROTOCOL_DESCRIPTION "URL:${PRODUCT_NAME} Protocol"
  !include "protocol-registration.nsh"
!endif
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "SimpChinese"
LangString NeedX64 ${LANG_ENGLISH} "This installer requires 64-bit Windows."
LangString NeedX64 ${LANG_SIMPCHINESE} "此安装程序需要 64 位 Windows。"
LangString CloseRunning ${LANG_ENGLISH} "Close ${PRODUCT_NAME} before continuing, then choose Retry."
LangString CloseRunning ${LANG_SIMPCHINESE} "请关闭 ${PRODUCT_NAME} 后点击重试。"
LangString WebviewFailed ${LANG_ENGLISH} "Microsoft Edge WebView2 installation failed. Connect to the Internet and run this installer again."
LangString WebviewFailed ${LANG_SIMPCHINESE} "Microsoft Edge WebView2 安装失败。请连接互联网后重新运行安装程序。"
LangString RestoreFailed ${LANG_ENGLISH} "Could not restore lid-close power settings. Turn off Keep awake when lid is closed before uninstalling."
LangString RestoreFailed ${LANG_SIMPCHINESE} "无法还原合盖电源设置。请关闭合盖保持唤醒后再卸载。"
Function .onInit
  !ifdef UNINSTALLER_OUTPUT
    WriteUninstaller "${UNINSTALLER_OUTPUT}"
    SetErrorLevel 0
    Quit
  !endif
  ${IfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONSTOP "$(NeedX64)"
    Abort
  ${EndIf}
  StrCpy $installMode "current"
  SetShellVarContext current
  SetRegView 64
FunctionEnd

Section "Install"
  ${GetParameters} $1
  ${GetOptions} $1 "/WAITPID=" $updateParent
  ${GetOptions} $1 "/RUNAFTER=" $runAfterInstall
  ${If} $updateParent != ""
    System::Call 'kernel32::OpenProcess(i 0x100000, i 0, i $updateParent) p.r0'
    ${If} $0 != 0
      System::Call 'kernel32::WaitForSingleObject(p r0, i 60000) i.r1'
      System::Call 'kernel32::CloseHandle(p r0)'
      ${If} $1 != 0
        SetErrorLevel 1
        Abort
      ${EndIf}
    ${EndIf}
  ${EndIf}
  waitForRunning:
  IfFileExists "$INSTDIR\${EXECUTABLE}" 0 readyToInstall
  System::Call 'kernel32::CreateFileW(w "$INSTDIR\${EXECUTABLE}", i 0x40000000, i 0, p 0, i 3, i 0, p 0) p.r0'
  ${If} $0 == -1
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(CloseRunning)" /SD IDCANCEL IDRETRY waitForRunning
    SetErrorLevel 1
    Abort
  ${EndIf}
  System::Call 'kernel32::CloseHandle(p r0)'
  readyToInstall:
  SetOutPath "$INSTDIR"
  File /r "${PAYLOAD}\*"
  ReadRegStr $0 HKCU "Software\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}" "pv"
  ${If} $0 == ""
    ReadRegStr $0 HKLM "Software\WOW6432Node\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}" "pv"
  ${EndIf}
  ${If} $0 == ""
    ExecWait '"$INSTDIR\native\MicrosoftEdgeWebview2Setup.exe" /silent /install' $0
    ${If} $0 != 0
    ${AndIf} $0 != 3010
      MessageBox MB_OK|MB_ICONSTOP "$(WebviewFailed)"
      SetErrorLevel 1
      Abort
    ${EndIf}
  ${EndIf}
  !ifdef PROTOCOL
    !insertmacro installKimiProtocol
  !endif
  CreateShortcut "$SMPROGRAMS\${PRODUCT_NAME}.lnk" "$INSTDIR\${EXECUTABLE}"
  WriteRegStr HKCU "Software\${APP_ID}.native" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_ID}.native" "DisplayName" "${PRODUCT_NAME} (Native)"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_ID}.native" "DisplayVersion" "${APP_VERSION}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_ID}.native" "DisplayIcon" "$INSTDIR\${EXECUTABLE}"
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_ID}.native" "UninstallString" '$"$INSTDIR\Uninstall.exe$"'
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_ID}.native" "NoModify" 1
  WriteRegDWORD HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_ID}.native" "NoRepair" 1
  ${If} $runAfterInstall == "1"
    Exec '"$INSTDIR\${EXECUTABLE}"'
  ${EndIf}
SectionEnd

Section "Uninstall"
  waitForUninstall:
  IfFileExists "$INSTDIR\${EXECUTABLE}" 0 readyToUninstall
  System::Call 'kernel32::CreateFileW(w "$INSTDIR\${EXECUTABLE}", i 0x40000000, i 0, p 0, i 3, i 0, p 0) p.r0'
  ${If} $0 == -1
    MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "$(CloseRunning)" /SD IDCANCEL IDRETRY waitForUninstall
    SetErrorLevel 1
    Abort
  ${EndIf}
  System::Call 'kernel32::CloseHandle(p r0)'
  readyToUninstall:
  SetShellVarContext current
  SetRegView 64
  StrCpy $installMode "current"
  ExecWait '"$INSTDIR\${EXECUTABLE}" --restore-lid-sleep-on-uninstall' $0
  ${If} $0 != 0
    MessageBox MB_OK|MB_ICONEXCLAMATION "$(RestoreFailed)"
    SetErrorLevel 1
    Abort
  ${EndIf}
  !ifdef PROTOCOL
    !insertmacro uninstallKimiProtocol
  !endif
  !include "${DELETE_MANIFEST}"
  Delete "$SMPROGRAMS\${PRODUCT_NAME}.lnk"
  DeleteRegKey HKCU "Software\Microsoft\Windows\CurrentVersion\Uninstall\${APP_ID}.native"
  DeleteRegKey HKCU "Software\${APP_ID}.native"
  Delete "$INSTDIR\Uninstall.exe"
  RMDir "$INSTDIR"
SectionEnd
