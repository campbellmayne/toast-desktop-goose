; Toast installer (per-user, no admin rights needed)
Unicode true
!include "MUI2.nsh"

!ifndef VERSION
  !define VERSION "1.2.0"
!endif
!ifndef EXE
  !define EXE "..\target\x86_64-pc-windows-gnu\release\toast.exe"
!endif

Name "Toast the Desktop Goose"
OutFile "ToastSetup.exe"
InstallDir "$LOCALAPPDATA\Programs\Toast"
InstallDirRegKey HKCU "Software\Toast" "InstallDir"
RequestExecutionLevel user
SetCompressor /SOLID lzma
BrandingText "Toast ${VERSION}"

VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Toast"
VIAddVersionKey "FileDescription" "Toast desktop goose installer"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" "MIT licence"

!define MUI_ICON "..\assets\toast.ico"
!define MUI_UNICON "..\assets\toast.ico"
!define MUI_WELCOMEPAGE_TITLE "Meet Toast"
!define MUI_WELCOMEPAGE_TEXT "Toast is a small pixel-art goose who lives on your desktop.$\r$\n$\r$\nEvery pomodoro focus session you finish grows a tomato. Feed them to Toast to keep him happy. Ignore him and he gets grumpy...$\r$\n$\r$\nClick Next to continue."
!define MUI_FINISHPAGE_RUN "$INSTDIR\toast.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Let Toast out now"

!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_COMPONENTS
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

!define UNINST_KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Toast"

Section "Toast (required)" SecMain
  SectionIn RO
  ; close a running Toast so the exe can be replaced: politely first, so he saves
  nsExec::Exec 'taskkill /IM toast.exe'
  Sleep 1500
  nsExec::Exec 'taskkill /IM toast.exe /F'
  Sleep 300
  SetOutPath "$INSTDIR"
  File "/oname=toast.exe" "${EXE}"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  WriteRegStr HKCU "Software\Toast" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayName" "Toast the Desktop Goose"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${UNINST_KEY}" "Publisher" "Toast"
  WriteRegStr HKCU "${UNINST_KEY}" "DisplayIcon" "$INSTDIR\toast.exe"
  WriteRegStr HKCU "${UNINST_KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINST_KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "NoRepair" 1
  WriteRegDWORD HKCU "${UNINST_KEY}" "EstimatedSize" 600
  CreateShortCut "$SMPROGRAMS\Toast.lnk" "$INSTDIR\toast.exe"
SectionEnd

Section "Start Toast with Windows" SecAuto
  WriteRegStr HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Toast" '"$INSTDIR\toast.exe"'
SectionEnd

Section /o "Desktop shortcut" SecDesk
  CreateShortCut "$DESKTOP\Toast.lnk" "$INSTDIR\toast.exe"
SectionEnd

!insertmacro MUI_FUNCTION_DESCRIPTION_BEGIN
  !insertmacro MUI_DESCRIPTION_TEXT ${SecMain} "Toast himself (under 1 MB)."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecAuto} "Toast waddles in every time you log in. You can change this later from his menu."
  !insertmacro MUI_DESCRIPTION_TEXT ${SecDesk} "Put a Toast shortcut on your desktop."
!insertmacro MUI_FUNCTION_DESCRIPTION_END

Section "Uninstall"
  nsExec::Exec 'taskkill /IM toast.exe'
  Sleep 1500
  nsExec::Exec 'taskkill /IM toast.exe /F'
  Sleep 300
  Delete "$INSTDIR\toast.exe"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\Toast.lnk"
  Delete "$DESKTOP\Toast.lnk"
  DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "Toast"
  DeleteRegKey HKCU "${UNINST_KEY}"
  DeleteRegKey HKCU "Software\Toast"
  ; Toast's save (in %APPDATA%\Toast) is kept so he remembers you if you reinstall.
SectionEnd
