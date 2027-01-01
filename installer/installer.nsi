; The installer. Build it with installer/build.sh, which passes VERSION, EXE and OUT.
;
; Installs for the person who runs it, without administrator rights, and starts the
; wallpaper. Running it again upgrades: it closes the running copy, replaces it and starts
; the new one. /S does the same without windows, but starts the wallpaper only if it was
; running. The uninstaller takes /S too.
;
; The new files are written beside the old ones first and swapped in at the end, so a full
; disk, a crash or a power cut leaves either the old version or the new one, never half.
; Exit codes: 1 cancelled, 2 failed or the app can't be closed, 3 not Windows 10 or 11,
; 4 another setup is running.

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
; Windows 11 keeps a key for each app that has had an icon next to the clock.
!define ICONS "Control Panel\NotifyIconSettings"
!define LOCATION "Software\Microsoft\Windows\CurrentVersion\CapabilityAccessManager\ConsentStore\location\NonPackaged"

!include MUI2.nsh
!include LogicLib.nsh
!include WinVer.nsh
!include FileFunc.nsh
!include WordFunc.nsh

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

; 1 if this setup closed the wallpaper, or a window of the preview or measurement.
Var WasRunning
Var WindowClosed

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
; for it to be gone, because Windows locks the exe until then. One that does not answer is
; ended: all it could lose is a line in the log. Sets FLAG if there was one, and $3 if it is
; still there.
!macro CloseApp CLASS FLAG
  ${Do}
    StrCpy $3 0
    FindWindow $0 "${CLASS}"
    ${If} $0 = 0
      ${Break}
    ${EndIf}
    StrCpy ${FLAG} 1
    System::Call 'user32::GetWindowThreadProcessId(p r0, *i 0 r1)'
    ; 0x100001 is SYNCHRONIZE and PROCESS_TERMINATE.
    System::Call 'kernel32::OpenProcess(i 0x100001, i 0, i r1) p .r2'
    System::Call 'user32::PostMessageW(p r0, i ${WM_CLOSE}, p 0, p 0)'
    ${If} $2 P<> 0
      System::Call 'kernel32::WaitForSingleObject(p r2, i 10000) i .r3'
      ${If} $3 <> 0
        System::Call 'kernel32::TerminateProcess(p r2, i 1)'
        System::Call 'kernel32::WaitForSingleObject(p r2, i 5000) i .r3'
        ; It had no chance to have the desktop behind it drawn again. 0x85 is
        ; RDW_INVALIDATE, RDW_ERASE and RDW_ALLCHILDREN.
        FindWindow $0 "Progman"
        System::Call 'user32::RedrawWindow(p r0, p 0, p 0, i 0x85)'
      ${EndIf}
      System::Call 'kernel32::CloseHandle(p r2)'
    ${Else}
      ; Started as administrator, or gone already.
      Sleep 2000
      FindWindow $0 "${CLASS}"
      StrCpy $3 $0
    ${EndIf}
    ${If} $3 <> 0
      ${Break}
    ${EndIf}
  ${Loop}
!macroend

; Closes the wallpaper, the preview and the measurement, or stops the setup.
!macro CloseAll UN
Function ${UN}CloseAll
  StrCpy $5 0
  ${Do}
    !insertmacro CloseApp "WXDynamicDesktop" $WasRunning
    ${If} $3 = 0
      !insertmacro CloseApp "WXPreview" $WindowClosed
    ${EndIf}
    ${If} $3 = 0
      !insertmacro CloseApp "WXMeasure" $WindowClosed
    ${EndIf}
    ${If} $3 = 0
      ; A copy that is only just starting has no window yet, but it has the mutex that
      ; would keep the new version from starting. 2 is ERROR_FILE_NOT_FOUND.
      System::Call 'kernel32::OpenMutexW(i 0x100000, i 0, w "Local\${NAME}") p .r2 ?e'
      Pop $3
      ${If} $2 P= 0
      ${AndIf} $3 = 2
        Return
      ${EndIf}
      ${If} $2 P<> 0
        System::Call 'kernel32::CloseHandle(p r2)'
      ${EndIf}
      StrCpy $3 0
      IntOp $5 $5 + 1
      Sleep 500
    ${EndIf}
    ${If} $3 <> 0
    ${OrIf} $5 >= 20
      StrCpy $5 0
      ${If} ${Cmd} `MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "${NAME} can't be closed. Quit it from its icon next to the clock, or restart the PC, then try again." /SD IDCANCEL IDCANCEL`
        SetErrorLevel 2
        Abort
      ${EndIf}
    ${EndIf}
  ${Loop}
FunctionEnd
!macroend
!insertmacro CloseAll ""
!insertmacro CloseAll "un."

; Two setups at once would undo each other's work.
!macro OnlyOne
  System::Call 'kernel32::CreateMutexW(p 0, i 0, w "Local\${NAME}-setup") p .r0 ?e'
  Pop $1
  ${If} $1 <> 0
    MessageBox MB_OK|MB_ICONEXCLAMATION "${NAME} is already being installed or removed." /SD IDOK
    SetErrorLevel 4
    Quit
  ${EndIf}
!macroend

Function .onInit
  ; The same as src/compat.rs: Windows 10 version 1607.
  ${IfNot} ${AtLeastWin10}
  ${OrIfNot} ${AtLeastBuild} 14393
    MessageBox MB_OK|MB_ICONSTOP "${NAME} needs Windows 11, or Windows 10 version 1607 or newer." /SD IDOK
    SetErrorLevel 3
    Quit
  ${EndIf}
  !insertmacro OnlyOne
  ReadRegStr $0 HKCU "${UNINSTALL}" DisplayVersion
  ${If} $0 != ""
    ${VersionCompare} $0 "${VERSION}" $1
    ${If} $1 = 1
      MessageBox MB_YESNO|MB_ICONQUESTION "You have a newer version, $0. Go back to ${VERSION}?" /SD IDYES IDYES +3
      SetErrorLevel 1
      Quit
    ${EndIf}
  ${EndIf}
FunctionEnd

Function un.onInit
  !insertmacro OnlyOne
FunctionEnd

; Puts NAME.new in the place of NAME in one step. Something may hold the old file for a
; moment, such as a virus scanner; if it won't let go, the old file is moved out of the way,
; which Windows allows even while it runs.
!macro SwapIn NAME
  ; Onto the disk first, or a power cut could leave a file of the right size full of zeros.
  System::Call 'kernel32::CreateFileW(w "$INSTDIR\${NAME}.new", i 0x40000000, i 1, p 0, i 3, i 0, p 0) p .r0'
  System::Call 'kernel32::FlushFileBuffers(p r0)'
  System::Call 'kernel32::CloseHandle(p r0)'
  ${For} $1 1 11
    ; MOVEFILE_REPLACE_EXISTING and MOVEFILE_WRITE_THROUGH.
    System::Call 'kernel32::MoveFileExW(w "$INSTDIR\${NAME}.new", w "$INSTDIR\${NAME}", i 9) i .r0'
    ${If} $0 <> 0
      ${Break}
    ${EndIf}
    ${If} $1 = 10
      Delete "$INSTDIR\${NAME}.old"
      Rename "$INSTDIR\${NAME}" "$INSTDIR\${NAME}.old"
    ${Else}
      Sleep 500
    ${EndIf}
  ${Next}
  ${If} $0 = 0
    ; Back to the old one, if that was moved.
    Rename "$INSTDIR\${NAME}.old" "$INSTDIR\${NAME}"
    MessageBox MB_OK|MB_ICONSTOP "$INSTDIR\${NAME} can't be replaced. Restart the PC and try again." /SD IDOK
    SetErrorLevel 2
    Abort
  ${EndIf}
  Delete "$INSTDIR\${NAME}.old"
!macroend

; As the person, even if this setup was run as administrator: an app started that way could
; not be closed by the next setup. Explorer passes it on without those rights.
Function StartApp
  UserInfo::GetAccountType
  Pop $0
  ${If} $0 == "Admin"
    Exec '"$WINDIR\explorer.exe" "$INSTDIR\${FILE}"'
  ${Else}
    Exec '"$INSTDIR\${FILE}"'
  ${EndIf}
FunctionEnd

; Also when the disk is full: leaves the old version as it was, running if it was.
Function .onInstFailed
  Delete "$INSTDIR\${FILE}.new"
  Delete "$INSTDIR\uninstall.exe.new"
  ${IfNot} ${FileExists} "$INSTDIR\${FILE}"
    Delete "$INSTDIR\licenses.txt"
  ${EndIf}
  SetOutPath $PROFILE
  RMDir "$INSTDIR"
  ${If} $WasRunning = 1
  ${AndIf} ${FileExists} "$INSTDIR\${FILE}"
    Call StartApp
  ${EndIf}
FunctionEnd

Section
  StrCpy $WasRunning 0
  SetOutPath $INSTDIR
  ClearErrors
  File "/oname=${FILE}.new" "${EXE}"
  File "/oname=licenses.txt" "licenses.txt"
  WriteUninstaller "$INSTDIR\uninstall.exe.new"
  ${If} ${Errors}
    MessageBox MB_OK|MB_ICONSTOP "The files can't be written to $INSTDIR. Is the disk full?" /SD IDOK
    SetErrorLevel 2
    Abort
  ${EndIf}

  Call CloseAll
  ; The uninstaller first: whatever happens next, there is one that fits.
  !insertmacro SwapIn "uninstall.exe"
  !insertmacro SwapIn "${FILE}"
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
  ${OrIf} $WasRunning = 1
    Call StartApp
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

; Deletes a file that something may hold for a moment. If it won't let go, moves it to the
; folder for temporary files, which Windows allows even while it runs.
!macro Remove PATH
  ${For} $1 1 10
    Delete "${PATH}"
    ${IfNot} ${FileExists} "${PATH}"
      ${Break}
    ${EndIf}
    Sleep 500
  ${Next}
  ${If} ${FileExists} "${PATH}"
    GetTempFileName $1
    Delete $1
    Rename "${PATH}" $1
  ${EndIf}
!macroend

Section Uninstall
  StrCpy $WasRunning 0
  Call un.CloseAll

  ; Before the files go, because the copy of the old lock screen picture is among them.
  ${If} ${FileExists} "$INSTDIR\${FILE}"
    ; The app gives up by itself after 20 seconds; this is for one that can't even do that.
    nsExec::Exec /TIMEOUT=40000 '"$INSTDIR\${FILE}" --restore-lock-screen'
    Pop $0
    ${If} $0 == 2
      MessageBox MB_OK|MB_ICONINFORMATION "Your lock screen showed Windows Spotlight or a slideshow before the sky. Windows does not let apps turn that back on: choose it yourself in Settings, under Personalization, Lock screen." /SD IDOK
    ${ElseIf} $0 != 0
    ${AndIf} ${FileExists} "$LOCALAPPDATA\${NAME}\lock-screen.txt"
      ; The folder with the copy is deleted below, so the copy goes where it can be found.
      StrCpy $1 "$PICTURES\Lock screen before ${NAME}.jpg"
      ${If} ${FileExists} "$LOCALAPPDATA\${NAME}\lock-screen-before.img"
        ClearErrors
        CopyFiles /SILENT "$LOCALAPPDATA\${NAME}\lock-screen-before.img" "$1"
        ${If} ${Errors}
          MessageBox MB_OK|MB_ICONSTOP "Your old lock screen picture could not be put back or saved to your Pictures folder, so nothing was removed. Free some disk space and try again." /SD IDOK
          ${If} $WasRunning = 1
            Exec '"$INSTDIR\${FILE}"'
          ${EndIf}
          SetErrorLevel 2
          Abort
        ${EndIf}
        MessageBox MB_OK|MB_ICONEXCLAMATION "Your old lock screen picture could not be put back. It was saved as $1. You can choose it in Settings, under Personalization, Lock screen." /SD IDOK
      ${Else}
        MessageBox MB_OK|MB_ICONEXCLAMATION "Your old lock screen picture could not be put back. Please choose a picture in Settings, under Personalization, Lock screen." /SD IDOK
      ${EndIf}
    ${EndIf}
  ${EndIf}

  ; Left alone if it starts a copy somewhere else that is still there.
  ReadRegStr $0 HKCU "${RUN}" "${NAME}"
  ${If} $0 != ""
    StrCpy $1 $0 1
    ${If} $1 == '"'
      StrCpy $0 $0 -1 1
    ${EndIf}
  ${EndIf}
  ${If} $0 == "$INSTDIR\${FILE}"
  ${OrIfNot} ${FileExists} $0
    DeleteRegValue HKCU "${RUN}" "${NAME}"
    DeleteRegValue HKCU "${APPROVED}" "${NAME}"
  ${EndIf}

  Delete "$SMPROGRAMS\${NAME}.lnk"
  !insertmacro Remove "$INSTDIR\${FILE}"
  !insertmacro Remove "$INSTDIR\uninstall.exe"
  Delete "$INSTDIR\${FILE}.new"
  Delete "$INSTDIR\${FILE}.old"
  Delete "$INSTDIR\uninstall.exe.new"
  Delete "$INSTDIR\uninstall.exe.old"
  Delete "$INSTDIR\licenses.txt"
  RMDir "$INSTDIR"
  ; Settings, the last forecast, the logs and the like. Nothing else is kept there.
  RMDir /r "$LOCALAPPDATA\${NAME}"

  ; What Windows noted about the app: its icon next to the clock, and that it may ask for
  ; the location.
  StrCpy $1 0
  ${Do}
    EnumRegKey $2 HKCU "${ICONS}" $1
    ${If} $2 == ""
      ${Break}
    ${EndIf}
    ReadRegStr $3 HKCU "${ICONS}\$2" ExecutablePath
    ClearErrors
    ${If} $3 == "$INSTDIR\${FILE}"
      DeleteRegKey HKCU "${ICONS}\$2"
      ${IfNot} ${Errors}
        ; The next one has moved up to this place.
        ${Continue}
      ${EndIf}
    ${EndIf}
    IntOp $1 $1 + 1
  ${Loop}
  ${WordReplace} "$INSTDIR\${FILE}" "\" "#" "+" $0
  DeleteRegKey HKCU "${LOCATION}\$0"

  DeleteRegKey HKCU "${UNINSTALL}"
SectionEnd
