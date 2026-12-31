"""Writes the update manifests the apps read: updates/android.json, desktop.json and extension.json.

Each app releases under tags of its own: Android `v…` (or `android-v…`), the desktop app `desktop-v…`, the
extension `extension-v…`. A manifest lists that app's releases, newest first, with the fields of GitHub's release
API that the apps already read, so the same parsers work on both:

    {"schema": 1, "app": "android", "generated_at": "…", "releases": [{"tag_name": …, "assets": [...]}, …]}

The landing page workflow runs this when it deploys, so the files are served next to the site:
https://kcik-tv.xacnio.dev/updates/android.json

    python scripts/update_manifests.py OUT_DIR [--repo owner/name] [--downloads DIR]

With --downloads it also writes one page per download that sends the browser to that file of the newest release,
so a link never needs a version: https://kcik-tv.xacnio.dev/download/windows-x64 (the README's buttons). A file
no release has yet sends to the site's download section.

GITHUB_TOKEN or GH_TOKEN, when set, is sent to the API for a higher rate limit. It is never printed.
"""

import argparse
import datetime
import json
import os
import pathlib
import re
import sys
import urllib.request

APPS = ('android', 'desktop', 'extension')
KEEP = 30  # Releases per app; the apps read the newest few.


def app_of(tag):
    """Which app a release tag belongs to, or None."""
    tag = (tag or '').strip().lower()
    if tag.startswith('desktop-'):
        return 'desktop'
    if tag.startswith('extension-'):
        return 'extension'
    if tag.startswith('android-') or (tag.startswith('v') and tag[1:2].isdigit()):
        return 'android'
    return None


def fetch_releases(repo):
    token = os.environ.get('GITHUB_TOKEN') or os.environ.get('GH_TOKEN')
    releases = []
    for page in range(1, 6):
        req = urllib.request.Request(
            f'https://api.github.com/repos/{repo}/releases?per_page=100&page={page}',
            headers={'Accept': 'application/vnd.github+json', 'User-Agent': 'kciktv-update-manifests'},
        )
        if token:
            req.add_header('Authorization', f'Bearer {token}')
        with urllib.request.urlopen(req, timeout=30) as res:
            batch = json.load(res)
        releases.extend(batch)
        if len(batch) < 100:
            break
    return releases


# A release's download buttons (scripts/desktop_notes.py, android_notes.py): the apps download by themselves, and
# the Android update dialog of 3.0.1 and older shows the notes as plain text.
DOWNLOADS_PART = re.compile(r'\n*<!-- downloads -->.*?<!-- /downloads -->\n*', re.S)


def slim(release):
    """The fields the apps read. Text fields are never null: the Android parser has no nullable ones."""
    return {
        'tag_name': release['tag_name'],
        'name': release.get('name') or release['tag_name'],
        'body': DOWNLOADS_PART.sub('\n\n', release.get('body') or '').strip(),
        'html_url': release.get('html_url') or '',
        'prerelease': bool(release.get('prerelease')),
        'draft': False,
        'published_at': release.get('published_at') or '',
        'assets': [
            {
                'name': a['name'],
                'browser_download_url': a['browser_download_url'],
                'size': a.get('size') or 0,
                'digest': a.get('digest'),
            }
            for a in release.get('assets') or []
        ],
    }


# The ABIs an Android release has an APK of, next to the universal one: KCIKTV-<version>-<abi>.apk. The universal
# one is KCIKTV-<version>-all.apk (KCIKTV-<version>.apk up to 3.0.1).
ABIS = ('arm64-v8a', 'armeabi-v7a', 'x86_64', 'x86')


def is_universal_apk(name):
    name = name.lower()
    return name.endswith('.apk') and not any(name.endswith(f'-{abi}.apk') for abi in ABIS)


def build(releases, now):
    out = {app: [] for app in APPS}
    for r in releases:
        app = app_of(r.get('tag_name'))
        if app and not r.get('draft') and r.get('published_at'):
            release = slim(r)
            if app == 'android':
                # Updaters up to 3.0.1 take a release's first APK: the universal one goes first.
                release['assets'].sort(key=lambda a: not is_universal_apk(a['name']))
            out[app].append(release)
    return {
        app: {
            'schema': 1,
            'app': app,
            'generated_at': now,
            'releases': sorted(items, key=lambda r: r['published_at'], reverse=True)[:KEEP],
        }
        for app, items in out.items()
    }


# The download pages: name → (app, the file's end, or a test of its name). The universal APK is the Android page;
# an ABI's page sends to the universal APK while no release has that ABI's APK.
DOWNLOADS = {
    'android': ('android', is_universal_apk),
    'android-arm64': ('android', '-arm64-v8a.apk'),
    'android-armv7': ('android', '-armeabi-v7a.apk'),
    'android-x86_64': ('android', '-x86_64.apk'),
    'android-x86': ('android', '-x86.apk'),
    'windows-x64': ('desktop', '_windows_x64_setup.exe'),
    'windows-arm64': ('desktop', '_windows_arm64_setup.exe'),
    'macos': ('desktop', '_macos_universal.dmg'),
    'linux-deb': ('desktop', '_linux_amd64.deb'),
    'linux-deb-arm64': ('desktop', '_linux_arm64.deb'),
    'linux-rpm': ('desktop', '_linux_x86_64.rpm'),
    'linux-rpm-arm64': ('desktop', '_linux_aarch64.rpm'),
    'linux-tar': ('desktop', '_linux_x86_64.tar.gz'),
    'linux-tar-arm64': ('desktop', '_linux_aarch64.tar.gz'),
    'extension': ('extension', '.zip'),
}
FALLBACK = '/#download'

PAGE = """<!doctype html>
<html lang="en"><head><meta charset="utf-8"><meta name="robots" content="noindex">
<meta http-equiv="refresh" content="0; url={url}"><title>Downloading KCIKTV</title>
<style>html{{background:#050505;color:#fff;font-family:system-ui,sans-serif}}a{{color:#53FC18}}</style></head>
<body><p>Downloading <a href="{url}">{name}</a>…</p><script>location.replace({url_js})</script></body></html>
"""


def write_downloads(manifests, out):
    """One page per download, pointing at that file of the app's newest release that has it."""
    import html
    for page, (app, end) in DOWNLOADS.items():
        test = end if callable(end) else lambda name, end=end: name.lower().endswith(end)
        releases = manifests[app]['releases']
        if page.startswith('android-'):
            # Only the newest Android release: an ABI's APK of an older one would be an older version.
            releases = [r for r in releases if any(is_universal_apk(a['name']) for a in r['assets'])][:1]
        found = next((a for r in releases for a in r['assets'] if test(a['name'])), None)
        if not found and page.startswith('android-'):
            found = next((a for r in releases for a in r['assets'] if is_universal_apk(a['name'])), None)
        url = found['browser_download_url'] if found else FALLBACK
        name = found['name'] if found else 'the download page'
        target = out / page
        target.mkdir(parents=True, exist_ok=True)
        (target / 'index.html').write_text(
            PAGE.format(url=html.escape(url), url_js=json.dumps(url), name=html.escape(name)), encoding='utf-8'
        )
        print(f'download/{page}: {name}')


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('out_dir')
    ap.add_argument('--repo', default=os.environ.get('GITHUB_REPOSITORY') or 'xacnio/kcik-tv-app')
    ap.add_argument('--downloads', help='also write the download pages here')
    args = ap.parse_args()
    now = datetime.datetime.now(datetime.timezone.utc).strftime('%Y-%m-%dT%H:%M:%SZ')
    manifests = build(fetch_releases(args.repo), now)
    out = pathlib.Path(args.out_dir)
    out.mkdir(parents=True, exist_ok=True)
    for app, manifest in manifests.items():
        (out / f'{app}.json').write_text(json.dumps(manifest, ensure_ascii=False, indent=1) + '\n', encoding='utf-8')
        newest = manifest['releases'][0]['tag_name'] if manifest['releases'] else 'none'
        print(f'{app}: {len(manifest["releases"])} releases, newest {newest}')
    if args.downloads:
        write_downloads(manifests, pathlib.Path(args.downloads))
    return 0


if __name__ == '__main__':
    sys.exit(main())
