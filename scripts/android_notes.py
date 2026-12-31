"""The download buttons of an Android release: one APK per ABI and the universal one.

    android_notes.py VERSION TAG < "name size" lines        the downloads part, to stdout

VERSION is the files' version (3.0.2-abc1234): KCIKTV-<VERSION>-all.apk is the universal APK,
KCIKTV-<VERSION>-<abi>.apk an ABI's. A file the release has no copy of gets no button. The part sits between the
markers of desktop_notes.py: the update manifests leave it out, the apps download by themselves.
"""

import os
import sys
from urllib.parse import quote

from desktop_notes import END, START, badge

REPO = os.environ.get('GITHUB_REPOSITORY') or 'xacnio/kcik-tv-app'
GREEN = '3DDC84'  # The Android logo's.

# One row per kind of device: its name, who it is for, and its buttons (the file's end, the button's text).
ROWS = [
    ('Phones and tablets', 'Android 6.0 or later', [
        ('-arm64-v8a.apk', 'ARM64'),
        ('-armeabi-v7a.apk', 'ARMv7'),
    ]),
    ('Android TV, TV boxes', 'or when you are not sure', [
        ('-all.apk', 'Universal'),
    ]),
    ('Emulators, x86 Chromebooks', 'Intel and AMD', [
        ('-x86_64.apk', 'x86_64'),
        ('-x86.apk', 'x86'),
    ]),
]


def downloads(version, tag, sizes):
    url = f'https://github.com/{REPO}/releases/download/{tag}/'
    rows = []
    for name, who, files in ROWS:
        buttons = []
        for suffix, text in files:
            file = f'KCIKTV-{version}{suffix}'
            if file in sizes:
                label = f'{text} · {round(sizes[file] / 1048576)} MB'
                buttons.append(f'[![{label}]({badge(label, "android", GREEN)})]({url}{quote(file)} "{file}")')
        if buttons:
            rows.append(f'| **{name}**<br><sub>{who}</sub> | {" ".join(buttons)} |')
    if not rows:
        return ''
    return '\n'.join([
        START,
        '## ⬇️ Download',
        '',
        '| Device | APK |',
        '| :-- | :-- |',
        *rows,
        '',
        '**Which one?** Almost every phone of the last years is **ARM64**; ARMv7 is for old and low-end ones. '
        '**Universal** runs on every device, at twice the size. Already have KCIKTV? It updates itself and downloads '
        'the file for your device.',
        END,
    ])


def main():
    if len(sys.argv) != 3:
        raise SystemExit(__doc__)
    version, tag = sys.argv[1], sys.argv[2]
    sizes = {}
    for line in sys.stdin:
        parts = line.split()
        if len(parts) == 2:
            sizes[parts[0]] = int(parts[1])
    text = downloads(version, tag, sizes)
    if text:
        sys.stdout.write(text + '\n')


if __name__ == '__main__':
    main()
