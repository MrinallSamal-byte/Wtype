#!/usr/bin/env python3
"""Build a local Debian package. Never installs, signs, tags or publishes."""
import argparse
import os
import json
from pathlib import Path
import shutil
import subprocess
import tempfile
import tomllib

root = Path(__file__).resolve().parents[1]
parser = argparse.ArgumentParser()
parser.add_argument('--binary', type=Path, default=root / 'target/release/wtype-voice')
args = parser.parse_args()
binary = args.binary.resolve()
if not binary.is_file():
    parser.error('Build first with cargo build --locked --release')
version = tomllib.loads((root / 'Cargo.toml').read_text())['package']['version']
arch = subprocess.check_output(['dpkg', '--print-architecture'], text=True).strip()
if arch != 'amd64':
    parser.error('Only amd64 packaging has been prepared')
epoch = int(os.environ.get('SOURCE_DATE_EPOCH', '0'))
if epoch <= 0:
    parser.error('Set SOURCE_DATE_EPOCH to the source commit timestamp')
out = root / 'dist'
out.mkdir(exist_ok=True)
with tempfile.TemporaryDirectory(prefix='wtype-voice-package-') as scratch:
    work = Path(scratch)
    stage = work / 'stage'
    def install(source, target, mode=0o644):
        dest = stage / target
        dest.parent.mkdir(parents=True, exist_ok=True)
        shutil.copyfile(source, dest)
        dest.chmod(mode)
    install(binary, 'usr/bin/wtype-voice', 0o755)
    install(root / 'resources/app.wtype.linux.desktop', 'usr/share/applications/app.wtype.linux.desktop')
    install(root / 'resources/app.wtype.linux.metainfo.xml', 'usr/share/metainfo/app.wtype.linux.metainfo.xml')
    install(root / 'resources/app.wtype.linux.svg', 'usr/share/icons/hicolor/scalable/apps/app.wtype.linux.svg')
    for font in sorted((root.parent / 'Resources/Fonts').iterdir()):
        install(font, 'usr/share/fonts/truetype/wtype-voice/' + font.name)
    install(root.parent / 'LICENSE', 'usr/share/doc/wtype-voice/copyright')
    install(root / 'README.md', 'usr/share/doc/wtype-voice/README.md')
    installed_readme = stage / 'usr/share/doc/wtype-voice/README.md'
    installed_readme.write_text(installed_readme.read_text().replace('../docs/linux/', 'linux/'))
    for document in (root.parent / 'docs/linux').glob('*.md'):
        install(document, Path('usr/share/doc/wtype-voice/linux') / document.name)
    metadata = json.loads(subprocess.check_output(['cargo', 'metadata', '--locked', '--offline', '--format-version', '1', '--filter-platform', 'x86_64-unknown-linux-gnu', '--manifest-path', str(root / 'Cargo.toml')]))
    nodes = {node['id']: node for node in metadata['resolve']['nodes']}
    reachable = set()
    pending = [metadata['resolve']['root']]
    while pending:
        current = pending.pop()
        if current in reachable:
            continue
        reachable.add(current)
        pending.extend(dep['pkg'] for dep in nodes[current]['deps'])
    for package in metadata['packages']:
        if package['source'] is None or package['id'] not in reachable:
            continue
        source = Path(package['manifest_path']).parent
        notice_files = [p for p in source.iterdir() if p.is_file() and p.name.lower().startswith(('license', 'copying', 'notice', 'copyright'))]
        license_dir = source / 'LICENSES'
        if license_dir.is_dir():
            notice_files += [p for p in license_dir.rglob('*') if p.is_file()]
        if not notice_files:
            source = root / 'packaging/licenses' / (package['name'] + '-' + package['version'])
            notice_files = list(source.glob('LICENSE*'))
        if not notice_files:
            raise SystemExit('Missing license files: ' + package['name'])
        for notice in notice_files:
            target = Path('usr/share/doc/wtype-voice/licenses') / (package['name'] + '-' + package['version']) / notice.relative_to(source)
            install(notice, target)
    install(root.parent / 'docs/linux/DEPENDENCIES.md', 'usr/share/doc/wtype-voice/DEPENDENCIES.md')
    # shlibdeps uses the build host's installed library metadata, not guessed ABI floors.
    (work / 'debian').mkdir()
    (work / 'debian/control').write_text('Source: wtype-voice\nMaintainer: Mrinall Samal <maintainers@example.invalid>\n\nPackage: wtype-voice\nArchitecture: amd64\nDescription: Native Linux dictation client\n')
    deps = subprocess.check_output(['dpkg-shlibdeps', '-O', '-e' + str(stage / 'usr/bin/wtype-voice')], cwd=work, text=True).strip()
    if not deps.startswith('shlibs:Depends='):
        raise SystemExit('Could not derive runtime library dependencies')
    depends = deps.removeprefix('shlibs:Depends=')
    (stage / 'DEBIAN').mkdir()
    (stage / 'DEBIAN/control').write_text(
        f'Package: wtype-voice\nVersion: {version}\nArchitecture: {arch}\n'
        'Maintainer: Mrinall Samal <maintainers@example.invalid>\n'
        f'Depends: {depends}, libonnxruntime1.23 | libonnxruntime1.21 | libonnxruntime\nRecommends: xdg-desktop-portal, libasound2-plugins, at-spi2-core, xclip, ffmpeg\nSuggests: xdotool, wtype\n'
        'Section: utils\nPriority: optional\n'
        'Description: Native Linux dictation client (development)\n'
        ' Direct providers, background dictation and optional accessibility insertion.\n'
        ' Desktop integration is incomplete; see the Linux status document.\n')
    for p in sorted(stage.rglob('*')):
        os.utime(p, (epoch, epoch))
    os.utime(stage, (epoch, epoch))
    output = out / f'wtype-voice_{version}_{arch}.deb'
    subprocess.run(['dpkg-deb', '--root-owner-group', '-Zxz', '--build', str(stage), str(output)], check=True)
    print(output)
