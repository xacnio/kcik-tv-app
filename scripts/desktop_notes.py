"""The release notes of a desktop release.

On top, what's new: apps/desktop/release-notes.md, when its first line names this version (so the last
release's text never goes out again). Then the downloads, as buttons for the files the release has, help for the
first start, and the commits since the previous desktop release, folded.

    desktop_notes.py notes VERSION TAG [PREV_TAG] < asset names        the whole text, to stdout
    desktop_notes.py downloads BODY_FILE VERSION TAG < asset names     the downloads part of BODY_FILE, again

The downloads part sits between two markers, so a file added later (desktop-windows-arm64.yml) gets its button.
"""

import base64
import os
import subprocess
import sys
from pathlib import Path
from urllib.parse import quote

ROOT = Path(__file__).resolve().parent.parent
REPO = os.environ.get('GITHUB_REPOSITORY') or 'xacnio/kcik-tv-app'
START, END = '<!-- downloads -->', '<!-- /downloads -->'

# The buttons: dark, with the logo in its own color and white text, on GitHub's light and dark pages alike.
BUTTON = '24292F'

# Simple Icons has no Windows logo any more: the four panes, in Windows blue.
WINDOWS_SVG = (
    '<svg xmlns="http://www.w3.org/2000/svg" viewBox="0 0 24 24"><path fill="#00A4EF" '
    'd="M3 3h8.5v8.5H3zM12.5 3H21v8.5h-8.5zM3 12.5h8.5V21H3zM12.5 12.5H21V21h-8.5z"/></svg>'
)
WINDOWS_LOGO = 'data:image/svg+xml;base64,' + base64.b64encode(WINDOWS_SVG.encode()).decode()

# One row per system: its name, who it is for, its logo and the logo's color, and its buttons (the file's end, the
# button's text).
ROWS = [
    ('Windows', 'Windows 10 and 11', WINDOWS_LOGO, '00A4EF', [
        ('_windows_x64_setup.exe', 'Setup · x64'),
        ('_windows_arm64_setup.exe', 'Setup · ARM64'),
    ]),
    ('macOS', 'Apple silicon and Intel', 'apple', 'FFFFFF', [
        ('_macos_universal.dmg', 'dmg · Universal'),
    ]),
    ('Ubuntu, Debian, Mint', '.deb package', 'ubuntu', 'E95420', [
        ('_linux_amd64.deb', 'deb · x64'),
        ('_linux_arm64.deb', 'deb · ARM64'),
    ]),
    ('Fedora, openSUSE', '.rpm package', 'fedora', '51A2DA', [
        ('_linux_x86_64.rpm', 'rpm · x64'),
        ('_linux_aarch64.rpm', 'rpm · ARM64'),
    ]),
    ('Other Linux', 'tar.gz, run kciktv', 'linux', 'FCC624', [
        ('_linux_x86_64.tar.gz', 'tar.gz · x64'),
        ('_linux_aarch64.tar.gz', 'tar.gz · ARM64'),
    ]),
]


def badge(text, logo, logo_color):
    """A shields.io button: dashes and underscores doubled, the rest URL-encoded."""
    text = text.replace('-', '--').replace('_', '__')
    return (
        f'https://img.shields.io/badge/-{quote(text)}-{BUTTON}?style=for-the-badge'
        f'&logo={quote(logo, safe="")}&logoColor={logo_color}'
    )


def downloads(version, tag, assets):
    url = f'https://github.com/{REPO}/releases/download/{tag}/'
    rows = []
    for name, who, logo, color, files in ROWS:
        buttons = []
        for suffix, text in files:
            file = f'KCIKTV_{version}{suffix}'
            if file in assets:
                buttons.append(f'[![{text}]({badge(text, logo, color)})]({url}{quote(file)} "{file}")')
        if buttons:
            rows.append(f'| **{name}**<br><sub>{who}</sub> | {" ".join(buttons)} |')
    if not rows:
        return f'{START}\n{END}'
    return '\n'.join([
        START,
        '## ⬇️ Download',
        '',
        '| System | Download |',
        '| :-- | :-- |',
        *rows,
        '',
        '**Not sure which one?** Most PCs are **x64**. ARM64 is for ARM laptops (Snapdragon on Windows, ARM boards on '
        'Linux). The Mac dmg runs on every Mac.',
        END,
    ])


FIRST_START = '''### First start
- **Windows:** the setup needs no admin rights. If SmartScreen says "Windows protected your PC", choose **More info → Run anyway**.
- **macOS:** open the dmg and drag KCIKTV to Applications. The first time, right-click KCIKTV and choose **Open** (or System Settings → Privacy & Security → **Open Anyway**).
- **Linux:** open the package with your software installer, or unpack the tar.gz and run `kciktv`.

The app updates itself from these releases. `SHA256SUMS.txt` lists every file's checksum. An Android APK attached here is only for older Android versions that look for updates in the newest release; get the Android app from its own release.

KCIKTV is unofficial and not affiliated with Kick. Use it at your own risk.'''


def whats_new(version):
    notes = ROOT / 'apps/desktop/release-notes.md'
    if notes.is_file():
        text = notes.read_text(encoding='utf-8').strip()
        if text and version in text.splitlines()[0]:
            return text
    return f'## KCIKTV Desktop {version}'


def commits(prev):
    if not prev:
        return ''
    log = subprocess.run(
        ['git', 'log', '--pretty=format:- %s', f'{prev}..HEAD', '--', 'apps/desktop', 'crates', 'vendor', 'Cargo.toml',
         'Cargo.lock'],
        cwd=ROOT, capture_output=True, text=True, check=True,
    ).stdout.strip()
    if not log:
        return ''
    since = prev.removeprefix('desktop-v')
    return f'<details>\n<summary>All changes since {since}</summary>\n\n{log}\n\n</details>'


def main():
    mode, args = sys.argv[1], sys.argv[2:]
    assets = {line.strip() for line in sys.stdin if line.strip()}
    if mode == 'notes':
        version, tag = args[0], args[1]
        prev = args[2] if len(args) > 2 else ''
        parts = [whats_new(version), downloads(version, tag, assets), FIRST_START, commits(prev)]
        sys.stdout.write('\n\n'.join(p for p in parts if p) + '\n')
    elif mode == 'downloads':
        body_file, version, tag = Path(args[0]), args[1], args[2]
        body = body_file.read_text(encoding='utf-8')
        if START not in body or END not in body:
            raise SystemExit(f'{body_file} has no downloads part')
        head, rest = body.split(START, 1)
        tail = rest.split(END, 1)[1]
        body_file.write_text(head + downloads(version, tag, assets) + tail, encoding='utf-8')
    else:
        raise SystemExit(__doc__)


if __name__ == '__main__':
    main()
