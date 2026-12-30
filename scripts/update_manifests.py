"""Writes the update manifests the apps read: updates/android.json, desktop.json and extension.json.

Each app releases under tags of its own: Android `v…` (or `android-v…`), the desktop app `desktop-v…`, the
extension `extension-v…`. A manifest lists that app's releases, newest first, with the fields of GitHub's release
API that the apps already read, so the same parsers work on both:

    {"schema": 1, "app": "android", "generated_at": "…", "releases": [{"tag_name": …, "assets": [...]}, …]}

The landing page workflow runs this when it deploys, so the files are served next to the site:
https://xacnio.github.io/kcik-tv-app/updates/android.json

    python scripts/release/update_manifests.py OUT_DIR [--repo owner/name]

GITHUB_TOKEN or GH_TOKEN, when set, is sent to the API for a higher rate limit. It is never printed.
"""

import argparse
import datetime
import json
import os
import pathlib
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


def slim(release):
    """The fields the apps read. Text fields are never null: the Android parser has no nullable ones."""
    return {
        'tag_name': release['tag_name'],
        'name': release.get('name') or release['tag_name'],
        'body': release.get('body') or '',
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


def build(releases, now):
    out = {app: [] for app in APPS}
    for r in releases:
        app = app_of(r.get('tag_name'))
        if app and not r.get('draft') and r.get('published_at'):
            out[app].append(slim(r))
    return {
        app: {
            'schema': 1,
            'app': app,
            'generated_at': now,
            'releases': sorted(items, key=lambda r: r['published_at'], reverse=True)[:KEEP],
        }
        for app, items in out.items()
    }


def main():
    ap = argparse.ArgumentParser()
    ap.add_argument('out_dir')
    ap.add_argument('--repo', default=os.environ.get('GITHUB_REPOSITORY') or 'xacnio/kcik-tv-app')
    args = ap.parse_args()
    now = datetime.datetime.now(datetime.timezone.utc).strftime('%Y-%m-%dT%H:%M:%SZ')
    manifests = build(fetch_releases(args.repo), now)
    out = pathlib.Path(args.out_dir)
    out.mkdir(parents=True, exist_ok=True)
    for app, manifest in manifests.items():
        (out / f'{app}.json').write_text(json.dumps(manifest, ensure_ascii=False, indent=1) + '\n', encoding='utf-8')
        newest = manifest['releases'][0]['tag_name'] if manifest['releases'] else 'none'
        print(f'{app}: {len(manifest["releases"])} releases, newest {newest}')
    return 0


if __name__ == '__main__':
    sys.exit(main())
