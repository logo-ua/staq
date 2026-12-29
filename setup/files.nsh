; What the installer copies. A new file needs two lines here: one to copy it and one to delete it
!macro PUT_FILES
  SetOutPath "$INSTDIR"
  !insertmacro PUT "staq.exe" "..\src-tauri\target\x86_64-pc-windows-gnu\release\staq.exe" 57
  !insertmacro PUT "WebView2Loader.dll" "..\src-tauri\target\x86_64-pc-windows-gnu\release\WebView2Loader.dll" 58
  !insertmacro PUT "licenses.txt" "..\src-tauri\windows\licenses.txt" 61
  !insertmacro PUT "archive.ico" "..\src-tauri\windows\archive.ico" 62
  !insertmacro PUT "7z.dll" "..\src-tauri\windows\7z.dll" 74
!macroend
!macro DROP_FILES
  !insertmacro DROP "$INSTDIR\staq.exe"
  !insertmacro DROP "$INSTDIR\WebView2Loader.dll"
  !insertmacro DROP "$INSTDIR\licenses.txt"
  !insertmacro DROP "$INSTDIR\archive.ico"
  !insertmacro DROP "$INSTDIR\7z.dll"
!macroend
