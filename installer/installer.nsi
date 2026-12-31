; The installer. Build it with installer/build.sh, which passes VERSION, EXE and OUT.
;
; Installs for the person who runs it, without administrator rights, and starts the
; wallpaper. Running it again upgrades: it closes the running copy, replaces it and starts
; the new one. /S does the same without windows, but starts the wallpaper only if it was
; running. The uninstaller takes /S too.

Unicode true
Target amd64-unicode
SetCompressor /SOLID lzma
RequestExecutionLevel user
ManifestDPIAware true

!define NAME "WX-DynamicDesktop"
!define FILE "wx-dynamicdesktop.exe"
!define UNINSTALL "Software\Microsoft\Windows\CurrentVersion\Uninstall\${NAME}"
; These two are what src/startup.rs uses for "Start with Windows".
!define RUN "Software\Microsoft\Windows\CurrentVersion\Run"
!define APPROVED "Software\Microsoft\Windows\CurrentVersion\Explorer\StartupApproved\Run"

!include MUI2.nsh
!include LogicLib.nsh
!include WinVer.nsh
!include FileFunc.nsh

Name "${NAME}"
OutFile "${OUT}"
InstallDir "$LOCALAPPDATA\Programs\${NAME}"
BrandingText " "
AllowSkipFiles off
ShowInstDetails nevershow
ShowUninstDetails nevershow

VIProductVersion "${VERSION}.0"
VIAddVersionKey ProductName "${NAME}"
VIAddVersionKey FileDescription "${NAME} setup"
VIAddVersionKey FileVersion "${VERSION}"
VIAddVersionKey ProductVersion "${VERSION}"
VIAddVersionKey LegalCopyright ""

Var WasRunning

!define MUI_ICON "icon.ico"
!define MUI_UNICON "icon.ico"
!define MUI_WELCOMEFINISHPAGE_BITMAP "side.bmp"

!insertmacro MUI_PAGE_INSTFILES
!define MUI_FINISHPAGE_TITLE "${NAME} is installed"
!define MUI_FINISHPAGE_TEXT "The sky is now behind your desktop icons.$\r$\n$\r$\nIts settings are in the menu of the sun and cloud icon, next to the clock. Windows may keep it behind the ^ arrow there."
; The page has one spare checkbox, meant for a readme.
!define MUI_FINISHPAGE_SHOWREADME ""
!define MUI_FINISHPAGE_SHOWREADME_TEXT "Start with Windows"
!define MUI_FINISHPAGE_SHOWREADME_FUNCTION Nothing
!define MUI_PAGE_CUSTOMFUNCTION_SHOW ShowStartup
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE SaveStartup
!insertmacro MUI_PAGE_FINISH

!define MUI_UNCONFIRMPAGE_TEXT_TOP "This removes ${NAME} with its settings, and puts your own wallpaper and lock screen back."
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES

!insertmacro MUI_LANGUAGE "English"

; Closes every copy with a window of this class, wherever it was started from, and waits
; for it to be gone, because Windows locks the exe until then. Sets $WasRunning.
!macro CloseApp CLASS
  ${Do}
    FindWindow $0 "${CLASS}"
    ${If} $0 = 0
      ${Break}
    ${EndIf}
    StrCpy $WasRunning 1
    System::Call 'user32::GetWindowThreadProcessId(p r0, *i 0 r1)'
    ; 0x100000 is SYNCHRONIZE.
    System::Call 'kernel32::OpenProcess(i 0x100000, i 0, i r1) p .r2'
    System::Call 'user32::PostMessageW(p r0, i ${WM_CLOSE}, p 0, p 0)'
    ${If} $2 P<> 0
      System::Call 'kernel32::WaitForSingleObject(p r2, i 10000) i .r3'
      System::Call 'kernel32::CloseHandle(p r2)'
    ${Else}
      Sleep 2000
      StrCpy $3 0
      FindWindow $0 "${CLASS}"
      ${If} $0 <> 0
        StrCpy $3 1
      ${EndIf}
    ${EndIf}
    ${If} $3 <> 0
      MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "${NAME} is still running. Quit it from its icon next to the clock, then try again." /SD IDCANCEL IDRETRY +3
      SetErrorLevel 2
      Abort
    ${EndIf}
  ${Loop}
!macroend

Function .onInit
  ${IfNot} ${AtLeastWin10}
    MessageBox MB_OK|MB_ICONSTOP "${NAME} needs Windows 10 or 11." /SD IDOK
    SetErrorLevel 3
    Abort
  ${EndIf}
FunctionEnd

Section
  StrCpy $WasRunning 0
  !insertmacro CloseApp "WXDynamicDesktop"
  StrCpy $4 $WasRunning
  !insertmacro CloseApp "WXPreview"
  !insertmacro CloseApp "WXMeasure"

  SetOutPath $INSTDIR
  File "/oname=${FILE}" "${EXE}"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  ; What is started from here on must not hold on to the install folder.
  SetOutPath $PROFILE
  CreateShortcut "$SMPROGRAMS\${NAME}.lnk" "$INSTDIR\${FILE}"

  WriteRegStr HKCU "${UNINSTALL}" DisplayName "${NAME}"
  WriteRegStr HKCU "${UNINSTALL}" DisplayVersion "${VERSION}"
  WriteRegStr HKCU "${UNINSTALL}" DisplayIcon "$INSTDIR\${FILE}"
  WriteRegStr HKCU "${UNINSTALL}" InstallLocation "$INSTDIR"
  WriteRegStr HKCU "${UNINSTALL}" UninstallString '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${UNINSTALL}" QuietUninstallString '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${UNINSTALL}" NoModify 1
  WriteRegDWORD HKCU "${UNINSTALL}" NoRepair 1
  ${GetSize} "$INSTDIR" "/S=0K" $0 $1 $2
  WriteRegDWORD HKCU "${UNINSTALL}" EstimatedSize $0

  ; An earlier copy may be the one that starts with Windows. On or off stays as it was.
  ReadRegStr $0 HKCU "${RUN}" "${NAME}"
  ${If} $0 != ""
    WriteRegStr HKCU "${RUN}" "${NAME}" '"$INSTDIR\${FILE}"'
  ${EndIf}

  ${IfNot} ${Silent}
  ${OrIf} $4 = 1
    Exec '"$INSTDIR\${FILE}"'
  ${EndIf}
SectionEnd

Function Nothing
FunctionEnd

; Ticks the box if the app starts with Windows now. $5 remembers that.
Function ShowStartup
  StrCpy $5 ${BST_UNCHECKED}
  ReadRegStr $0 HKCU "${RUN}" "${NAME}"
  ${If} $0 != ""
    StrCpy $5 ${BST_CHECKED}
    ; Task Manager can switch the entry off: then the first byte here is odd.
    System::Alloc 64
    Pop $1
    ; 8 is RRF_RT_REG_BINARY, 0x80000001 is HKEY_CURRENT_USER.
    System::Call 'advapi32::RegGetValueW(p 0x80000001, w "${APPROVED}", w "${NAME}", i 8, p 0, p r1, *i 64) i .r2'
    ${If} $2 = 0
      System::Call '*$1(&i1 .r3)'
      IntOp $3 $3 & 1
      ${If} $3 = 1
        StrCpy $5 ${BST_UNCHECKED}
      ${EndIf}
    ${EndIf}
    System::Free $1
  ${EndIf}
  ${NSD_SetState} $mui.FinishPage.ShowReadme $5
FunctionEnd

Function SaveStartup
  ${NSD_GetState} $mui.FinishPage.ShowReadme $0
  ; Untouched means nothing to do: the tray menu may have changed it meanwhile.
  ${If} $0 <> $5
    ${If} $0 = ${BST_CHECKED}
      WriteRegStr HKCU "${RUN}" "${NAME}" '"$INSTDIR\${FILE}"'
    ${Else}
      DeleteRegValue HKCU "${RUN}" "${NAME}"
    ${EndIf}
    DeleteRegValue HKCU "${APPROVED}" "${NAME}"
  ${EndIf}
FunctionEnd

Section Uninstall
  !insertmacro CloseApp "WXDynamicDesktop"
  !insertmacro CloseApp "WXPreview"
  !insertmacro CloseApp "WXMeasure"

  ; Before the files go, because the copy of the old lock screen picture is among them.
  StrCpy $0 1
  ExecWait '"$INSTDIR\${FILE}" --restore-lock-screen' $0
  ${If} $0 = 2
    MessageBox MB_OK|MB_ICONINFORMATION "Your lock screen showed Windows Spotlight or a slideshow before the sky. Windows does not let apps turn that back on: choose it yourself in Settings, under Personalization, Lock screen." /SD IDOK
  ${ElseIf} $0 <> 0
    ; The folder with the copy is deleted below, so the copy goes where it can be found.
    StrCpy $1 "$PICTURES\Lock screen before ${NAME}.jpg"
    ${If} ${FileExists} "$LOCALAPPDATA\${NAME}\lock-screen-before.img"
      ClearErrors
      CopyFiles /SILENT "$LOCALAPPDATA\${NAME}\lock-screen-before.img" "$1"
      ${If} ${Errors}
        MessageBox MB_OK|MB_ICONSTOP "Your old lock screen picture could not be put back or saved to your Pictures folder, so nothing was removed. Free some disk space and try again." /SD IDOK
        SetErrorLevel 2
        Abort
      ${EndIf}
      MessageBox MB_OK|MB_ICONEXCLAMATION "Your old lock screen picture could not be put back. It was saved as $1. You can choose it in Settings, under Personalization, Lock screen." /SD IDOK
    ${Else}
      MessageBox MB_OK|MB_ICONEXCLAMATION "Your old lock screen picture could not be put back. Please choose a picture in Settings, under Personalization, Lock screen." /SD IDOK
    ${EndIf}
  ${EndIf}

  ; Left alone if it starts a copy somewhere else.
  ReadRegStr $0 HKCU "${RUN}" "${NAME}"
  ${If} $0 == '"$INSTDIR\${FILE}"'
    DeleteRegValue HKCU "${RUN}" "${NAME}"
    DeleteRegValue HKCU "${APPROVED}" "${NAME}"
  ${EndIf}

  Delete "$SMPROGRAMS\${NAME}.lnk"
  Delete "$INSTDIR\${FILE}"
  Delete "$INSTDIR\uninstall.exe"
  RMDir "$INSTDIR"
  ; Settings, the last forecast and the logs. Nothing else is kept there.
  RMDir /r "$LOCALAPPDATA\${NAME}"
  DeleteRegKey HKCU "${UNINSTALL}"
SectionEnd
