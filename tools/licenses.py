"""Collects the licences of everything that ends up inside the installer.

    python3 tools/licenses.py > src-tauri/windows/licenses.txt
"""
import glob, json, os, re, subprocess, sys
from collections import OrderedDict

HERE = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
ZIP = f'{HERE}/engine/7zip/DOC'
MODULES = f'{HERE}/ui/node_modules'


def read(path):
    with open(path, encoding='utf-8', errors='replace') as f:
        return f.read().replace('\r\n', '\n').strip()


def crates():
    meta = json.loads(subprocess.run(
        ['cargo', 'metadata', '--format-version', '1', '--filter-platform', 'x86_64-pc-windows-gnu', '--offline'],
        cwd=f'{HERE}/src-tauri', check=True, capture_output=True).stdout)
    packages = {p['id']: p for p in meta['packages']}
    nodes = {n['id']: n for n in meta['resolve']['nodes']}
    seen, queue = set(), [meta['resolve']['root']]
    while queue:
        node = queue.pop()
        if node in seen:
            continue
        seen.add(node)
        for dep in nodes[node]['deps']:
            if any(k['kind'] is None for k in dep['dep_kinds']):
                queue.append(dep['pkg'])
    seen = {i for i in seen if packages[i]['source']}  # not our own
    for package in sorted((packages[i] for i in seen), key=lambda p: (p['name'], p['version'])):
        folder = os.path.dirname(package['manifest_path'])
        found = sorted(f for f in glob.glob(f'{folder}/*')
                       if re.match(r'(licen[cs]e|copying|notice|unlicense)', os.path.basename(f), re.I) and os.path.isfile(f))
        yield f"{package['name']} {package['version']}", package.get('license') or '', [read(f) for f in found]


fixed = [
    ('7-Zip 26.06, 7z.dll (Igor Pavlov): the sources are at https://www.7-zip.org and https://github.com/ip7z/7zip, used unchanged',
     'LGPL-2.1-or-later with the unRAR licence restriction, BSD-3-Clause, BSD-2-Clause', [read(f'{ZIP}/License.txt'), read(f'{ZIP}/unRarLicense.txt'), read(f'{ZIP}/copying.txt')]),
    ('PDF.js (Mozilla)', 'Apache-2.0', [read(f'{MODULES}/pdfjs-dist/LICENSE')]),
    ('JBIG2 decoder, OpenJPEG and qcms, as they come with PDF.js', 'BSD-3-Clause, BSD-2-Clause, MIT',
     [read(f'{MODULES}/pdfjs-dist/wasm/{n}') for n in ('LICENSE_JBIG2', 'LICENSE_OPENJPEG', 'LICENSE_QCMS')]),
    ('Exo 2 (The Exo 2 Project Authors)', 'OFL-1.1', [read(f'{HERE}/ui/src/dash/fonts/OFL.txt')]),
    ('Rubik (The Rubik Project Authors)', 'OFL-1.1', [read(f'{HERE}/ui/src/dash/fonts/OFL-Rubik.txt')]),
    ('Phosphor Icons', 'MIT', [read(f'{MODULES}/@phosphor-icons/core/LICENSE')]),
    ('Svelte', 'MIT', [read(f'{MODULES}/svelte/LICENSE.md')]),
    ('Microsoft Edge WebView2 SDK, WebView2Loader.dll (Microsoft Corporation)',
     'https://www.nuget.org/packages/Microsoft.Web.WebView2/', []),
    ('Tauri JavaScript API', 'Apache-2.0 OR MIT', []),
]
everything = fixed + list(crates())

texts = OrderedDict()
for name, _, found in everything:
    for text in found:
        key = re.sub(r'\s+', ' ', text)
        texts.setdefault(key, (text, []))[1].append(name)

out = ['STAQ', '', 'STAQ includes the open-source components listed here, each under its own licence. Many thanks to their authors.', '',
       'RAR archives are written by code of our own that takes nothing from RAR or UnRAR; 7-Zip reads them.', '', '']
out += [f'{name}  ({licence})' if licence else name for name, licence, _ in everything]
for text, names in texts.values():
    out += ['', '', '=' * 78, ', '.join(names), '=' * 78, '', text]
# Notepad is what opens this
sys.stdout.buffer.write(b'\xef\xbb\xbf' + '\r\n'.join('\n'.join(out).split('\n')).encode() + b'\r\n')
