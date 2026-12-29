; Per-user installer. Needs no administrator rights.
; makensis /DVERSION=0.1.0 /DBIN=<folder with the programs> /DOUT=<setup.exe> installer.nsi
Unicode true
!include "MUI2.nsh"
!include "x64.nsh"
!include "FileFunc.nsh"
Name "Travel Mode"
OutFile "${OUT}"
RequestExecutionLevel user
InstallDir "$LOCALAPPDATA\Programs\Travel Mode"
InstallDirRegKey HKCU "Software\TravelMode" "InstallDir"
SetCompressor /SOLID lzma
VIProductVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "Travel Mode"
VIAddVersionKey "FileDescription" "Travel Mode Setup"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "LegalCopyright" ""

!define KEY "Software\Microsoft\Windows\CurrentVersion\Uninstall\TravelMode"
!define MUI_FINISHPAGE_RUN "$INSTDIR\travelmode.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Start Travel Mode"
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Function .onInit
  ${IfNot} ${RunningX64}
    MessageBox MB_OK|MB_ICONSTOP "Travel Mode needs 64-bit Windows 11." /SD IDOK
    Abort
  ${EndIf}
FunctionEnd

; The app updates itself with /S /UPDATE. Whatever happens, a copy runs afterwards.
Function StartAfterUpdate
  ${GetParameters} $R0
  ClearErrors
  ${GetOptions} $R0 "/UPDATE" $R1
  IfErrors done
  Exec '"$INSTDIR\travelmode.exe"'
  done:
FunctionEnd
Function .onInstSuccess
  Call StartAfterUpdate
FunctionEnd
Function .onInstFailed
  Call StartAfterUpdate
FunctionEnd

Section
  ; An upgrade restores the original settings and stops the running copy.
  IfFileExists "$INSTDIR\travelmode.exe" 0 +2
    ExecWait '"$INSTDIR\travelmode.exe" --quit' $0
  ; Windows holds the file for a moment after the program ends.
  ${If} ${FileExists} "$INSTDIR\travelmode.exe"
    ${For} $1 1 50
      ClearErrors
      FileOpen $2 "$INSTDIR\travelmode.exe" a
      ${IfNot} ${Errors}
        FileClose $2
        ${ExitFor}
      ${EndIf}
      Sleep 200
    ${Next}
  ${EndIf}
  SetOutPath "$INSTDIR"
  File "${BIN}\travelmode.exe"
  File "${BIN}\travelmode-settings.exe"
  File "..\docs\recovery.md"
  File "THIRD-PARTY-NOTICES.txt"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortcut "$SMPROGRAMS\Travel Mode.lnk" "$INSTDIR\travelmode.exe"
  WriteRegStr HKCU "Software\TravelMode" "InstallDir" "$INSTDIR"
  WriteRegStr HKCU "${KEY}" "DisplayName" "Travel Mode"
  WriteRegStr HKCU "${KEY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${KEY}" "DisplayIcon" "$INSTDIR\travelmode.exe"
  WriteRegStr HKCU "${KEY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${KEY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${KEY}" "NoModify" 1
  WriteRegDWORD HKCU "${KEY}" "NoRepair" 1
SectionEnd

Section "Uninstall"
  ; Never remove the program while it still holds someone's original settings.
  ExecWait '"$INSTDIR\travelmode.exe" --uninstall' $0
  ${If} $0 != 0
    MessageBox MB_YESNO|MB_ICONEXCLAMATION "Some of your original power settings could not be restored. Reconnect any display or adapter you removed and try again.$\n$\nRemove Travel Mode anyway?" /SD IDNO IDYES go
    SetErrorLevel 2
    Abort
    go:
  ${EndIf}
  RMDir /r "$LOCALAPPDATA\TravelMode\data\update"
  Delete "$LOCALAPPDATA\TravelMode\data\update.json*"
  Delete "$LOCALAPPDATA\TravelMode\data\apps.json"
  Delete "$LOCALAPPDATA\TravelMode\data\closed.json*"
  Delete "$LOCALAPPDATA\TravelMode\data\graphics.json"
  ; Windows holds the file for a moment after the program ends.
  ${For} $1 1 50
    ClearErrors
    Delete "$INSTDIR\travelmode.exe"
    ${IfNot} ${Errors}
      ${ExitFor}
    ${EndIf}
    Sleep 200
  ${Next}
  Delete "$INSTDIR\travelmode-settings.exe"
  Delete "$INSTDIR\recovery.md"
  Delete "$INSTDIR\THIRD-PARTY-NOTICES.txt"
  Delete "$INSTDIR\battery-test.txt"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\Travel Mode.lnk"
  DeleteRegKey HKCU "${KEY}"
  DeleteRegKey HKCU "Software\TravelMode"
  MessageBox MB_YESNO "Also delete your profiles and battery history?" /SD IDNO IDNO keep
  Delete "$LOCALAPPDATA\TravelMode\data\config.json*"
  Delete "$LOCALAPPDATA\TravelMode\data\state*.json*"
  Delete "$LOCALAPPDATA\TravelMode\data\usage.json*"
  Delete "$LOCALAPPDATA\TravelMode\data\samples.csv"
  RMDir "$LOCALAPPDATA\TravelMode\data"
  RMDir "$LOCALAPPDATA\TravelMode"
  keep:
SectionEnd
