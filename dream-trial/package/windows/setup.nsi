Unicode true
SetCompressor /SOLID lzma
ManifestDPIAware true
ManifestSupportedOS all
RequestExecutionLevel user
AllowSkipFiles off
SetOverwrite on

!include MUI2.nsh
!include LogicLib.nsh
!include WinVer.nsh
!include FileFunc.nsh

!define NAME "Vouy Dream"
!define ENTRY "Software\Microsoft\Windows\CurrentVersion\Uninstall\Vouy Dream"
!define RUNTIME "https://aka.ms/vs/17/release/vc_redist.x64.exe"
!define FOLDER "$LOCALAPPDATA\Programs\Vouy Dream"
!define /math ROOM ${SIZE} / 512
!define /redef /math ROOM ${ROOM} + 50

Name "${NAME}"
Caption "${NAME} ${VERSION} Setup"
UninstallCaption "Remove ${NAME}"
BrandingText "${NAME} ${VERSION}, a test version"
OutFile "${OUTPUT}"
InstallDir "${FOLDER}"
ShowInstDetails nevershow
ShowUninstDetails nevershow

VIProductVersion "${VERSION}.0"
VIFileVersion "${VERSION}.0"
VIAddVersionKey "ProductName" "${NAME}"
VIAddVersionKey "FileDescription" "${NAME} Setup"
VIAddVersionKey "CompanyName" "Woozlit"
VIAddVersionKey "LegalCopyright" "Copyright 2026 Woozlit. AGPL-3.0-or-later."
VIAddVersionKey "ProductVersion" "${VERSION}"
VIAddVersionKey "FileVersion" "${VERSION}"
VIAddVersionKey "OriginalFilename" "VouyDreamSetup.exe"
VIAddVersionKey "Comments" "Test version, not an official release"

!define MUI_ICON "${ICON}"
!define MUI_UNICON "${ICON}"
!define MUI_ABORTWARNING
!define MUI_ABORTWARNING_TEXT "Stop the setup of ${NAME}?"
!define MUI_WELCOMEFINISHPAGE_BITMAP "${PICTURE}"
!define MUI_WELCOMEPAGE_TITLE "${NAME}"
!define MUI_WELCOMEPAGE_TEXT "This is a test version of Vouy with a new engine. It is not an official release.$\r$\n$\r$\nIt has its own folder and its own chats. A normal Vouy on this computer stays as it is.$\r$\n$\r$\nTry it with a copy of a project first.$\r$\n$\r$\nNo administrator is needed."
!define MUI_FINISHPAGE_TITLE "${NAME} is ready"
!define MUI_FINISHPAGE_TEXT "You find it in the Start menu and on the desktop.$\r$\n$\r$\nTo remove it, open Installed apps in the Windows settings."
!define MUI_FINISHPAGE_RUN "$INSTDIR\Vouy Dream.exe"
!define MUI_FINISHPAGE_RUN_TEXT "Open ${NAME}"
!define MUI_INSTFILESPAGE_ABORTHEADER_TEXT "${NAME} is not installed completely"
!define MUI_INSTFILESPAGE_ABORTHEADER_SUBTEXT "Your chats were not changed. Remove the cause, then open the setup again."
!insertmacro MUI_PAGE_WELCOME
!insertmacro MUI_PAGE_INSTFILES
!insertmacro MUI_PAGE_FINISH
!define MUI_UNCONFIRMPAGE_TEXT_TOP "${NAME} will be removed. A normal Vouy on this computer stays as it is."
!insertmacro MUI_UNPAGE_CONFIRM
!insertmacro MUI_UNPAGE_INSTFILES
!insertmacro MUI_LANGUAGE "English"

Var Running
Var Shown
Var Upgrade
Var Runtime

!macro Processes Prefix
Function ${Prefix}VisitProcesses
  Exch $9
  Push $0
  Push $1
  Push $2
  Push $3
  Push $4
  Push $5
  Push $6
  Push $7
  StrCpy $Running 0
  StrCpy $Shown 0
  StrLen $7 "$INSTDIR\"
  System::Call 'kernel32::GetCurrentProcessId() i .r6'
  System::Alloc 568
  Pop $0
  System::Call '*$0(i 568)'
  System::Call 'kernel32::CreateToolhelp32Snapshot(i 2, i 0) p .r1'
  System::Call 'kernel32::Process32FirstW(p r1, p r0) i .r2'
  ${While} $2 <> 0
    System::Call '*$0(i, i, i .r3)'
    ${If} $3 <> $6
      System::Call 'kernel32::OpenProcess(i 0x101001, i 0, i r3) p .r4'
      ${If} $4 P= 0
        System::Call 'kernel32::OpenProcess(i 0x1000, i 0, i r3) p .r4'
      ${EndIf}
      ${If} $4 P<> 0
        StrCpy $5 ""
        System::Call 'kernel32::QueryFullProcessImageNameW(p r4, i 0, w .r5, *i ${NSIS_MAX_STRLEN})'
        StrCpy $5 $5 $7
        ${If} $5 == "$INSTDIR\"
          IntOp $Running $Running + 1
          ${If} $9 != "end"
            Push $9
            Push $3
            Call ${Prefix}VisitWindows
          ${Else}
            System::Call 'kernel32::TerminateProcess(p r4, i 1)'
            System::Call 'kernel32::WaitForSingleObject(p r4, i 3000)'
          ${EndIf}
        ${EndIf}
        System::Call 'kernel32::CloseHandle(p r4)'
      ${EndIf}
    ${EndIf}
    System::Call 'kernel32::Process32NextW(p r1, p r0) i .r2'
  ${EndWhile}
  System::Call 'kernel32::CloseHandle(p r1)'
  System::Free $0
  Pop $7
  Pop $6
  Pop $5
  Pop $4
  Pop $3
  Pop $2
  Pop $1
  Pop $0
  Pop $9
FunctionEnd

Function ${Prefix}VisitWindows
  Exch $0
  Exch
  Exch $3
  Push $1
  Push $2
  StrCpy $1 0
  ${Do}
    System::Call 'user32::FindWindowExW(p 0, p r1, p 0, p 0) p .r1'
    ${If} $1 P= 0
      ${Break}
    ${EndIf}
    System::Call 'user32::GetWindowThreadProcessId(p r1, *i .r2)'
    ${If} $2 = $0
      System::Call 'user32::IsWindowVisible(p r1) i .r2'
      ${If} $2 <> 0
        IntOp $Shown $Shown + 1
        ${If} $3 == "close"
          System::Call 'user32::PostMessageW(p r1, i 0x10, p 0, p 0)'
        ${EndIf}
      ${EndIf}
    ${EndIf}
  ${Loop}
  Pop $2
  Pop $1
  Pop $3
  Pop $0
FunctionEnd

Function ${Prefix}WaitForEnd
  Push $0
  ${For} $0 1 40
    Push "count"
    Call ${Prefix}VisitProcesses
    ${If} $Running = 0
      ${Break}
    ${EndIf}
    ${If} $Shown = 0
    ${AndIf} $0 > 12
      ${Break}
    ${EndIf}
    Sleep 250
  ${Next}
  Pop $0
FunctionEnd

Function ${Prefix}CloseProgram
  Push $0
  Push $1
  ${${Prefix}GetParameters} $0
  ClearErrors
  ${${Prefix}GetOptions} $0 "/CLOSE" $1
  ${If} ${Errors}
    StrCpy $1 no
  ${Else}
    StrCpy $1 yes
  ${EndIf}
  ClearErrors
  Push "count"
  Call ${Prefix}VisitProcesses
  ${If} $Running <> 0
    ${If} $1 == no
      MessageBox MB_OKCANCEL|MB_ICONEXCLAMATION "${NAME} is open. Press OK to close it. A running task will stop." /SD IDCANCEL IDOK +3
      SetErrorLevel 2
      Quit
    ${EndIf}
    nsExec::Exec '"$SYSDIR\schtasks.exe" /End /TN "Dream Tide"'
    Pop $0
    Push "close"
    Call ${Prefix}VisitProcesses
    Call ${Prefix}WaitForEnd
  ${EndIf}
  ${If} $Running <> 0
    ${If} $1 == no
    ${AndIf} $Shown <> 0
      MessageBox MB_YESNO|MB_ICONEXCLAMATION|MB_DEFBUTTON2 "${NAME} is still open. End it now? A message that you did not send yet can be lost." /SD IDNO IDYES +3
      SetErrorLevel 2
      Quit
    ${EndIf}
    Push "end"
    Call ${Prefix}VisitProcesses
    Call ${Prefix}WaitForEnd
    ${If} $Running <> 0
      MessageBox MB_OK|MB_ICONSTOP "${NAME} could not be closed. Nothing was changed. Close it and try again." /SD IDOK
      SetErrorLevel 2
      Quit
    ${EndIf}
  ${EndIf}
  Pop $1
  Pop $0
FunctionEnd

Function ${Prefix}OnlyOnce
  System::Call 'kernel32::CreateMutexW(p 0, i 0, w "Local\VouyDreamSetup") p .r1 ?e'
  Pop $0
  ${If} $0 = 183
    MessageBox MB_OK|MB_ICONEXCLAMATION "The setup of ${NAME} is open already." /SD IDOK
    SetErrorLevel 2
    Quit
  ${EndIf}
FunctionEnd
!macroend
!insertmacro Processes ""
!insertmacro Processes "un."

Function .onInit
  SetShellVarContext current
  StrCpy $INSTDIR "${FOLDER}"
  Call OnlyOnce
  ${IfNot} ${AtLeastBuild} 18362
    MessageBox MB_OK|MB_ICONSTOP "${NAME} needs Windows 10, version 1903 or later." /SD IDOK
    SetErrorLevel 2
    Quit
  ${EndIf}
  ${If} ${AtLeastBuild} 19041
    System::Call 'kernel32::IsProcessorFeaturePresent(i 40) i .r0'
    ${If} $0 = 0
      MessageBox MB_YESNO|MB_ICONEXCLAMATION|MB_DEFBUTTON2 "The processor of this computer has no AVX2. ${NAME} will probably not start here. Go on?" /SD IDNO IDYES +3
      SetErrorLevel 2
      Quit
    ${EndIf}
  ${EndIf}
  System::Call 'kernel32::GetDiskFreeSpaceExW(w "$LOCALAPPDATA", *l .r1, p 0, p 0) i .r0'
  ${If} $0 <> 0
    System::Int64Op $1 / 1048576
    Pop $1
    System::Int64Op $1 < ${ROOM}
    Pop $2
    ${If} $2 = 1
      MessageBox MB_OK|MB_ICONSTOP "There is not enough free space for ${NAME}. It needs ${ROOM} MB, and $1 MB are free here:$\r$\n$\r$\n$LOCALAPPDATA$\r$\n$\r$\nNothing was changed. Free some space, then open the setup again." /SD IDOK
      SetErrorLevel 2
      Quit
    ${EndIf}
  ${EndIf}
  StrCpy $Runtime yes
  ${IfNot} ${FileExists} "$SYSDIR\vcruntime140.dll"
    StrCpy $Runtime no
  ${EndIf}
  ReadRegStr $0 HKCU "${ENTRY}" "UninstallString"
  StrCpy $Upgrade no
  ${If} $0 != ""
    StrCpy $Upgrade yes
  ${EndIf}
FunctionEnd

Function Shortcut
  Exch $0
  Push $1
  ClearErrors
  ExecWait '"$INSTDIR\Vouy Dream.exe" --shortcut "$0"' $1
  ${If} ${Errors}
  ${OrIf} $1 <> 0
    CreateShortCut "$0" "$INSTDIR\Vouy Dream.exe" "" "$INSTDIR\Vouy Dream.exe" 0 SW_SHOWNORMAL "" "Test version of Vouy with a new engine"
  ${EndIf}
  Pop $1
  Pop $0
FunctionEnd

Section "Install"
  Call CloseProgram
  !include "${WORK}\install.nsh"
  SetOutPath "$INSTDIR"
  WriteUninstaller "$INSTDIR\Uninstall.exe"
  Push "$SMPROGRAMS\Vouy Dream.lnk"
  Call Shortcut
  ${If} $Upgrade == no
  ${OrIf} ${FileExists} "$DESKTOP\Vouy Dream.lnk"
    Push "$DESKTOP\Vouy Dream.lnk"
    Call Shortcut
  ${EndIf}
  WriteRegStr HKCU "${ENTRY}" "DisplayName" "${NAME} (test version)"
  WriteRegStr HKCU "${ENTRY}" "DisplayVersion" "${VERSION}"
  WriteRegStr HKCU "${ENTRY}" "DisplayIcon" "$INSTDIR\Vouy Dream.exe"
  WriteRegStr HKCU "${ENTRY}" "Publisher" "Woozlit"
  WriteRegStr HKCU "${ENTRY}" "Comments" "Test version, not an official release"
  WriteRegStr HKCU "${ENTRY}" "InstallLocation" "$INSTDIR"
  WriteRegStr HKCU "${ENTRY}" "UninstallString" '"$INSTDIR\Uninstall.exe"'
  WriteRegStr HKCU "${ENTRY}" "QuietUninstallString" '"$INSTDIR\Uninstall.exe" /S'
  WriteRegDWORD HKCU "${ENTRY}" "EstimatedSize" ${SIZE}
  WriteRegDWORD HKCU "${ENTRY}" "NoModify" 1
  WriteRegDWORD HKCU "${ENTRY}" "NoRepair" 1
  ${If} $Upgrade == yes
    nsExec::Exec '"$SYSDIR\schtasks.exe" /Run /TN "Dream Tide"'
    Pop $0
  ${EndIf}
  ${If} $Runtime == no
    DetailPrint "Missing: Microsoft Visual C++ Redistributable for x64, ${RUNTIME}"
    MessageBox MB_YESNO|MB_ICONINFORMATION "${NAME} is installed, but it needs one more part from Microsoft: the Visual C++ Redistributable for x64. Its file VCRUNTIME140.dll is missing.$\r$\n$\r$\n${RUNTIME}$\r$\n$\r$\nOpen this download now? Install it before you open ${NAME}." /SD IDNO IDNO +2
    ExecShell "open" "${RUNTIME}"
  ${EndIf}
SectionEnd

Function un.onInit
  SetShellVarContext current
  StrCpy $INSTDIR "${FOLDER}"
  Call un.OnlyOnce
FunctionEnd

Function un.Inside
  Exch $0
  Push $1
  Push $2
  Push $3
  StrCpy $3 "\Programs\Vouy Dream\"
  StrLen $2 $3
  ${Do}
    StrCpy $1 $0 $2
    ${If} $1 == $3
      StrCpy $0 yes
      ${Break}
    ${EndIf}
    ${If} $0 == ""
      StrCpy $0 no
      ${Break}
    ${EndIf}
    StrCpy $0 $0 "" 1
  ${Loop}
  Pop $3
  Pop $2
  Pop $1
  Exch $0
FunctionEnd

!macro RemoveBackground Label
  ReadRegStr $0 HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${Label}"
  Push $0
  Call un.Inside
  Pop $0
  ${If} $0 == yes
    DeleteRegValue HKCU "Software\Microsoft\Windows\CurrentVersion\Run" "${Label}"
  ${EndIf}
  nsExec::Exec '"$SYSDIR\schtasks.exe" /End /TN "${Label}"'
  Pop $0
  nsExec::Exec '"$SYSDIR\schtasks.exe" /Delete /F /TN "${Label}"'
  Pop $0
!macroend

!macro RemoveLinks Class
  ReadRegStr $0 HKCU "Software\Classes\${Class}\shell\open\command" ""
  Push $0
  Call un.Inside
  Pop $0
  ${If} $0 == yes
    DeleteRegKey HKCU "Software\Classes\${Class}"
  ${EndIf}
!macroend

Section "Uninstall"
  Call un.CloseProgram
  !insertmacro RemoveBackground "Dream Tide"
  !insertmacro RemoveLinks "vdrm"
  !include "${WORK}\remove.nsh"
  Delete "$SMPROGRAMS\Vouy Dream.lnk"
  Delete "$DESKTOP\Vouy Dream.lnk"
  Delete "$INSTDIR\Uninstall.exe"
  SetOutPath "$LOCALAPPDATA"
  RMDir "$INSTDIR"
  DeleteRegKey HKCU "${ENTRY}"
  ${If} ${FileExists} "$LOCALAPPDATA\.vouy\*.*"
  ${OrIf} ${FileExists} "$LOCALAPPDATA\Vouy Dream data\*.*"
    MessageBox MB_YESNO|MB_ICONQUESTION|MB_DEFBUTTON2 "Also delete the chats, settings and keys of ${NAME}?$\r$\n$\r$\n$LOCALAPPDATA\.vouy$\r$\n$LOCALAPPDATA\Vouy Dream data$\r$\n$\r$\nThis cannot be undone. With No they stay, and a later setup uses them again. The chats of a normal Vouy are not touched." /SD IDNO IDNO keep
    nsExec::Exec '"$SYSDIR\cmd.exe" /d /c rmdir /s /q "$LOCALAPPDATA\.vouy"'
    Pop $0
    nsExec::Exec '"$SYSDIR\cmd.exe" /d /c rmdir /s /q "$LOCALAPPDATA\Vouy Dream data"'
    Pop $0
    ${If} ${FileExists} "$LOCALAPPDATA\.vouy\*.*"
    ${OrIf} ${FileExists} "$LOCALAPPDATA\Vouy Dream data\*.*"
      MessageBox MB_OK|MB_ICONEXCLAMATION "Some files could not be deleted:$\r$\n$\r$\n$LOCALAPPDATA\.vouy$\r$\n$LOCALAPPDATA\Vouy Dream data" /SD IDOK
    ${EndIf}
    keep:
  ${EndIf}
SectionEnd
