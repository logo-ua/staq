#!/bin/bash
# Makes an archive of every kind this machine can make, all with the same files:
#   Звіт.txt, порожній.txt, папка/велике.bin, папка/глибше/a.txt
set -u; export LC_ALL=C.UTF-8
to=${1:?folder}; rm -rf "$to"; mkdir -p "$to/in" "$to/more"; to=$(realpath "$to"); cd "$to/in"
mkdir -p папка/глибше
printf 'Привіт, море!\n' > Звіт.txt; : > порожній.txt; printf 'aaa\n' > папка/глибше/a.txt
python3 -c "
import random; r = random.Random(7)
open('папка/велике.bin','wb').write(bytes(r.randrange(256) for _ in range(300_000)) + b'wave ' * 250_000)"
touch -d '2021-05-06 07:08:10' Звіт.txt порожній.txt папка/велике.bin папка/глибше/a.txt
q() { "$@" >/dev/null 2>>"$to/errors.txt" || echo "failed: $*" | cut -c1-120; }
all='Звіт.txt порожній.txt папка'
# --- the usual
q 7z a ../a.zip $all; q 7z a -mm=Copy ../stored.zip $all; q 7z a -mm=LZMA ../lzma.zip $all; q 7z a -mm=PPMd ../ppmd.zip $all
q 7z a ../a.7z $all; q 7z a -ms=off -m0=BZip2 ../bzip2.7z $all; q 7z a -m0=PPMd ../ppmd.7z $all
q rar a -r ../a.rar $all; q rar a -r -s -m5 ../solid.rar $all; q rar a -r ../old.rar $all
echo 'Привіт!' > ../comment.txt; q rar a -r -z../comment.txt -htb -ts+ -qo+ ../comment.rar $all; rm ../comment.txt
q rar a -r -rr5p ../recovery.rar $all; q rar a -r -k ../settled.rar $all
q tar cf ../a.tar $all
gzip -c ../a.tar > ../a.tar.gz; cp ../a.tar.gz ../a.tgz; bzip2 -c ../a.tar > ../a.tar.bz2; xz -c ../a.tar > ../a.tar.xz; zstd -qc ../a.tar > ../a.tar.zst
lz4 -qc ../a.tar > ../a.tar.lz4; lzip -c ../a.tar > ../a.tar.lz; xz --format=lzma -c ../a.tar > ../a.tar.lzma; compress -c ../a.tar > ../a.tar.Z
python3 -c "import brotli; open('../a.tar.br','wb').write(brotli.compress(open('../a.tar','rb').read()))"
(cat ../a.tar | head -c 700000 | lz4 -qc; tail -c +700001 ../a.tar | lz4 -qc) > ../frames.tar.lz4
(head -c 700000 ../a.tar | lzip -c; tail -c +700001 ../a.tar | lzip -c) > ../members.tar.lz
cp ../a.tar.gz ../nameless.gz
# --- one file
for x in "gzip gz" "bzip2 bz2" "xz xz" "zstd zst" "lz4 lz4" "lzip lz" "compress Z"; do set -- $x; $1 -c < Звіт.txt > "../more/Звіт.txt.$2" 2>/dev/null; done
python3 -c "import brotli; open('../more/Звіт.txt.br','wb').write(brotli.compress(open('Звіт.txt','rb').read()))"
# --- under lock: the password is «хвиля7»
P=хвиля7
q 7z a -pwave7 -mem=ZipCrypto ../lock-old.zip $all; q 7z a -pwave7 -mem=AES256 ../lock.zip $all
q 7z a -p$P ../lock.7z $all; q 7z a -p$P -mhe=on ../lock-names.7z $all
q rar a -r -p$P ../lock.rar $all; q rar a -r -hp$P ../lock-names.rar $all
# --- in parts
q 7z a -v200k ../parts.7z $all; q 7z a -v200k ../parts.zip $all; q rar a -r -v200k ../parts.rar $all
q rar a -r -v200k -vn ../oldparts.rar $all
( cd .. && mkdir z && cd in && q zip -r -s 128k ../z/split.zip $all && mv ../z/* .. && rmdir ../z )
# --- programs
cat /usr/lib/7zip/7zCon.sfx ../a.7z > ../sfx7z.exe 2>/dev/null || cat "${SFX:-/dev/null}" ../a.7z > ../sfx7z.exe
q rar a -r -sfx/usr/lib/default.sfx ../sfxrar.exe $all || rm -f ../sfxrar.exe
# --- old and rare
q arj a -r -y ../a.arj Звіт.txt порожній.txt папка
q gcab -c -n ../a.cab Звіт.txt папка/велике.bin папка/глибше/a.txt; q gcab -c -z ../z.cab Звіт.txt папка/велике.bin
find $all | cpio -o -H newc --quiet > ../a.cpio; find $all | cpio -o -H odc --quiet > ../odc.cpio; gzip -c ../a.cpio > ../a.cpio.gz
q ar rc ../a.ar Звіт.txt; q bsdtar -cf ../a.xar --format=xar $all; q bsdtar -cf ../a.pax --format=pax $all
q genisoimage -J -R -input-charset utf-8 -o ../a.iso . ; q genisoimage -udf -J -R -input-charset utf-8 -allow-limited-size -o ../udf.iso .
q wimlib-imagex capture . ../a.wim --compress=LZX; q wimlib-imagex capture . ../solid.esd --solid
q mksquashfs . ../a.squashfs -quiet; q mksquashfs . ../zstd.squashfs -comp zstd -quiet
# --- packages
mkdir -p "$to/deb/DEBIAN" "$to/deb/usr/share"; cp -r . "$to/deb/usr/share/"; printf 'Package: a\nVersion: 1\nArchitecture: all\nMaintainer: a <a@a>\nDescription: a\n' > "$to/deb/DEBIAN/control"
q dpkg-deb -b "$to/deb" ../a.deb
cat > "$to/a.spec" <<S
Name: a
Version: 1
Release: 1
Summary: a
License: a
BuildArch: noarch
%description
a
%install
mkdir -p %{buildroot}/usr/share && cp -r $to/in/. %{buildroot}/usr/share/
%files
/usr/share
S
q rpmbuild -bb --define "_topdir $to/rpm" "$to/a.spec"; mv "$to"/rpm/RPMS/noarch/*.rpm ../a.rpm 2>/dev/null
cat > "$to/a.wxs" <<S
<?xml version="1.0" encoding="utf-8"?><Wix xmlns="http://schemas.microsoft.com/wix/2006/wi"><Product Name="a" Id="*" UpgradeCode="12345678-1234-1234-1234-111111111111" Language="1033" Version="1.0.0" Manufacturer="a"><Package InstallerVersion="200" Compressed="yes"/><Media Id="1" Cabinet="a.cab" EmbedCab="yes"/><Directory Id="TARGETDIR" Name="SourceDir"><Component Id="C" Guid="12345678-1234-1234-1234-222222222222"><File Id="F" Name="a.txt" Source="$to/in/папка/глибше/a.txt" KeyPath="yes"/></Component></Directory><Feature Id="M" Level="1"><ComponentRef Id="C"/></Feature></Product></Wix>
S
q wixl -o ../a.msi "$to/a.wxs"
# --- disks
truncate -s 4M ../fat.img; q mformat -i ../fat.img -F -v SEA ::; q mformat -i ../fat.img -v SEA -T 8192 ::; q mcopy -s -i ../fat.img папка/глибше ::
truncate -s 16M ../ext4.img; q mkfs.ext4 -q -d . ../ext4.img
truncate -s 8M ../ntfs.img; q mkntfs -q -F ../ntfs.img; printf 'aaa\n' > ../a.txt; q ntfscp ../ntfs.img ../a.txt a.txt
truncate -s 8M ../hfs.img; q mkfs.hfsplus ../hfs.img
for f in qcow2 vmdk vdi vhdx vpc; do q qemu-img convert -f raw -O $f ../ext4.img ../ext4.$f; done; mv ../ext4.vpc ../ext4.vhd
python3 - <<'S'
# a disk with one partition, and a compact disc copied raw
import struct
ext=open('../ext4.img','rb').read()
mbr=bytearray(1<<20); mbr[446:462]=struct.pack('<B3sB3sII',0,b'\0\2\0',0x83,b'\xfe\xff\xff',2048,len(ext)//512); mbr[510:512]=b'\x55\xaa'
open('../disk.img','wb').write(bytes(mbr)+ext)
iso=open('../a.iso','rb').read()
sync=b'\0'+b'\xff'*10+b'\0'
with open('../raw.bin','wb') as f:
    for i in range(len(iso)//2048):
        f.write(sync+b'\0\2'+bytes([i%75])+b'\1'+iso[i*2048:i*2048+2048]+b'\0'*288)
with open('../raw2.mdf','wb') as f:
    for i in range(len(iso)//2048):
        f.write(sync+b'\0\2'+bytes([i%75])+b'\2'+b'\0'*8+iso[i*2048:i*2048+2048]+b'\0'*280)
# old names
import zipfile
for page in ('cp866','cp1251'):
    z=zipfile.ZipFile(f'../{page}.zip','w',zipfile.ZIP_DEFLATED)
    for n in ('Звіт за липень.txt','папка/море.txt'):
        i=zipfile.ZipInfo('x'); i.filename=n.encode(page,'replace').decode('latin1')
        i.compress_type=8; z.writestr(i,b'aaa\n')
    z.close(); b=open(f'../{page}.zip','rb').read()
    for n in ('Звіт за липень.txt','папка/море.txt'):
        b=b.replace(n.encode(page,'replace').decode('latin1').encode('utf8'),n.encode(page,'replace'))
S
python3 - <<'S'
import zlib,struct
for page in ('cp866','cp1251'):
    out=b''; cd=b''
    for n in ('Отчёт за июль.txt','папка/море.txt'):
        raw=n.encode(page); d=b'aaa\n'; crc=zlib.crc32(d)
        h=struct.pack('<HHHHHIIIHH',20,0,0,0x3a00,0x52a6,crc,4,4,len(raw),0)
        cd+=b'PK\1\2'+struct.pack('<H',20)+h+struct.pack('<HHHII',0,0,0,32,len(out))+raw
        out+=b'PK\3\4'+h+raw+d
    open(f'../{page}.zip','wb').write(out+cd+b'PK\5\6'+struct.pack('<HHHHIIH',0,0,2,2,len(cd),len(out),0))
S
# --- one in another
( cd .. && q 7z a nested.zip a.7z a.tar.gz a.rar && q 7z a -mx0 stored-nested.zip stored.zip && q tar cf nested.tar nested.zip )
rm -rf "$to/deb" "$to/rpm" "$to/a.spec" "$to/a.wxs" ../a.txt
