Unicode true
ManifestSupportedOS all
RequestExecutionLevel user
!include "MUI2.nsh"
!include "LogicLib.nsh"
!include "x64.nsh"
!include "FileFunc.nsh"
!include "WinVer.nsh"
!define APP "LLM Installer"
!define UNKEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\LLMInstaller"
!define WVKEY "SOFTWARE\Microsoft\EdgeUpdate\Clients\{F3017226-FE2A-4295-8BDF-00C3A9A7E4C5}"
!define MUI_ICON "..\..\assets\icon.ico"
!define MUI_UNICON "..\..\assets\icon.ico"
Name "${APP}"
OutFile "${OUTPUT}"
InstallDir "$LOCALAPPDATA\Programs\${APP}"
!ifndef SELFTEST
InstallDirRegKey HKCU "${UNKEY}" "InstallLocation"
!endif
SetCompressor /SOLID lzma
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${APP}"
VIAddVersionKey "FileDescription" "${APP} Setup (Windows x64)"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "LLM Installer"
!define MUI_ABORTWARNING
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_RUN "$INSTDIR\${APP}.exe"
!define MUI_FINISHPAGE_SHOWREADME
!define MUI_FINISHPAGE_SHOWREADME_TEXT "$(DesktopLabel)"
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION CreateDesktop
!define MUI_FINISHPAGE_SHOWREADME_NOTCHECKED
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"
!insertmacro MUI_LANGUAGE "Russian"
!insertmacro MUI_LANGUAGE "French"
!insertmacro MUI_LANGUAGE "German"
!insertmacro MUI_LANGUAGE "Spanish"
!insertmacro MUI_LANGUAGE "PortugueseBR"
!insertmacro MUI_LANGUAGE "Italian"
!insertmacro MUI_LANGUAGE "Japanese"
!insertmacro MUI_LANGUAGE "Korean"
!insertmacro MUI_LANGUAGE "SimpChinese"

LangString DesktopLabel ${LANG_ENGLISH} "Create a desktop shortcut"
LangString DesktopLabel ${LANG_RUSSIAN} "Создать ярлык на рабочем столе"
LangString DesktopLabel ${LANG_FRENCH} "Créer un raccourci sur le bureau"
LangString DesktopLabel ${LANG_GERMAN} "Desktopverknüpfung erstellen"
LangString DesktopLabel ${LANG_SPANISH} "Crear un acceso directo en el escritorio"
LangString DesktopLabel ${LANG_PORTUGUESEBR} "Criar atalho na área de trabalho"
LangString DesktopLabel ${LANG_ITALIAN} "Crea un collegamento sul desktop"
LangString DesktopLabel ${LANG_JAPANESE} "デスクトップにショートカットを作成"
LangString DesktopLabel ${LANG_KOREAN} "바탕 화면에 바로 가기 만들기"
LangString DesktopLabel ${LANG_SIMPCHINESE} "创建桌面快捷方式"
Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_ICONSTOP "Windows x64" /SD IDOK
    Abort
  ${EndIf}
  ${IfNot} ${AtLeastWin10}
    MessageBox MB_ICONSTOP "Windows 10 / 11" /SD IDOK
    Abort
  ${EndIf}
  SetShellVarContext current
FunctionEnd

Function CreateDesktop
!ifndef SELFTEST
  ReadRegStr $0 HKCU "${UNKEY}" "DesktopLink"
  StrCmp $0 "main" newshortcut
  StrCmp $0 "x64" alternate
  IfFileExists "$DESKTOP\${APP}.lnk" 0 newshortcut
  IfFileExists "$DESKTOP\${APP} (x64).lnk" done
  alternate:
    CreateShortcut "$DESKTOP\${APP} (x64).lnk" "$INSTDIR\${APP}.exe"
    WriteRegStr HKCU "${UNKEY}" "DesktopLink" "x64"
    Return
  newshortcut:
    CreateShortcut "$DESKTOP\${APP}.lnk" "$INSTDIR\${APP}.exe"
    WriteRegStr HKCU "${UNKEY}" "DesktopLink" "main"
  done:
!endif
FunctionEnd

!ifndef SELFTEST
Function WebView
  SetRegView 32
  ReadRegStr $0 HKLM "${WVKEY}" "pv"
  ${If} $0 == ""
  ${OrIf} $0 == "0.0.0.0"
    ReadRegStr $0 HKCU "${WVKEY}" "pv"
  ${EndIf}
  ${If} $0 == ""
  ${OrIf} $0 == "0.0.0.0"
    InitPluginsDir
    File "/oname=$PLUGINSDIR\WebViewSetup.exe" "${WEBVIEW}"
    DetailPrint "Microsoft Edge WebView2 Runtime"
    ExecWait '"$PLUGINSDIR\WebViewSetup.exe" /silent /install' $1
    ${If} $1 != 0
      MessageBox MB_ICONSTOP "Microsoft Edge WebView2 Runtime ($1)$\r$\nhttps://developer.microsoft.com/microsoft-edge/webview2/" /SD IDOK
      Abort
    ${EndIf}
  ${EndIf}
FunctionEnd
!endif

Section
!ifndef SELFTEST
  Call WebView
!endif
  SetOutPath "$INSTDIR"
  File "/oname=LLM Installer.exe" "${APPFILE}"
  WriteUninstaller "$INSTDIR\Uninstall LLM Installer.exe"
!ifndef SELFTEST
  CreateShortcut "$SMPROGRAMS\${APP}.lnk" "$INSTDIR\${APP}.exe"
  WriteRegStr HKCU "${UNKEY}" "DisplayName" "${APP}"
  WriteRegStr HKCU "${UNKEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNKEY}" "DisplayIcon" "$INSTDIR\${APP}.exe"
  WriteRegStr HKCU "${UNKEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${UNKEY}" "UninstallString" '"$INSTDIR\Uninstall LLM Installer.exe"'
  WriteRegDWORD HKCU "${UNKEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNKEY}" "NoRepair" 1
  ${GetSize} "$INSTDIR" "/M=*.exe /S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${UNKEY}" "EstimatedSize" "$0"
!endif
SectionEnd

Section "Uninstall"
  SetShellVarContext current
  SetRegView 32
  ClearErrors
  Delete "$INSTDIR\${APP}.exe"
  IfErrors 0 removed
    MessageBox MB_ICONSTOP "${APP}.exe" /SD IDOK
    Abort
  removed:
!ifndef SELFTEST
  ReadRegStr $0 HKCU "${UNKEY}" "InstallLocation"
  ${If} $0 == "$INSTDIR"
    Delete "$SMPROGRAMS\${APP}.lnk"
    ReadRegStr $1 HKCU "${UNKEY}" "DesktopLink"
    ${If} $1 == "main"
      Delete "$DESKTOP\${APP}.lnk"
    ${ElseIf} $1 == "x64"
      Delete "$DESKTOP\${APP} (x64).lnk"
    ${EndIf}
    DeleteRegKey HKCU "${UNKEY}"
  ${EndIf}
!endif
  Delete "$INSTDIR\Uninstall LLM Installer.exe"
  RMDir "$INSTDIR"
SectionEnd
