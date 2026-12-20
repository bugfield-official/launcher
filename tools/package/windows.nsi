; The launcher's installer for Windows, made by ../package.sh:
;
;   makensis -DVERSION=<version> -DFILES=<files.nsh> -DOUT=<installer> windows.nsi
;
; FILES has two macros: InstallFiles puts the launcher's files in place, RemoveFiles takes exactly
; those out again, each by its name, and a folder only once it is empty. NEVER remove a folder with
; what is in it (RMDir /r) or by a pattern: a player may have chosen a folder with other things in it.
; The launcher is installed for one player, without administrator rights, and opens
; when it is in place. A newer version goes over an older one. The launcher updates itself with it
; (crates/model/src/self_update.rs): started with /UPDATE /D=<its folder>, it asks for no folder,
; waits until the launcher has closed, and opens it again, also without a window (/S).

Unicode true
ManifestDPIAware true
RequestExecutionLevel user
SetCompressor /SOLID lzma

!include MUI2.nsh
!include FileFunc.nsh
!include "${FILES}"

!define NAME "Bugfield Launcher"
!define PROGRAM "bugfield-launcher.exe"
!define ENTRY "Software\Microsoft\Windows\CurrentVersion\Uninstall\${NAME}"

Name "${NAME}"
OutFile "${OUT}"
BrandingText "${NAME} ${VERSION}"
InstallDir "$LOCALAPPDATA\Programs\${NAME}"
InstallDirRegKey HKCU "${ENTRY}" "InstallLocation"

VIProductVersion "${VERSION}.0"
VIAddVersionKey ProductName "${NAME}"
VIAddVersionKey ProductVersion "${VERSION}"
VIAddVersionKey FileVersion "${VERSION}"
VIAddVersionKey FileDescription "${NAME} Setup"
VIAddVersionKey LegalCopyright "Bugfield"

!define MUI_ICON "icon.ico"
!define MUI_UNICON "icon.ico"
!define MUI_ABORTWARNING
!define MUI_DIRECTORYPAGE_TEXT_TOP "Choose where to put the launcher. You choose a folder for the game later, in the launcher."
!define MUI_UNCONFIRMPAGE_TEXT_TOP "The launcher is removed. The game, your settings and your logins stay."

!define MUI_PAGE_CUSTOMFUNCTION_PRE SkipFolder
!define MUI_PAGE_CUSTOMFUNCTION_LEAVE CheckFolder
!insertmacro MUI_PAGE_DIRECTORY
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE English

; 1 when the launcher updates itself.
Var Update

Function .onInit
  StrCpy $Update 0
  ${GetParameters} $0
  ClearErrors
  ${GetOptions} $0 "/UPDATE" $1
  ${IfNot} ${Errors}
    StrCpy $Update 1
  ${EndIf}
FunctionEnd

Function SkipFolder
  ${If} $Update = 1
    Abort
  ${EndIf}
FunctionEnd

; Whether the launcher runs, in $0: its mutex is there (crates/launcher/src/main.rs), or Windows
; does not let its program be written to.
!macro LauncherRuns
  StrCpy $0 0
  System::Call 'kernel32::OpenMutexW(i 0x00100000, i 0, w "BugfieldLauncher") p .r1'
  ${If} $1 P<> 0
    System::Call 'kernel32::CloseHandle(p r1)'
    StrCpy $0 1
  ${ElseIf} ${FileExists} "$INSTDIR\${PROGRAM}"
    ClearErrors
    FileOpen $1 "$INSTDIR\${PROGRAM}" a
    ${If} ${Errors}
      StrCpy $0 1
    ${Else}
      FileClose $1
    ${EndIf}
  ${EndIf}
!macroend

; Gives the launcher that started this update half a minute to close.
Function LetItClose
  ${For} $3 1 150
    !insertmacro LauncherRuns
    ${If} $0 = 0
      ${ExitFor}
    ${EndIf}
    Sleep 200
  ${Next}
FunctionEnd

; Asks to close the launcher until it is. Without a window to ask in (/S), gives up with exit
; code 2.
!macro WaitUntilClosed
  ${Do}
    !insertmacro LauncherRuns
    ${If} $0 = 0
      ${ExitDo}
    ${EndIf}
    ${If} ${Cmd} `MessageBox MB_RETRYCANCEL|MB_ICONEXCLAMATION "Close ${NAME} first, then press Retry." /SD IDCANCEL IDCANCEL`
      SetErrorLevel 2
      Quit
    ${EndIf}
  ${Loop}
!macroend

; Whether the player may write in $INSTDIR, in $0: not in Program Files, for one. A folder made to
; find out goes again.
Function CanWrite
  StrCpy $0 0
  StrCpy $2 0
  ${If} ${FileExists} "$INSTDIR\*.*"
    StrCpy $2 1
  ${EndIf}
  CreateDirectory "$INSTDIR"
  ClearErrors
  FileOpen $1 "$INSTDIR\bugfield-setup-test.tmp" w
  ${IfNot} ${Errors}
    FileClose $1
    Delete "$INSTDIR\bugfield-setup-test.tmp"
    StrCpy $0 1
  ${EndIf}
  ${If} $2 = 0
    RMDir "$INSTDIR"
  ${EndIf}
FunctionEnd

Function CheckFolder
  Call CanWrite
  ${If} $0 = 0
    MessageBox MB_OK|MB_ICONEXCLAMATION "Windows protects this folder, so the launcher cannot be put there:$\r$\n$INSTDIR$\r$\n$\r$\nChoose another one, such as:$\r$\n$LOCALAPPDATA\Programs\${NAME}"
    Abort
  ${EndIf}
FunctionEnd

; Exit codes: 2 when the launcher runs, 3 when the folder is protected or a file could not be put
; in it.
Section
  Call CanWrite
  ${If} $0 = 0
    SetErrorLevel 3
    Quit
  ${EndIf}
  ${If} $Update = 1
    Call LetItClose
  ${EndIf}
  !insertmacro WaitUntilClosed
  ClearErrors
  !insertmacro InstallFiles
  ${If} ${Errors}
    SetErrorLevel 3
    MessageBox MB_OK|MB_ICONSTOP "Some files could not be put in place, so ${NAME} is not installed." /SD IDOK
    Quit
  ${EndIf}
  SetOutPath "$INSTDIR"
  WriteUninstaller "$INSTDIR\uninstall.exe"
  CreateShortcut "$SMPROGRAMS\${NAME}.lnk" "$INSTDIR\${PROGRAM}" "" "$INSTDIR\icon.ico"
  WriteRegStr HKCU "${ENTRY}" "DisplayName" "${NAME}"
  WriteRegStr HKCU "${ENTRY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${ENTRY}" "DisplayIcon" "$INSTDIR\icon.ico"
  WriteRegStr HKCU "${ENTRY}" "Publisher" "Bugfield"
  WriteRegStr HKCU "${ENTRY}" "URLInfoAbout" "https://bugfield.org"
  WriteRegStr HKCU "${ENTRY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${ENTRY}" "UninstallString" '"$INSTDIR\uninstall.exe"'
  WriteRegStr HKCU "${ENTRY}" "QuietUninstallString" '"$INSTDIR\uninstall.exe" /S'
  WriteRegDWORD HKCU "${ENTRY}" "NoModify" 1
  WriteRegDWORD HKCU "${ENTRY}" "NoRepair" 1
  SectionGetSize 0 $0
  WriteRegDWORD HKCU "${ENTRY}" "EstimatedSize" $0
  SetAutoClose true
SectionEnd

Function .onInstSuccess
  ${IfNot} ${Silent}
  ${OrIf} $Update = 1
    Exec '"$INSTDIR\${PROGRAM}"'
  ${EndIf}
FunctionEnd

; Only where it was installed: moved elsewhere, it would look for the launcher's files there.
Function un.onInit
  ReadRegStr $0 HKCU "${ENTRY}" "InstallLocation"
  ${If} $0 == ""
  ${OrIf} $0 != $INSTDIR
    MessageBox MB_OK|MB_ICONSTOP "${NAME} is not installed in this folder, so nothing is removed." /SD IDOK
    SetErrorLevel 2
    Quit
  ${EndIf}
FunctionEnd

Section Uninstall
  !insertmacro WaitUntilClosed
  !insertmacro RemoveFiles
  Delete "$INSTDIR\uninstall.exe"
  ; Only when nothing else is in it.
  RMDir "$INSTDIR"
  Delete "$SMPROGRAMS\${NAME}.lnk"
  DeleteRegKey HKCU "${ENTRY}"
SectionEnd
