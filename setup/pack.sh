#!/bin/sh
# Packs STAQ-Setup.exe out of what has been built, and STAQ-Setup.zip with it inside. NSIS 3.09 or later is needed.
set -e
cd "$(dirname "$0")"
makensis -V2 -INPUTCHARSET UTF8 -DAPP=staq -DVERSION=2.1.1 -DICON=../src-tauri/icons/icon.ico -DLIST=files.nsh -DOUT=../STAQ-Setup.exe -DWEBVIEW_SETUP=MicrosoftEdgeWebview2Setup.exe setup.nsi
cd ..
python3 -c "import zipfile; zipfile.ZipFile('STAQ-Setup.zip', 'w', zipfile.ZIP_DEFLATED).write('STAQ-Setup.exe')"
ls -l STAQ-Setup.exe STAQ-Setup.zip
