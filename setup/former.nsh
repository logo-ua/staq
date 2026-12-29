; What the program was called before, and where it was then. Its own uninstaller takes it away. The settings stay: their folder
; is called after the identifier, and that has not changed.

; for the beginning: is it here?
!macro LOOK_FORMER FORMER FORMER_EXE FORMER_MAKER
  ReadRegStr $R3 ${ROOT} "${UNINSTALL}\${FORMER}" "InstallLocation"
  !insertmacro BARE $R3
  ${If} $R3 != ""
  ${AndIf} ${FileExists} "$R3\uninstall.exe"
    StrCpy $Former 1
    ${If} ${FileExists} "$DESKTOP\${FORMER}.lnk"
      StrCpy $Linked 1
    ${EndIf}
  ${EndIf}
!macroend

!macro LEAVE_FORMER FORMER FORMER_EXE FORMER_MAKER
  ReadRegStr $R3 ${ROOT} "${UNINSTALL}\${FORMER}" "InstallLocation"
  !insertmacro BARE $R3
  ${If} $R3 != ""
  ${AndIf} ${FileExists} "$R3\uninstall.exe"
    !insertmacro STARTS "${FORMER}" $Starts
    ReadRegStr $R4 ${ROOT} "${UNINSTALL}\${FORMER}" "DisplayVersion"
    ${VersionCompare} "$R4" "2.1.0" $0 ; from this version on they leave when they are asked to
    ${If} $0 = 2
      gc::stop "$R3\${FORMER_EXE}" 0
    ${Else}
      gc::stop "$R3\${FORMER_EXE}" 1
    ${EndIf}
    Pop $0
    ; told where it is, it stays there until it has finished
    ExecWait '"$R3\uninstall.exe" /S _?=$R3'
    Delete "$R3\uninstall.exe"
    RMDir "$R3"
    DeleteRegKey ${ROOT} "Software\${FORMER_MAKER}\${FORMER}"
    DeleteRegKey /ifempty ${ROOT} "Software\${FORMER_MAKER}"
  ${EndIf}
!macroend

!macro START_LIKE_FORMER
  ${If} $Starts = 1
    WriteRegStr HKCU "${RUN}" "${NAME}" '"$INSTDIR\${EXE}" --hidden'
  ${EndIf}
  ; the installer of version 2.0 kept the folder in a place of its own
  DeleteRegKey ${ROOT} "Software\${NAME}\${NAME}"
  DeleteRegKey /ifempty ${ROOT} "Software\${NAME}"
!macroend
