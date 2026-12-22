; ZCode Rune per-user Windows installer (NSIS / MUI2)
; Build with:
;   makensis -DAPP_VERSION=0.1.0 -DSOURCE_DIR=... -DOUT_FILE=... -DICON_ICO=... packaging/installer.nsi
Unicode true
!include "MUI2.nsh"

!ifndef APP_VERSION
  !define APP_VERSION "0.1.0"
!endif
!ifndef SOURCE_DIR
  !define SOURCE_DIR "."
!endif
!ifndef OUT_FILE
  !define OUT_FILE "ZCode-Rune-${APP_VERSION}-x64-setup.exe"
!endif
!ifndef ICON_ICO
  !define ICON_ICO "packaging/icons/zcode-rune.ico"
!endif

!define APP_NAME "ZCode Rune"
!define APP_EXE "zcode-rune.exe"
!define UNINSTALL_EXE "Uninstall.exe"
!define REG_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\ZCodeRune"
!define REG_SCHEME "Software\Classes\zcode-rune"

Name "${APP_NAME}"
OutFile "${OUT_FILE}"
InstallDir "$LOCALAPPDATA\Programs\ZCode Rune"
InstallDirRegKey HKCU "${REG_KEY}" "InstallLocation"
RequestExecutionLevel user
SetCompressor /SOLID lzma
ShowInstDetails show
ShowUnInstDetails show

VIProductVersion "${APP_VERSION}.0"
VIAddVersionKey "ProductName" "${APP_NAME}"
VIAddVersionKey "ProductVersion" "${APP_VERSION}"
VIAddVersionKey "FileDescription" "${APP_NAME} installer"
VIAddVersionKey "FileVersion" "${APP_VERSION}"
VIAddVersionKey "LegalCopyright" "zcode-rune contributors (MIT)"

!define MUI_ICON "${ICON_ICO}"
!define MUI_UNICON "${ICON_ICO}"
!define MUI_ABORTWARNING

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Section "ZCode Rune" SEC01
  SetShellVarContext current
  SetOutPath "$INSTDIR"
  SetOverwrite on
  File "${SOURCE_DIR}/zcode-rune.exe"
  File "${SOURCE_DIR}/node.exe"
!ifndef SKIP_OFFICE_ENGINE
  File "${SOURCE_DIR}/zcode-office-engine.exe"
!endif
  SetOutPath "$INSTDIR\licenses"
  File /r "${SOURCE_DIR}/licenses/*"
  SetOutPath "$INSTDIR"
  WriteUninstaller "$INSTDIR\${UNINSTALL_EXE}"

  ; zcode-rune:// URL protocol (current user only)
  WriteRegStr HKCU "${REG_SCHEME}" "" "URL:ZCode Rune Protocol"
  WriteRegStr HKCU "${REG_SCHEME}" "URL Protocol" ""
  WriteRegStr HKCU "${REG_SCHEME}\DefaultIcon" "" "$INSTDIR\${APP_EXE},0"
  WriteRegStr HKCU "${REG_SCHEME}\shell\open\command" "" '"$INSTDIR\${APP_EXE}" "%1"'

  ; Add/Remove Programs entry (per-user)
  WriteRegStr HKCU "${REG_KEY}" "DisplayName" "${APP_NAME}"
  WriteRegStr HKCU "${REG_KEY}" "DisplayVersion" "${APP_VERSION}"
  WriteRegStr HKCU "${REG_KEY}" "Publisher" "zcode-rune contributors"
  WriteRegStr HKCU "${REG_KEY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${REG_KEY}" "DisplayIcon" "$INSTDIR\${APP_EXE},0"
  WriteRegStr HKCU "${REG_KEY}" "UninstallString" '"$INSTDIR\${UNINSTALL_EXE}"'
  WriteRegDWORD HKCU "${REG_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${REG_KEY}" "NoRepair" 1

  ; Shortcuts
  CreateShortcut "$DESKTOP\ZCode Rune.lnk" "$INSTDIR\${APP_EXE}"
  CreateDirectory "$SMPROGRAMS\ZCode Rune"
  CreateShortcut "$SMPROGRAMS\ZCode Rune\ZCode Rune.lnk" "$INSTDIR\${APP_EXE}"
  CreateShortcut "$SMPROGRAMS\ZCode Rune\Uninstall ZCode Rune.lnk" "$INSTDIR\${UNINSTALL_EXE}"
SectionEnd

Section "Uninstall"
  SetShellVarContext current
  Delete "$DESKTOP\ZCode Rune.lnk"
  Delete "$SMPROGRAMS\ZCode Rune\ZCode Rune.lnk"
  Delete "$SMPROGRAMS\ZCode Rune\Uninstall ZCode Rune.lnk"
  RMDir "$SMPROGRAMS\ZCode Rune"
  RMDir /r "$INSTDIR"
  DeleteRegKey HKCU "${REG_SCHEME}"
  DeleteRegKey HKCU "${REG_KEY}"
SectionEnd
