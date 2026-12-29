; STAQ, the file manager with an archiver
!define NAME "STAQ"
!define EXE "staq.exe"
!define FOLDER "$LOCALAPPDATA\STAQ"
!define KEY "STAQ"
!define ID "app.havan"
!define DATA "app.havan"
!define POLITE "2.1.0"
!define WEBVIEW
!define DESKTOP
!include "former.nsh"
!macro FORMERS DO
  !insertmacro ${DO} "Гавань" "havan.exe" "Havan"
!macroend

; Tells Windows what STAQ can open, so it is listed in Settings > Default apps. Whatever opens an archive now goes on doing
; so until the user chooses otherwise. The kind of file keeps the name it had in the very first version, so whatever has been
; chosen in Windows stays chosen.
!macro STAQ_EACH DO
  !insertmacro ${DO} "zip"
  !insertmacro ${DO} "7z"
  !insertmacro ${DO} "rar"
  !insertmacro ${DO} "tar"
  !insertmacro ${DO} "gz"
  !insertmacro ${DO} "tgz"
  !insertmacro ${DO} "bz2"
  !insertmacro ${DO} "tbz2"
  !insertmacro ${DO} "xz"
  !insertmacro ${DO} "txz"
  !insertmacro ${DO} "zst"
  !insertmacro ${DO} "tzst"
  !insertmacro ${DO} "lz4"
  !insertmacro ${DO} "lz"
  !insertmacro ${DO} "lzma"
  !insertmacro ${DO} "br"
  !insertmacro ${DO} "z"
  !insertmacro ${DO} "cab"
  !insertmacro ${DO} "arj"
  !insertmacro ${DO} "lzh"
  !insertmacro ${DO} "lha"
  !insertmacro ${DO} "ace"
  !insertmacro ${DO} "arc"
  !insertmacro ${DO} "zoo"
  !insertmacro ${DO} "cpio"
  !insertmacro ${DO} "rpm"
  !insertmacro ${DO} "deb"
  !insertmacro ${DO} "dmg"
  !insertmacro ${DO} "wim"
  !insertmacro ${DO} "esd"
  !insertmacro ${DO} "xar"
  !insertmacro ${DO} "iso"
  !insertmacro ${DO} "img"
  !insertmacro ${DO} "001"
!macroend
; those that have a line in the menu of the file, whatever program opens it
!macro STAQ_EACH_MENU DO
  !insertmacro ${DO} "zip"
  !insertmacro ${DO} "7z"
  !insertmacro ${DO} "rar"
  !insertmacro ${DO} "tar"
  !insertmacro ${DO} "gz"
  !insertmacro ${DO} "tgz"
  !insertmacro ${DO} "bz2"
  !insertmacro ${DO} "tbz2"
  !insertmacro ${DO} "xz"
  !insertmacro ${DO} "txz"
  !insertmacro ${DO} "zst"
  !insertmacro ${DO} "cab"
  !insertmacro ${DO} "arj"
  !insertmacro ${DO} "lzh"
  !insertmacro ${DO} "lha"
  !insertmacro ${DO} "ace"
  !insertmacro ${DO} "iso"
!macroend

!macro STAQ_CAN EXT
  WriteRegStr HKCU "Software\Classes\.${EXT}\OpenWithProgids" "Havan.archive" ""
  WriteRegStr HKCU "Software\STAQ\Capabilities\FileAssociations" ".${EXT}" "Havan.archive"
  ReadRegStr $0 HKCR ".${EXT}" ""
  ${If} $0 == ""
    WriteRegStr HKCU "Software\Classes\.${EXT}" "" "Havan.archive"
  ${EndIf}
!macroend
!macro STAQ_CANNOT EXT
  ReadRegStr $0 HKCU "Software\Classes\.${EXT}" ""
  ${If} $0 == "Havan.archive"
    DeleteRegValue HKCU "Software\Classes\.${EXT}" ""
  ${EndIf}
  DeleteRegValue HKCU "Software\Classes\.${EXT}\OpenWithProgids" "Havan.archive"
  DeleteRegKey /ifempty HKCU "Software\Classes\.${EXT}\OpenWithProgids"
  DeleteRegKey /ifempty HKCU "Software\Classes\.${EXT}"
!macroend

!macro STAQ_VERB PLACE COMMAND
  WriteRegStr HKCU "Software\Classes\${PLACE}" "MUIVerb" "$Text"
  WriteRegStr HKCU "Software\Classes\${PLACE}" "Icon" "$INSTDIR\${EXE}"
  WriteRegStr HKCU "Software\Classes\${PLACE}\command" "" '${COMMAND}'
!macroend
!macro STAQ_UNPACK EXT
  !insertmacro STAQ_VERB "SystemFileAssociations\.${EXT}\shell\STAQ.unpack" '"$INSTDIR\${EXE}" --unpack "%1"'
!macroend
!macro STAQ_NO_UNPACK EXT
  DeleteRegKey HKCU "Software\Classes\SystemFileAssociations\.${EXT}\shell\STAQ.unpack"
  DeleteRegKey /ifempty HKCU "Software\Classes\SystemFileAssociations\.${EXT}\shell"
  DeleteRegKey /ifempty HKCU "Software\Classes\SystemFileAssociations\.${EXT}"
!macroend

!macro BEFORE
  !insertmacro FORMERS LEAVE_FORMER
!macroend

!macro AFTER
  !insertmacro START_LIKE_FORMER
  !insertmacro WORD "tagline"
  WriteRegStr HKCU "Software\STAQ\Capabilities" "ApplicationName" "${NAME}"
  WriteRegStr HKCU "Software\STAQ\Capabilities" "ApplicationDescription" "$Text"
  WriteRegStr HKCU "Software\STAQ\Capabilities" "ApplicationCompany" "${MAKER}"
  WriteRegStr HKCU "Software\STAQ\Capabilities" "ApplicationIcon" "$INSTDIR\${EXE},0"
  WriteRegStr HKCU "Software\RegisteredApplications" "STAQ" "Software\STAQ\Capabilities"

  !insertmacro WORD "staq_kind_archive"
  WriteRegStr HKCU "Software\Classes\Havan.archive" "" "$Text"
  WriteRegStr HKCU "Software\Classes\Havan.archive\DefaultIcon" "" "$INSTDIR\archive.ico"
  WriteRegStr HKCU "Software\Classes\Havan.archive\shell\open\command" "" '"$INSTDIR\${EXE}" "%1"'
  !insertmacro STAQ_EACH STAQ_CAN
  gc::step 90
  !insertmacro WORD "staq_verb_unpack"
  !insertmacro STAQ_EACH_MENU STAQ_UNPACK
  !insertmacro WORD "staq_verb_open"
  !insertmacro STAQ_VERB "Directory\shell\STAQ" '"$INSTDIR\${EXE}" "%1"'
  !insertmacro STAQ_VERB "Directory\Background\shell\STAQ" '"$INSTDIR\${EXE}" "%V"'
  !insertmacro TELL_WINDOWS
!macroend

!macro REMOVE
  !insertmacro FORGET_START "STAQ"
  !insertmacro STAQ_EACH STAQ_CANNOT
  !insertmacro STAQ_EACH_MENU STAQ_NO_UNPACK
  DeleteRegKey HKCU "Software\Classes\Directory\shell\STAQ"
  DeleteRegKey HKCU "Software\Classes\Directory\Background\shell\STAQ"
  DeleteRegKey /ifempty HKCU "Software\Classes\Directory\Background\shell"
  DeleteRegKey /ifempty HKCU "Software\Classes\Directory\Background"
  DeleteRegKey /ifempty HKCU "Software\Classes\Directory\shell"
  DeleteRegKey /ifempty HKCU "Software\Classes\Directory"
  DeleteRegKey HKCU "Software\Classes\Havan.archive"
  DeleteRegValue HKCU "Software\RegisteredApplications" "STAQ"
  DeleteRegKey HKCU "Software\STAQ"
  !insertmacro TELL_WINDOWS
!macroend
!macro FORGET
!macroend
