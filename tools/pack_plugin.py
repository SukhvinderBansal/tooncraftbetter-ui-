"""Builds and packs plugins (docs/plugins.md, "Building it").

Each folder under plugins/ is a plugin: manifest.json, a Rust crate built against sdk/tooncraft-plugin
(to plugin.wasm), and optionally assets/, README.md, LICENSE and CHANGELOG.md. This builds each one
for wasm32-unknown-unknown and writes its .tooncraft-plugin file, the same bytes from the same sources
(entries in name order, one fixed date).

    python tools/pack_plugin.py [NAME...]           # into dist/
    python tools/pack_plugin.py --bundle [NAME...]  # into crates/core/bundled-plugins/, for the app

With --bundle, beside each file goes <name>.sources: the SHA-256 of the sources it was built from
(the plugin's folder and the SDK), which the core's tests hold the file to.
Needs Rust with the wasm32-unknown-unknown target.
"""

import hashlib
import io
import json
import os
import subprocess
import sys
import zipfile

ROOT = os.path.dirname(os.path.dirname(os.path.abspath(__file__)))
PLUGINS = os.path.join(ROOT, 'plugins')
SDK = os.path.join(ROOT, 'sdk', 'tooncraft-plugin')
BUNDLED = os.path.join(ROOT, 'crates', 'core', 'bundled-plugins')
DIST = os.path.join(ROOT, 'dist')
TARGET = os.environ.get('TOONCRAFT_PLUGIN_TARGET', os.path.join(ROOT, 'target', 'plugins'))
DATE = (1980, 1, 1, 0, 0, 0)
EXTRAS = ['README.md', 'LICENSE', 'CHANGELOG.md']


def files_under(folder, prefix=''):
    """The files under `folder` as (path with `/`, full path), in name order, without builds."""
    out = []
    for name in sorted(os.listdir(folder)):
        if name.startswith('.') or name in ('target', 'dist'):
            continue
        full = os.path.join(folder, name)
        if os.path.isdir(full):
            out.extend(files_under(full, prefix + name + '/'))
        else:
            out.append((prefix + name, full))
    return out


def sources_digest(name):
    """The SHA-256 of what plugin `name` is built from: its folder and the SDK, line ends as LF."""
    digest = hashlib.sha256()
    for root, label in ((os.path.join(PLUGINS, name), 'plugin/'), (SDK, 'sdk/')):
        for path, full in files_under(root):
            with open(full, 'rb') as f:
                data = f.read().replace(b'\r\n', b'\n')
            digest.update((label + path).encode())
            digest.update(len(data).to_bytes(8, 'little'))
            digest.update(data)
    return digest.hexdigest()


def build(name):
    """Plugin `name`'s module, built for release."""
    manifest = os.path.join(PLUGINS, name, 'Cargo.toml')
    subprocess.run(['cargo', 'build', '--release', '--target', 'wasm32-unknown-unknown', '--manifest-path', manifest,
                    '--target-dir', TARGET], check=True)
    crate = name.replace('-', '_')
    with open(os.path.join(TARGET, 'wasm32-unknown-unknown', 'release', crate + '.wasm'), 'rb') as f:
        return f.read()


def pack(name, code):
    """Plugin `name`'s file: its manifest, its module, its assets and extras."""
    folder = os.path.join(PLUGINS, name)
    entries = [('manifest.json', os.path.join(folder, 'manifest.json'))]
    assets = os.path.join(folder, 'assets')
    if os.path.isdir(assets):
        entries.extend(('assets/' + p, full) for p, full in files_under(assets))
    entries.extend((e, os.path.join(folder, e)) for e in EXTRAS if os.path.isfile(os.path.join(folder, e)))
    out = io.BytesIO()
    with zipfile.ZipFile(out, 'w') as z:
        def add(path, data):
            info = zipfile.ZipInfo(path, DATE)
            info.compress_type = zipfile.ZIP_DEFLATED
            info.external_attr = 0o100644 << 16
            z.writestr(info, data, compresslevel=9)
        with open(entries[0][1], 'rb') as f:
            text = f.read().replace(b'\r\n', b'\n')
        json.loads(text)
        add('manifest.json', text)
        add('plugin.wasm', code)
        for path, full in entries[1:]:
            with open(full, 'rb') as f:
                add(path, f.read())
    return out.getvalue()


def main(args):
    bundle = '--bundle' in args
    names = [a for a in args if not a.startswith('--')] or sorted(
        n for n in os.listdir(PLUGINS) if os.path.isfile(os.path.join(PLUGINS, n, 'manifest.json')))
    to = BUNDLED if bundle else DIST
    os.makedirs(to, exist_ok=True)
    for name in names:
        data = pack(name, build(name))
        with open(os.path.join(to, name + '.tooncraft-plugin'), 'wb') as f:
            f.write(data)
        if bundle:
            with open(os.path.join(to, name + '.sources'), 'w', newline='') as f:
                f.write(sources_digest(name) + '\n')
        print(f'{name}: {len(data)} bytes')


if __name__ == '__main__':
    main(sys.argv[1:])
