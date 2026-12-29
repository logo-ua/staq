#!/bin/sh
# Builds 7-Zip, the engine that reads archives, from its official source: engine/build.sh [windows|linux]
#   windows  puts 7z.dll where the installer takes it from. One is there already, built this way; there is no need to do it again.
#   linux    makes 7z.so for the tests of core and says how to run them
# UASM is the assembler the readme of 7-Zip recommends (github.com/Terraspace/UASM). Without it everything works, only slower:
#   UASM=/path/to/uasm engine/build.sh windows
set -e
cd "$(dirname "$0")"
HERE=$PWD
WHAT=${1:-windows}
VERSION=26.06
[ -d 7zip/CPP ] || git clone --quiet --depth 1 --branch "$VERSION" https://github.com/ip7z/7zip 7zip
FAST=
[ -n "$UASM" ] && FAST="USE_ASM=1 MY_ASM=$UASM"
OUT=$HERE/out-$WHAT
cd 7zip/CPP/7zip/Bundles/Format7zF
case $WHAT in
  linux)
    make -j"$(nproc)" -f makefile.gcc O="$OUT" CC=gcc CXX=g++ IS_X64=1 $FAST
    echo "HAVAN_ENGINE=$OUT/7z.so cargo test --manifest-path core/Cargo.toml" ;;
  windows)
    make -j"$(nproc)" -f makefile.gcc O="$OUT" CC=x86_64-w64-mingw32-gcc-posix CXX=x86_64-w64-mingw32-g++-posix \
      CROSS_COMPILE=x86_64-w64-mingw32- IS_MINGW=1 MSYSTEM=1 IS_X64=1 RC=x86_64-w64-mingw32-windres $FAST
    cp "$OUT/7z.dll" "$HERE/../src-tauri/windows/7z.dll" ;;
esac
