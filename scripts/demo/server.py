"""A local stand-in for Kick with made-up channels, for the site's screenshots.

    python scripts/demo/make_assets.py        # pictures and the test video, once
    python scripts/demo/server.py             # HTTP on 8787, chat socket on 8788
    KCIKTV_DEMO_SERVER=http://127.0.0.1:8787 target/debug/kciktv.exe

In demo mode the apps send every request here as /h/<host><path> (kciktv-core's http::demo_target), so nothing
reaches Kick. Every name, picture and message is invented. Request headers are never logged (the apps may send a
token).
"""

import urllib.request
import asyncio
import json
import os
import random
import threading
import time
from http.server import BaseHTTPRequestHandler, ThreadingHTTPServer
from urllib.parse import parse_qs, urlparse

import websockets
from websockets.asyncio.server import serve

HERE = os.path.dirname(os.path.abspath(__file__))
OUT = os.path.join(HERE, 'out')
HTTP_PORT = int(os.environ.get('DEMO_HTTP_PORT', '8787'))
WS_PORT = int(os.environ.get('DEMO_WS_PORT', '8788'))
START = time.time()

CATEGORIES = [
    # id, slug, name, viewers, parent: Kick's own categories, so their pictures are Kick's too.
    (8, 'grand-theft-auto-v', 'Grand Theft Auto V (GTA)', 184300, 'games'),
    (15, 'just-chatting', 'Just Chatting', 236900, 'irl'),
    (1552, 'counter-strike-2', 'Counter-Strike 2', 97400, 'games'),
    (8549, 'irl', 'IRL', 120500, 'irl'),
    (64, 'valorant', 'VALORANT', 41700, 'games'),
    (10, 'minecraft', 'Minecraft', 33900, 'games'),
    (3, 'fortnite', 'Fortnite', 28800, 'games'),
    (32, 'art', 'Art', 9600, 'irl'),
    (453, 'music-production', 'Music Production', 6200, 'irl'),
]
KICK_PICTURES = {}
KICK_BANNERS = 'https://files.kick.com/images/subcategories/'
BANNER = {
    'grand-theft-auto-v': '8/banner/conversion/dfc3bcf9-6dd1-4f88-bdac-066f17b7d14d-banner.webp',
    'just-chatting': '15/banner/conversion/5546d68b-e9f9-49f9-a658-9d2ece637064-banner.webp',
    'counter-strike-2': '1552/banner/conversion/coaczd-banner.webp',
    'irl': '8549/banner/conversion/7cea5198-c89c-438e-a94f-f2ead386829b-banner.webp',
    'valorant': '64/banner/conversion/cocqbp-banner.webp',
    'minecraft': '10/banner/conversion/co8fu7-banner.webp',
    'fortnite': '3/banner/conversion/4de5bb06-8538-419c-8ad3-3ccdd5809f0c-banner.webp',
    'art': '32/banner/conversion/ff83f6c6-a31c-41b9-87c8-af4f5509e626-banner.webp',
    'music-production': '453/banner/conversion/88af1345-dde9-49fe-bf87-e41d0c6ce073-banner.webp',
}
CAT = {c[1]: c for c in CATEGORIES}

CHANNELS = [
    # slug, name, category, viewers (0: offline), scene, title, language, tags
    ('kaanplays', 'kaanplays', 'grand-theft-auto-v', 21412, 'dusk', 'Sunset ranked, road to the top 100 · !schedule', 'English', ['Roleplay', 'English']),
    ('nightowl', 'NightOwl', 'just-chatting', 12140, 'berry', 'Late night talk, your questions', 'English', ['Chill', 'English']),
    ('pixelrun', 'pixelrun', 'counter-strike-2', 8310, 'arena', 'Faceit level 10 grind, road to 3000', 'English', ['FPS', 'Competitive']),
    ('miradraws', 'mira.draws', 'art', 3240, 'forest', 'Painting a forest from scratch', 'English', ['Art', 'Cozy']),
    ('solace', 'solace', 'music-production', 940, 'ocean', 'Lo-fi piano requests', 'English', ['Music', 'Piano']),
    ('emberfox', 'EmberFox', 'valorant', 6720, 'ember', 'Radiant climb, every round counts', 'English', ['FPS']),
    ('northstar', 'northstar', 'irl', 2180, 'ice', 'Walking across a frozen lake', 'English', ['Travel', 'Outdoors']),
    ('lumen', 'lumen', 'minecraft', 4410, 'gold', 'Building a whole village in one stream', 'English', ['Building']),
    ('quietkeys', 'quietkeys', 'irl', 1560, 'slate', 'Rainy city walk, no talking', 'English', ['ASMR', 'Walk']),
    ('tobi', 'tobi', 'irl', 0, 'slate', 'Back tomorrow', 'English', []),
    ('vexa', 'vexa', 'valorant', 0, 'neon', 'Offline', 'English', []),
]
CH = {c[0]: c for c in CHANNELS}
CHANNEL_ID = {c[0]: 5000 + i for i, c in enumerate(CHANNELS)}
CHATROOM_ID = {c[0]: 7000 + i for i, c in enumerate(CHANNELS)}
BY_CHATROOM = {v: k for k, v in CHATROOM_ID.items()}
BY_ID = {v: k for k, v in CHANNEL_ID.items()}
LIVE = [c for c in CHANNELS if c[3] > 0]
FOLLOWED = ['kaanplays', 'nightowl', 'pixelrun', 'miradraws', 'solace', 'tobi', 'vexa']
ME = {'id': 1000, 'username': 'demo_user', 'slug': 'demo_user'}

CHATTERS = [
    ('deniz_k', '#60A5FA', ['subscriber']), ('Rook', '#F472B6', []), ('arda', '#FBBF24', ['vip', 'subscriber']),
    ('luna', '#C084FC', ['og']), ('cem', '#38BDF8', []), ('Nox', '#FB923C', ['subscriber']),
    ('eda', '#4ADE80', []), ('Kyro', '#F87171', ['moderator']),
]
EMOTES = ['laugh', 'love', 'fire', 'gg', 'wow', 'sad', 'cool', 'hype', 'clap', 'heart']
EMOTE_ID = {name: 900 + i for i, name in enumerate(EMOTES)}
LINES = [
    'that smoke was perfect', 'left route again? [emote:900:laugh]', 'GG [emote:902:fire][emote:902:fire]',
    'first time here, chat is so fast', 'what sens do you use', 'captions are actually good lol',
    'this song is so good', '[emote:907:hype][emote:907:hype][emote:907:hype]', 'clean', 'no way he hit that',
    'hello from Istanbul', 'the sunset in this map is unreal', 'mods can we get a !schedule', 'W stream',
    'how long have you been live?', '[emote:903:gg]', 'that was so close', 'lets gooo [emote:908:clap]',
    'can you show the settings', 'chat is cozy today [emote:909:heart]',
    '@demo_user did you see that?', '@demo_user gg [emote:902:fire]',
]


def iso(seconds_ago=0):
    return time.strftime('%Y-%m-%dT%H:%M:%SZ', time.gmtime(time.time() - seconds_ago))


class World:
    """URLs for one request: pictures and video are served from the address the app used."""

    def __init__(self, host):
        self.base = f'http://{host}'
        self.ws_host = host.split(':')[0]

    def img(self, kind, name):
        ext = 'png' if kind in ('avatars', 'emotes') else 'jpg'
        return f'{self.base}/img/{kind}/{name}.{ext}'

    def avatar(self, slug):
        return self.img('avatars', slug)

    def clips(self, only=None):
        titles = ['no way he hit that', 'the chat went silent', 'clean ace', 'that timing though',
                  'he did not see it coming', 'best moment of the night', 'wait for it', 'perfect landing']
        out = []
        for i, c in enumerate(CHANNELS[:9]):
            slug = c[0]
            if only and slug != only:
                continue
            cat = CAT[c[2]]
            out.append({
                'id': f'clip_{slug}', 'title': titles[i % len(titles)], 'duration': 30,
                'playback_url': f'{self.base}/hls/master.m3u8', 'thumbnail_url': self.img('thumbs', c[4]),
                'views_count': 48_000 - i * 4_700, 'likes_count': 900 - i * 80, 'is_mature': False,
                'created_at': iso(86_400 * (i + 1)),
                'category': {'id': cat[0], 'name': cat[2], 'slug': cat[1]},
                'creator': {'id': 9000 + i, 'username': CHATTERS[i % len(CHATTERS)][0], 'slug': CHATTERS[i % len(CHATTERS)][0].lower()},
                'channel': {'id': CHANNEL_ID[slug], 'username': c[1], 'slug': slug, 'profile_picture': self.avatar(slug), 'is_verified': i < 3},
            })
        return out

    def thumb(self, slug):
        return {'src': self.img('thumbs', CH[slug][4]), 'srcset': self.img('thumbs', CH[slug][4]) + ' 640w'}

    def category(self, slug, full=True):
        cid, cslug, name, viewers, parent = CAT[slug]
        c = {'id': cid, 'name': name, 'slug': cslug, 'tags': [], 'viewers': viewers}
        if full:
            pic = KICK_BANNERS + BANNER[cslug]
            c.update({
                'category_id': 1 if parent == 'games' else 2, 'description': None, 'deleted_at': None,
                'is_mature': False, 'is_fallback': False,
                'banner': {'src': pic, 'srcset': pic + ' 285w', 'url': pic},  # Kick sends src/srcset or url/responsive, never all
                'category': {'id': 1 if parent == 'games' else 2, 'name': 'Games' if parent == 'games' else 'IRL',
                             'slug': parent, 'icon': ''},
            })
        return c

    def live_card(self, c):
        slug, name, cat, viewers, scene, title, lang, tags = c
        return {
            'id': f'ls-{slug}', 'title': title, 'translated_title': title, 'viewer_count': viewers,
            'show_view_count': True, 'thumbnail': self.thumb(slug), 'start_time': iso(3 * 3600 + len(slug) * 400),
            'channel': {'id': CHANNEL_ID[slug], 'slug': slug, 'profile_pic': self.avatar(slug), 'username': name},
            'category': {'id': CAT[cat][0], 'name': CAT[cat][2], 'slug': cat}, 'language': 'en',
            'caption_language_codes': [], 'is_mature': False, 'tags': tags,
        }

    def livestream(self, slug):
        c = CH[slug]
        if not c[3]:
            return None
        return {
            'id': 80000 + CHANNEL_ID[slug], 'slug': f'{slug}-live', 'channel_id': CHANNEL_ID[slug],
            'created_at': iso(3 * 3600), 'session_title': c[5], 'is_live': True, 'risk_level_id': None,
            'start_time': time.strftime('%Y-%m-%d %H:%M:%S', time.gmtime(time.time() - 3 * 3600)),
            'source': None, 'twitch_channel': None, 'duration': 0, 'language': c[6], 'is_mature': False,
            # `viewers` is an alias of `viewer_count` in the core: sending both fails the whole object.
            'viewer_count': c[3], 'thumbnail': self.thumb(slug), 'lang_iso': 'en', 'tags': c[7],
            'vod_id': f'vod-{CHANNEL_ID[slug]}-live',  # the live broadcast's video, what a live clip is made from
            'categories': [self.category(c[2])], 'category': self.category(c[2]),
            'playback_url': self.playback(),
        }

    def playback(self):
        return f'{self.base}/hls/master.m3u8'

    def recording(self):
        """The test video as a finished 3-minute recording (a clip draft's video, seekable)."""
        return f'{self.base}/hls/vod.m3u8'

    def channel(self, slug):
        c = CH[slug]
        cid = CHANNEL_ID[slug]
        banner = self.img('banners', slug if slug in ('kaanplays', 'nightowl', 'pixelrun', 'miradraws') else 'kaanplays')
        return {
            'id': cid, 'user_id': cid + 100000, 'slug': slug, 'is_banned': False,
            'playback_url': self.playback() if c[3] else None, 'vod_enabled': True, 'subscription_enabled': True,
            'is_affiliate': True, 'followers_count': str(12000 + c[3] * 9), 'subscriber_badges': [],
            'banner_image': {'url': banner}, 'livestream': self.livestream(slug), 'role': None, 'muted': False,
            'follower_badges': [], 'offline_banner_image': {'src': banner, 'srcset': banner}, 'verified': c[3] > 5000,
            'recent_categories': [self.category(c[2])], 'can_host': True,
            'user': {'id': cid + 100000, 'username': c[1], 'bio': 'Streaming most nights. Be kind in chat.',
                     'instagram': '', 'twitter': '', 'youtube': '', 'discord': '', 'tiktok': '', 'facebook': '',
                     'club': '', 'profile_pic': self.avatar(slug)},
            'chatroom': {'id': CHATROOM_ID[slug], 'chatable_type': 'App\\Models\\Channel', 'channel_id': cid,
                         'chat_mode_old': 'public', 'chat_mode': 'public', 'slow_mode': False, 'chatable_id': cid,
                         'followers_mode': False, 'subscribers_mode': False, 'emotes_mode': False,
                         'message_interval': 0, 'following_min_duration': 0},
        }

    def sender(self, who):
        name, color, badges = who
        kinds = {'subscriber': ('subscriber', 'Subscriber', 6), 'vip': ('vip', 'VIP', None),
                 'og': ('og', 'OG', None), 'moderator': ('moderator', 'Moderator', None)}
        out = []
        for b in badges:
            t, text, count = kinds[b]
            out.append({'type': t, 'text': text, **({'count': count} if count else {})})
        return {'id': 3000 + abs(hash(name)) % 10000, 'username': name, 'slug': name.lower(),
                'identity': {'color': color, 'badges': out, 'badges_v2': []}}

    def message(self, chatroom, who, text, ago=0, history=False):
        m = {
            'id': f'demo-{random.getrandbits(48):012x}', 'content': text, 'type': 'message',
            'created_at': iso(ago), 'sender': self.sender(who),
        }
        if history:
            m.update({'chat_id': BY_CHATROOM.get(chatroom) and CHANNEL_ID[BY_CHATROOM[chatroom]],
                      'user_id': m['sender']['id'], 'metadata': '{}', 'thread_parent_id': None})
        else:
            m.update({'chatroom_id': chatroom, 'metadata': {'message_ref': str(int(time.time() * 1000))}})
        return m

    def emotes(self, slug):
        own = [{'id': EMOTE_ID[e], 'channel_id': CHANNEL_ID[slug], 'name': f'{slug[:4]}{e.capitalize()}',
                'subscribers_only': False} for e in EMOTES[:5]]
        glob = [{'id': EMOTE_ID[e], 'channel_id': None, 'name': e.capitalize(), 'subscribers_only': False}
                for e in EMOTES]
        return [
            {'id': CHANNEL_ID[slug], 'slug': slug, 'emotes': own, 'user': {'id': 1, 'username': CH[slug][1],
             'profile_pic': self.avatar(slug)}},
            {'id': 'Global', 'name': 'Global', 'emotes': glob},
        ]


# ---------- rewards hub: level, streak, cases, inventory, drops, collectibles ----------

def later(seconds):
    return iso(-seconds)


def midnight():
    """Seconds to the next 00:00 UTC (when the daily case resets)."""
    return 86_400 - int(time.time()) % 86_400


CARDS = [
    # id, name, rarity, kind, picture (folder, name), owned
    ('card-fire', 'Fire', 'mythic', 'emote', ('emotes', 'fire'), True),
    ('card-hype', 'Hype Train', 'legendary', 'emote', ('emotes', 'hype'), True),
    ('card-ember', 'Ember Crest', 'legendary', 'badge', ('avatars', 'emberfox'), False),
    ('card-gg', 'Good Game', 'epic', 'emote', ('emotes', 'gg'), True),
    ('card-owl', 'Night Owl', 'epic', 'badge', ('avatars', 'nightowl'), True),
    ('card-cool', 'Cool Cat', 'rare', 'emote', ('emotes', 'cool'), True),
    ('card-wow', 'Wow', 'rare', 'emote', ('emotes', 'wow'), False),
    ('card-lumen', 'Village Builder', 'rare', 'badge', ('avatars', 'lumen'), True),
    ('card-clap', 'Clap', 'uncommon', 'emote', ('emotes', 'clap'), True),
    ('card-north', 'Explorer', 'uncommon', 'badge', ('avatars', 'northstar'), False),
    ('card-heart', 'Heart', 'common', 'emote', ('emotes', 'heart'), True),
    ('card-laugh', 'Laugh', 'common', 'emote', ('emotes', 'laugh'), True),
    ('card-sad', 'Rainy Day', 'common', 'emote', ('emotes', 'sad'), False),
    ('card-love', 'Love', 'uncommon', 'emote', ('emotes', 'love'), True),
]

INVENTORY = [
    # name, rarity, kind, source, source label, picture, days ago
    ('Fire', 'mythic', 'emote', 'daily_rewards', 'Daily Reward', ('emotes', 'fire'), 1),
    ('Hype Train', 'legendary', 'emote', 'gamification_reward_chest', 'Weekly Reward', ('emotes', 'hype'), 3),
    ('Night Owl', 'epic', 'badge', 'seasonal_rewards', 'Winter Case', ('avatars', 'nightowl'), 5),
    ('Good Game', 'epic', 'emote', 'drops', 'Sunset Heist Drops', ('emotes', 'gg'), 6),
    ('Village Builder', 'rare', 'badge', 'drops', "Builder's Pack", ('avatars', 'lumen'), 9),
    ('500 KICKs', 'rare', 'kicks', 'daily_rewards', 'Daily Reward', ('emotes', 'cool'), 11),
    ('Streak Recharge', 'uncommon', 'streak_recharge', 'daily_rewards', 'Daily Reward', ('emotes', 'heart'), 13),
    ('Dusk Theme', 'epic', 'skin', 'seasonal_rewards', 'Winter Case', ('thumbs', 'dusk'), 16),
    ('Clap', 'uncommon', 'emote', 'daily_rewards', 'Daily Reward', ('emotes', 'clap'), 18),
    ('Game Key', 'rare', 'redeemable_code', 'drops', 'Radiant Week', ('thumbs', 'ember'), 21),
    ('Laugh', 'common', 'emote', 'daily_rewards', 'Daily Reward', ('emotes', 'laugh'), 24),
    ('Heart', 'common', 'emote', 'manual', 'Welcome gift', ('emotes', 'heart'), 40),
]


def card_url(world, card):
    return world.img(*card[4])


def collectibles(world):
    return [{'id': c[0], 'card_url': card_url(world, c), 'owned': c[5], 'rarity': c[2], 'type': c[3]} for c in CARDS]


def inventory(world):
    return [{'id': f'inv-{i}', 'reward_id': f'reward-{i}', 'display_label': name, 'rarity': rarity, 'type': kind,
             'source': source, 'source_label': label, 'thumbnail_url': world.img(*pic), 'obtained_at': iso(days * 86_400)}
            for i, (name, rarity, kind, source, label, pic, days) in enumerate(INVENTORY)]


def drop_table(*weights):
    return [{'rarity': r, 'weighting': w} for r, w in
            zip(['common', 'uncommon', 'rare', 'epic', 'legendary', 'mythic'], weights) if w]


def challenges(world):
    winner = CARDS[4]
    return [
        # Watched enough today: ready to open.
        {'id': 'case-daily', 'name': 'Daily Reward', 'description': 'Watch 30 minutes of any stream today.',
         'recurrence': 'daily', 'status': 'active', 'featured': False, 'claimed_at': None, 'winner': None,
         'condition': {'progress': 30, 'threshold': 30, 'type': 'watch_time'},
         'consolation': {'watch_time_minutes': 15, 'next_level_badge': None},
         'drop_table': drop_table(600_000, 250_000, 100_000, 40_000, 9_000, 1_000),
         'window': {'starts_at': iso(86_400 - midnight()), 'ends_at': later(midnight())}},
        {'id': 'case-weekly', 'name': 'Weekly Reward', 'description': 'Watch 5 hours this week.',
         'recurrence': 'weekly', 'status': 'active', 'featured': False, 'claimed_at': None, 'winner': None,
         'condition': {'progress': 185, 'threshold': 300, 'type': 'watch_time'},
         'drop_table': drop_table(0, 50, 30, 15, 5),
         'window': {'starts_at': iso(3 * 86_400), 'ends_at': later(4 * 86_400)}},
        # A seasonal case, opened already.
        {'id': 'case-winter', 'name': 'Winter Reward Case', 'description': 'A frosty case for the holidays.',
         'recurrence': 'once', 'status': 'claimed', 'featured': True, 'claimed_at': iso(5 * 86_400),
         'condition': {'progress': 120, 'threshold': 120, 'type': 'watch_time'},
         'winner': {'id': winner[0], 'card_url': card_url(world, winner), 'rarity': winner[2]},
         'drop_table': drop_table(0, 500, 300, 150, 45, 5),
         'window': {'starts_at': iso(10 * 86_400), 'ends_at': later(12 * 86_400)}},
    ]


def claimed(world, challenge_id):
    reel = [c for c in CARDS if c[5]] * 2
    won = random.choice(CARDS[:8])
    return {'challenge_id': challenge_id, 'consolation': {'watch_time_minutes': 15},
            'winner': {'id': won[0], 'card_url': card_url(world, won), 'rarity': won[2]},
            'roulette': [{'id': c[0], 'item_url': card_url(world, c)} for c in reel[:14]]}


def level():
    return {'level': 42, 'progress_xp': 6_400, 'xp_to_next_level': 2_600, 'total_xp': 184_200,
            'user_id': ME['id'], 'badge': {'badge_type': 'level', 'name': 'Level 42', 'image_url': None}}


def streak(window_size):
    """Twelve days claimed (one of them recharged), today still to claim."""
    today = 13
    first = max(1, today - max(window_size, 1) + 1)
    cells = [{'status': 'pending' if n == today else 'recharged' if n == 9 else 'claimed', 'streak_number': n}
             for n in range(first, today + 1)]
    return {'current_streak': today - 1,
            'recharge': {'balance': 2, 'gap': None, 'unavailable_reason': 'no_gap', 'top_percentage_after_recharge': None},
            'window': {'cells': cells, 'previous_cells': [], 'start': first, 'end': first + window_size - 1}}


DROPS = [
    # id, name, category slug, picture, channels (empty: the whole category), starts (days ago), ends (days ahead)
    ('drops-sunset', 'Sunset Heist Drops', 'grand-theft-auto-v', 'gta-v', [], 5, 9),
    ('drops-radiant', 'Radiant Week', 'valorant', 'valorant', ['emberfox', 'vexa'], 2, 3),
    ('drops-builder', "Builder's Pack", 'minecraft', 'minecraft', ['lumen'], 20, -6),
]
DROP_REWARDS = [('Sunset Visor', 30, ('emotes', 'cool')), ('Golden Wheels', 60, ('emotes', 'fire')),
                ('Neon Jacket', 120, ('emotes', 'hype'))]


def drop_campaigns(world):
    out = []
    for cid, name, cat, pic, channels, ago, ahead in DROPS:
        out.append({
            'id': cid, 'name': name, 'status': 'active' if ahead > 0 else 'expired',
            'starts_at': iso(ago * 86_400), 'ends_at': later(ahead * 86_400), 'connect_url': None,
            'url': None, 'rule': {'id': 1, 'name': 'Watch time'},
            'category': {'id': CAT[cat][0], 'name': CAT[cat][2], 'slug': cat, 'image_url': world.img('categories', pic)},
            'organization': {'id': 'org-1', 'name': 'Northwind Games', 'logo_url': world.avatar('lumen')},
            'rewards': [{'id': f'{cid}-{i}', 'name': n, 'required_units': units, 'image_url': world.img(*p)}
                        for i, (n, units, p) in enumerate(DROP_REWARDS)],
            'channels': [{'id': CHANNEL_ID[s], 'slug': s, 'user': {'id': CHANNEL_ID[s] + 100000, 'username': CH[s][1],
                                                                   'profile_picture': world.avatar(s)}} for s in channels],
        })
    return out


def drop_progress():
    def rewards(cid, watched):
        return [{'id': f'{cid}-{i}', 'required_units': units, 'progress': min(1.0, watched / units),
                 'claimed': i == 0 and watched >= units} for i, (_, units, _) in enumerate(DROP_REWARDS)]
    return [{'id': 'drops-sunset', 'status': 'in progress', 'progress_units': 75, 'rewards': rewards('drops-sunset', 75)},
            {'id': 'drops-radiant', 'status': 'in progress', 'progress_units': 20, 'rewards': rewards('drops-radiant', 20)},
            {'id': 'drops-builder', 'status': 'claimed', 'progress_units': 120, 'rewards': rewards('drops-builder', 120)}]


def drop_streams(world, campaign_id):
    camp = next((d for d in DROPS if d[0] == campaign_id), None)
    if not camp:
        return []
    return [world.live_card(c) for c in LIVE if (c[0] in camp[4] if camp[4] else c[2] == camp[2])]


# ---------- events ----------

EVENTS = [
    # id, title, phase, organiser, streams, category, scene, poster accent, starts (s from now), description
    ('ev-sunset-cup', 'Sunset Cup: Community Race Night', 'live', 'kaanplays', ['kaanplays', 'nightowl', 'lumen'],
     'grand-theft-auto-v', 'dusk', '#F97316', -2 * 3600, 'Twelve crews, one city, races until sunrise.'),
    ('ev-frozen-lake', 'Frozen Lake Walkathon', 'live', 'northstar', ['northstar', 'quietkeys'], 'irl', 'ice',
     '#38BDF8', -5 * 3600, 'Walking for charity across a frozen lake, live all day.'),
    ('ev-radiant', 'Radiant Showdown', 'pre', 'emberfox', ['emberfox', 'pixelrun', 'vexa'], 'valorant', 'ember',
     '#EF4444', 2 * 86_400 + 3 * 3600, 'Eight of the best players in a one-night bracket.'),
    ('ev-paint-along', 'Paint Along Weekend', 'pre', 'miradraws', ['miradraws'], 'art', 'forest',
     '#22C55E', 5 * 86_400, 'Bring a brush: we paint the same forest together.'),
    ('ev-lofi', 'Lo-fi Marathon', 'pre', 'solace', ['solace', 'nightowl'], 'music-production', 'ocean',
     '#6366F1', 8 * 86_400, '24 hours of piano requests, one song at a time.'),
]


def event_user(world, slug):
    return {'id': CHANNEL_ID[slug] + 100000, 'username': CH[slug][1], 'profile_picture_url': world.avatar(slug)}


def event_member(world, slug, role):
    return {'channel': {'id': CHANNEL_ID[slug], 'slug': slug, 'verified': CH[slug][3] > 5000},
            'user': event_user(world, slug), 'role': role}


def event(world, e):
    eid, title, phase, org, streams, cat, scene, accent, starts, about = e
    live = [s for s in streams if CH[s][3]] if phase == 'live' else []
    banner = org if org in ('kaanplays', 'nightowl', 'pixelrun', 'miradraws') else 'kaanplays'
    return {
        'id': eid, 'slug': eid[3:], 'title': title, 'description': about, 'phase': phase,
        'start_time': later(starts), 'end_time': later(starts + 10 * 3600),
        'view_count': sum(CH[s][3] for s in live), 'num_livestreams': len(live), 'total_participants': len(streams),
        'is_single_channel': len(streams) == 1, 'languages': ['en'],
        'assets': {'background': world.img('scenes', 'dusk_1080' if scene == 'dusk' else scene),
                   'banner': world.img('banners', banner), 'promo_banner': world.img('scenes', scene),
                   'promo_poster': world.img('thumbs', scene), 'thumbnail': world.img('thumbs', scene)},
        'category': {'id': CAT[cat][0], 'name': CAT[cat][2], 'slug': cat, 'image_url': None},
        'organiser': event_member(world, org, 'organiser'),
        'palette': {'accent_promo_poster': accent},
        'streams': [{'channel': event_member(world, s, '')['channel'], 'user': event_user(world, s),
                     'livestream': {'id': f'ls-{s}', 'title': CH[s][5], 'view_count': CH[s][3], 'language': 'en',
                                    'is_mature': False, 'thumbnail': {'src': world.img('thumbs', CH[s][4])}}}
                    for s in live],
    }


def events_page(world, status, collection):
    if collection == 'featured':
        chosen = EVENTS[:1]
    else:
        phase = {'live': 'live', 'upcoming': 'pre'}.get(status)
        chosen = [e for e in EVENTS if e[2] == phase]
    return {'events': [event(world, e) for e in chosen], 'next_cursor': ''}


def event_clips(world):
    out = []
    for e in EVENTS[:2]:
        for clip in world.clips():
            if clip['channel']['slug'] in e[4]:
                ch = clip['channel']
                out.append({k: clip[k] for k in ('id', 'title', 'duration', 'views_count', 'thumbnail_url',
                                                 'playback_url', 'created_at')}
                           | {'event_slug': e[0][3:], 'event_title': e[1],
                              'channel': {'slug': ch['slug'], 'username': ch['username'],
                                          'profile_picture': ch['profile_picture'], 'is_verified': ch['is_verified']}})
    return out


# ---------- clips made in the app, goals, chat identity ----------

def clip_draft(world, body):
    try:
        video = json.loads(body or b'{}').get('video_id') or ''
    except ValueError:
        video = ''
    channel = next((s for s in CH if f'-{CHANNEL_ID[s]}-' in video), 'kaanplays')
    thumb = world.img('thumbs', CH[channel][4])
    return {'id': f'clip_draft_{channel}_{random.getrandbits(24):06x}', 'preview_url': world.recording(),
            'url': None, 'thumbnails': [thumb], 'source_duration': 180,
            'clip_editor': {'duration': 180, 'video_sources': [{'format': 'hls', 'source': world.recording()}]}}


def draft_channel(clip_id):
    parts = clip_id.split('_')
    return parts[2] if len(parts) > 3 and parts[2] in CH else 'kaanplays'


def web_clip(world, clip_id):
    found = next((c for c in world.clips() if c['id'] == clip_id), None)
    if found:
        return found
    slug = draft_channel(clip_id)
    clip = world.clips(slug)[0] if world.clips(slug) else world.clips()[0]
    return clip | {'id': clip_id, 'title': 'my new clip', 'creator': {'id': ME['id'], 'username': ME['username'],
                                                                     'slug': ME['slug']},
                   'views_count': 1, 'likes_count': 0, 'created_at': iso(), 'playback_url': world.recording()}


def finalized(world, clip_id, body):
    try:
        req = json.loads(body or b'{}')
    except ValueError:
        req = {}
    return {'id': clip_id, 'title': req.get('title') or 'Untitled clip', 'duration': req.get('trim_duration') or 30,
            'thumbnail_url': world.img('thumbs', CH[draft_channel(clip_id)][4])}


def goals(slug):
    cid = CHANNEL_ID[slug]
    followers = 12_000 + CH[slug][3] * 9
    return [
        {'id': f'goal-{cid}-f', 'type': 'followers', 'current_value': followers,
         'target_value': (followers // 5000 + 1) * 5000, 'end_date': None, 'achieved_at': None, 'status': 'active',
         'channel_id': cid, 'progress_bar_emoji_id': str(EMOTE_ID['hype'])},
        {'id': f'goal-{cid}-s', 'type': 'subscriptions', 'current_value': 412, 'target_value': 500,
         'end_date': later(6 * 86_400), 'achieved_at': None, 'status': 'active', 'channel_id': cid,
         'progress_bar_emoji_id': str(EMOTE_ID['fire'])},
    ]


def identity():
    return {'color': '#53FC18', 'badges_v2': [],
            'badges': [{'type': 'subscriber', 'text': 'Subscriber', 'count': 6, 'active': True, 'sort_order': 1},
                       {'type': 'og', 'text': 'OG', 'active': False, 'sort_order': 2}]}


def route(world, method, host, path, query, body):
    """The JSON for a request to `host` + `path`, or None (404)."""
    p = path.rstrip('/')
    q = lambda k, d=None: query.get(k, [d])[0]
    parts = p.strip('/').split('/')

    if host == 'web.kick.com' and p == '/api/v1/realtime/connection':
        return {'data': {'connections': [{'provider': 'centrifugo', 'credentials': {
            'url': f'ws://{world.ws_host}:{WS_PORT}/connection/websocket'}}]}}
    if host == 'web.kick.com' and p.startswith('/api/v1/realtime/auth'):
        return {'data': {'token': 'demo-realtime-token'}}

    if host == 'kick.com' and p == '/api/v1/user':
        return {'id': ME['id'], 'username': ME['username'], 'profilepic': world.avatar('demo_user'),
                'streamer_channel': {'id': 4999, 'slug': ME['slug']}, 'email': 'demo@example.com'}

    # Lists of live streams (home, browse, category, featured).
    if host == 'web.kick.com' and p in ('/api/v1/livestreams', '/api/v1/livestreams/featured',
                                        '/api/v1/recommendations/livestreams/list'):
        cat = q('category_id') or q('subcategory_id')
        items = [c for c in LIVE if not cat or str(CAT[c[2]][0]) == str(cat)]
        if p.endswith('featured'):
            items = LIVE[:4]
        return {'data': {'livestreams': [world.live_card(c) for c in items], 'pagination': {'next_cursor': None}},
                'message': 'Success'}
    if host == 'web.kick.com' and p == '/api/v1/recommendations/livestreams/sidebar':
        return {'data': {'livestreams': [world.live_card(c) for c in LIVE[4:9]]}}
    if host == 'web.kick.com' and p == '/api/v1/recommendations/channels/similar':
        return {'data': {'channels': [{'id': CHANNEL_ID[c[0]], 'slug': c[0], 'username': c[1],
                                       'profile_pic': world.avatar(c[0]), 'livestream': world.live_card(c)}
                                      for c in LIVE[2:7]]}}

    if host == 'kick.com' and p in ('/api/v2/channels/followed', '/api/v2/channels/followed-page'):
        rows = [{'channel_id': CHANNEL_ID[s], 'channel_slug': s, 'user_username': CH[s][1],
                 'profile_picture': world.avatar(s), 'is_live': CH[s][3] > 0, 'viewer_count': CH[s][3],
                 'category_name': CAT[CH[s][2]][2], 'session_title': CH[s][5]} for s in FOLLOWED]
        return {'channels': rows, 'nextCursor': None}
    if host == 'kick.com' and p == '/api/v1/user/livestreams':
        return [world.live_card(CH[s]) | {'channel': world.channel(s)} for s in FOLLOWED if CH[s][3]]
    if host == 'kick.com' and p == '/api/internal/v1/user/moderators':
        return {'data': {'channels': []}}

    if host == 'web.kick.com' and p == '/api/v1/kicks/balance':
        return {'data': {'balance': {'available': 1240}}}

    # The mod view's activity feed and mod log (newest first).
    if host == 'kick.com' and len(parts) == 6 and parts[:4] == ['api', 'internal', 'v1', 'channels'] \
            and parts[5] == 'events':
        def ev(kind, mins, **data):
            return {'event_type': kind, 'created_at': iso(mins * 60), 'event_data': data}
        return {'data': {'events': [
            ev('FollowerAdded', 1, user={'username': 'luna'}),
            ev('SubscriptionGifted', 3, user={'username': 'Nox'}, subscription={'total': 5}),
            ev('RedeemedReward', 6, user={'username': 'arda'},
               reward={'reward_title': 'Pick my next map', 'user_input': 'Dust II'}),
            ev('SubscriptionRenewed', 9, user={'username': 'deniz_k'}, subscription={'total': 14}),
            ev('KicksGifted', 12, user={'username': 'eda'}, gift={'amount': 500}, message='for the clutch'),
            ev('FollowerAdded', 15, user={'username': 'cem'}),
            ev('HostReceived', 21, user={'username': 'nightowl'}),
            ev('SubscriptionCreated', 26, user={'username': 'Rook'}, subscription={'total': 1}),
        ]}}
    if host == 'kick.com' and len(parts) == 6 and parts[:4] == ['api', 'internal', 'v1', 'chatrooms'] \
            and parts[5] == 'events':
        def ev(kind, mins, **data):
            return {'event_type': kind, 'created_at': iso(mins * 60), 'event_data': data}
        return {'data': {'events': [
            ev('UserBanned', 2, user={'username': 'Kyro'}, banned={'username': 'spam_bot_42'},
               ban={'duration': 0, 'reason': 'spam links'}),
            ev('PinnedMessageCreated', 5, user={'username': 'kaanplays'},
               pinned_message={'content': 'Giveaway at 500 subs. Type !join to enter.', 'sender': {'username': 'kaanplays'}}),
            ev('UserBanned', 8, user={'username': 'demo_user'}, banned={'username': 'loud_guy'},
               ban={'duration': 10, 'reason': 'caps'}),
            ev('UserUnbanned', 14, user={'username': 'Kyro'}, banned={'username': 'loud_guy'}),
            ev('CategoryChanged', 30, user={'username': 'pixelrun'}, category={'name': 'Counter-Strike 2'}),
        ]}}

    # Categories.
    if host == 'kick.com' and p in ('/api/v1/categories/top', '/api/v1/user/categories/top'):
        return [world.category(c[1]) for c in sorted(CATEGORIES, key=lambda c: -c[3])]
    if host == 'kick.com' and p == '/api/v1/subcategories':
        data = [world.category(c[1]) for c in sorted(CATEGORIES, key=lambda c: -c[3])]
        return {'current_page': 1, 'data': data, 'last_page': 1, 'per_page': len(data), 'total': len(data)}
    if host == 'kick.com' and len(parts) == 4 and parts[:3] == ['api', 'v1', 'subcategories'] and parts[3] in CAT:
        return world.category(parts[3])

    # Channels.
    if host == 'kick.com' and len(parts) >= 4 and parts[:3] == ['api', 'v2', 'channels'] and parts[3] in CH:
        slug = parts[3]
        rest = parts[4:]
        if not rest:
            return world.channel(slug)
        if rest == ['livestream']:
            ls = world.livestream(slug)
            return {'data': ls}
        if rest == ['info']:
            return world.channel(slug)
        if rest == ['me']:
            # The demo user moderates pixelrun (its chat shows the mod tools).
            return {'is_broadcaster': False, 'is_moderator': slug == 'pixelrun', 'is_super_admin': False,
                    'is_following': slug in FOLLOWED, 'following_since': iso(86_400 * 210) if slug in FOLLOWED else None,
                    'has_notifications': True, 'banned': None, 'subscription': None, 'celebrations': []}
        if rest == ['stream-info']:
            cat = CAT[CH[slug][2]]
            return {'stream_title': CH[slug][5], 'is_mature': False, 'language': 'English', 'tags': CH[slug][7],
                    'category': {'id': cat[0], 'name': cat[2], 'slug': cat[1],
                                 'banner': {'src': KICK_BANNERS + BANNER[cat[1]]}}}
        if rest == ['points']:
            return {'data': {'points': 12_480}}
        if rest == ['videos']:
            return []
        if rest == ['clips']:
            return {'clips': world.clips(slug), 'nextCursor': None}
        if rest == ['goals']:
            return {'data': goals(slug)}
        if rest == ['emotes', 'goals']:
            return {'data': [{'id': str(EMOTE_ID[e]), 'name': e.capitalize()} for e in EMOTES]}
        if rest[0] == 'users':
            return {'data': {'identity': identity()}}
    # The signed-in user's look in a channel (by channel and user id).
    if host == 'kick.com' and len(parts) == 7 and parts[:3] == ['api', 'v2', 'channels'] and parts[3].isdigit() \
            and parts[4] == 'users' and parts[6] == 'identity':
        return {'data': {'identity': identity()}} if method == 'GET' else {'message': 'OK'}
    if host == 'kick.com' and len(parts) == 2 and parts[0] == 'emotes' and parts[1] in CH:
        return world.emotes(parts[1])
    if host == 'kick.com' and len(parts) == 5 and parts[:3] == ['api', 'v1', 'channels'] and parts[4] == 'links':
        return []

    # Clips: all of Kick, a category's and a channel's (web.kick.com lists).
    if host == 'web.kick.com' and parts[:3] == ['api', 'v1', 'clips'] and len(parts) == 3:
        if method == 'POST':  # a draft of the live broadcast's last three minutes
            return {'data': clip_draft(world, body), 'message': 'Success'}
        return {'data': {'clips': world.clips(), 'cursor': ''}}
    if host == 'web.kick.com' and parts[:3] == ['api', 'v1', 'clips'] and len(parts) == 4:
        return {'data': web_clip(world, parts[3])}
    if host == 'web.kick.com' and parts[:3] == ['api', 'v1', 'clips'] and len(parts) == 5 and parts[4] == 'finalize':
        return {'data': finalized(world, parts[3], body), 'message': 'Success'}
    if host == 'web.kick.com' and len(parts) == 5 and parts[:2] == ['api', 'v1'] and parts[4] == 'clips':
        only = BY_ID.get(int(parts[3])) if parts[2] == 'channels' and parts[3].isdigit() else None
        return {'data': {'clips': world.clips(only), 'cursor': ''}}

    # Chat.
    if host in ('kick.com', 'web.kick.com') and len(parts) == 5 and parts[:3] == ['api', 'v1', 'chat'] \
            and parts[4] == 'history':
        key = int(parts[3])
        room = CHATROOM_ID.get(BY_ID.get(key, ''), key)
        rnd = random.Random(room)
        msgs = [world.message(room, rnd.choice(CHATTERS), rnd.choice(LINES), ago=(30 - i) * 6, history=True)
                for i in range(30)]
        pinned = {'message': world.message(room, ('kaanplays', '#53FC18', ['moderator']),
                                           'Giveaway at 500 subs. Type !join to enter.', ago=900, history=True),
                  'pinned_by': world.sender(('Kyro', '#F87171', ['moderator']))}
        return {'data': {'messages': msgs[::-1], 'cursor': None, 'pinned_message': pinned}, 'message': 'OK'}
    if host == 'web.kick.com' and len(parts) == 6 and parts[4] == 'chat' and parts[5] == 'settings':
        return {'data': {'slow_mode': {'enabled': False}, 'followers_mode': {'enabled': False}}}
    if host == 'web.kick.com' and len(parts) >= 5 and parts[:3] == ['api', 'v1', 'kicks']:
        return {'data': {'gifts': [], 'pinned_gifts': [], 'gifts_week': [], 'gifts_lifetime': []}}
    if host == 'kick.com' and p.startswith('/api/v2/messages/send/'):
        return {'status': {'error': False, 'code': 200, 'message': 'SUCCESS'}, 'data': {}}

    # Playback.
    if host == 'web.kick.com' and len(parts) == 5 and parts[:3] == ['api', 'v1', 'stream'] and parts[4] == 'playback':
        return {'playback_url': {'live': world.playback(), 'dvr': '', 'vod': ''}}

    # Rewards hub: level, streak, cases, collectibles, inventory, drops.
    if host == 'web.kick.com' and p.startswith('/api/v1/gamification'):
        if p == '/api/v1/gamification/user/level':
            return {'data': level()}
        if p == '/api/v1/gamification/streak':
            return {'data': streak(int(q('window_size', '7') or 7))}
        if p.endswith('/streak'):  # api/v1/gamification/users/{id}/streak
            return {'data': {'length_days': 12}}
        if p == '/api/v1/gamification/challenges':
            return {'data': challenges(world), 'message': 'Success'}
        if len(parts) == 6 and parts[3] == 'challenges' and parts[5] == 'claim':
            return {'data': claimed(world, parts[4]), 'message': 'Success'}
        if p == '/api/v1/gamification/collectibles':
            return {'data': collectibles(world)}
        return {'data': {}, 'message': 'Success'}  # the streak recharge
    if host == 'web.kick.com' and p == '/api/v2/rewards':
        return {'data': {'rewards': inventory(world)}, 'message': 'success'}
    if host == 'web.kick.com' and p.startswith('/api/v1/drops'):
        if p == '/api/v1/drops/campaigns':
            return {'data': drop_campaigns(world), 'message': 'Success'}
        if p == '/api/v1/drops/progress':
            return {'data': drop_progress(), 'message': 'Success'}
        if len(parts) == 6 and parts[5] == 'livestreams':
            return {'data': drop_streams(world, parts[4])}
        return {'data': {}, 'message': 'Success'}  # a claim
    if host == 'web.kick.com' and p.startswith('/api/v1/user/profile/'):
        if p.endswith('/skins'):
            return {'data': {'equipped_skin_id': None, 'skins': []}}
        return {'data': {'skin': None}}

    # Events.
    if host == 'web.kick.com' and p == '/api/v1/events/browse':
        return {'data': events_page(world, q('status'), q('collection')), 'message': 'success'}
    if host == 'web.kick.com' and p == '/api/v1/events/clips':
        return {'data': {'clips': event_clips(world)}, 'message': 'success'}
    if host == 'web.kick.com' and len(parts) >= 4 and parts[:3] == ['api', 'v1', 'events']:
        e = next((e for e in EVENTS if parts[3] in (e[0], e[0][3:])), None)
        if not e:
            return None
        rest = parts[4:]
        if not rest:
            return {'data': event(world, e)}
        if rest == ['participants']:
            return {'data': {'participants': [event_member(world, e[3], 'organiser')]
                             + [event_member(world, s, 'participant') for s in e[4] if s != e[3]]}}
        if rest == ['me', 'follower']:
            return {'data': {'is_follower': e[0] == 'ev-radiant'}}
        if rest == ['follow']:
            return {'data': {}, 'message': 'success'}
    if host == 'api.github.com':
        return []
    return None


# ---------- live HLS: the 30 s test video, looped as a live stream ----------

SEGMENT = 2.0


def live_playlist(variant):
    folder = os.path.join(OUT, 'hls', variant)
    count = len([f for f in os.listdir(folder) if f.endswith('.ts')]) if os.path.isdir(folder) else 0
    if not count:
        return None
    now = int((time.time() - START) / SEGMENT)
    first = max(0, now - 5)
    lines = ['#EXTM3U', '#EXT-X-VERSION:3', f'#EXT-X-TARGETDURATION:{int(SEGMENT)}', f'#EXT-X-MEDIA-SEQUENCE:{first}']
    for n in range(first, now + 1):
        if n > first and n % count == 0:
            lines.append('#EXT-X-DISCONTINUITY')
        lines.append(f'#EXTINF:{SEGMENT:.3f},')
        lines.append(f'seg{n % count:03d}.ts')
    return '\n'.join(lines) + '\n'


def vod_playlist(variant, seconds=180):
    """The test video looped into a finished recording of `seconds` (a clip draft's video)."""
    folder = os.path.join(OUT, 'hls', variant)
    count = len([f for f in os.listdir(folder) if f.endswith('.ts')]) if os.path.isdir(folder) else 0
    if not count:
        return None
    lines = ['#EXTM3U', '#EXT-X-VERSION:3', f'#EXT-X-TARGETDURATION:{int(SEGMENT)}', '#EXT-X-MEDIA-SEQUENCE:0',
             '#EXT-X-PLAYLIST-TYPE:VOD']
    for n in range(int(seconds / SEGMENT)):
        if n and n % count == 0:
            lines.append('#EXT-X-DISCONTINUITY')
        lines.append(f'#EXTINF:{SEGMENT:.3f},')
        lines.append(f'seg{n % count:03d}.ts')
    return '\n'.join(lines + ['#EXT-X-ENDLIST']) + '\n'


VOD_MASTER = """#EXTM3U
#EXT-X-STREAM-INF:BANDWIDTH=3000000,RESOLUTION=1280x720,FRAME-RATE=30.000,CODECS="avc1.4d401f,mp4a.40.2",NAME="720p"
vod720/index.m3u8
"""

MASTER = """#EXTM3U
#EXT-X-STREAM-INF:BANDWIDTH=3000000,RESOLUTION=1280x720,FRAME-RATE=30.000,CODECS="avc1.4d401f,mp4a.40.2",NAME="720p"
720p/live.m3u8
#EXT-X-STREAM-INF:BANDWIDTH=300000,RESOLUTION=284x160,FRAME-RATE=30.000,CODECS="avc1.4d400c,mp4a.40.2",NAME="160p"
160p/live.m3u8
"""

TYPES = {'.png': 'image/png', '.jpg': 'image/jpeg', '.ts': 'video/mp2t', '.mp4': 'video/mp4',
         '.m3u8': 'application/vnd.apple.mpegurl'}


class Handler(BaseHTTPRequestHandler):
    protocol_version = 'HTTP/1.1'

    def log_message(self, *args):
        pass

    def reply(self, status, body, ctype='application/json'):
        if isinstance(body, str):
            body = body.encode()
        self.send_response(status)
        self.send_header('Content-Type', ctype)
        self.send_header('Content-Length', str(len(body)))
        self.send_header('Access-Control-Allow-Origin', '*')
        self.end_headers()
        if self.command != 'HEAD':
            self.wfile.write(body)

    def file(self, rel):
        path = os.path.normpath(os.path.join(OUT, rel))
        if not path.startswith(OUT) or not os.path.isfile(path):
            return self.reply(404, '{}')
        with open(path, 'rb') as f:
            data = f.read()
        self.reply(200, data, TYPES.get(os.path.splitext(path)[1], 'application/octet-stream'))

    def kick_picture(self, rest):
        """Kick's own category pictures, fetched once and kept in memory (never written to disk)."""
        if rest not in KICK_PICTURES:
            req = urllib.request.Request('https://files.kick.com' + rest, headers={'User-Agent': 'Mozilla/5.0'})
            try:
                with urllib.request.urlopen(req, timeout=15) as r:
                    KICK_PICTURES[rest] = (r.read(), r.headers.get('Content-Type', 'image/webp'))
            except Exception as e:
                print(f'502 files.kick.com{rest}: {e!r}')
                return self.reply(502, b'')
        data, kind = KICK_PICTURES[rest]
        print(f'200 GET files.kick.com{rest} ({len(data)} bytes)')
        self.reply(200, data, kind)

    def handle_any(self):
        url = urlparse(self.path)
        length = int(self.headers.get('Content-Length') or 0)
        body = self.rfile.read(length) if length else b''
        world = World(self.headers.get('Host') or f'127.0.0.1:{HTTP_PORT}')
        path = url.path
        if path.startswith('/img/'):
            return self.file(path[len('/img/'):])
        if path == '/hls/master.m3u8':
            return self.reply(200, MASTER, TYPES['.m3u8'])
        if path == '/hls/vod.m3u8':
            # The continuous 3-minute recording (make_assets.py `vod`) seeks cleanly; the looped playlist is a fallback.
            if os.path.isfile(os.path.join(OUT, 'hls', 'vod720', 'index.m3u8')):
                return self.reply(200, VOD_MASTER, TYPES['.m3u8'])
            return self.reply(200, MASTER.replace('/live.m3u8', '/vod.m3u8'), TYPES['.m3u8'])
        if path.startswith('/hls/') and path.endswith('/vod.m3u8'):
            text = vod_playlist(path.split('/')[2])
            return self.reply(200, text, TYPES['.m3u8']) if text else self.reply(404, '')
        if path.startswith('/hls/') and path.endswith('/live.m3u8'):
            text = live_playlist(path.split('/')[2])
            return self.reply(200, text, TYPES['.m3u8']) if text else self.reply(404, '')
        if path.startswith('/hls/'):
            return self.file(path[1:])
        if not path.startswith('/h/'):
            return self.reply(404, '{}')
        host, _, rest = path[3:].partition('/')
        rest = '/' + rest
        # Pictures Kick would serve: stream thumbnails, emotes, badges.
        if host == 'web.kick.com' and rest.startswith('/api/v1/channels/') and 'thumbnail' in rest:
            slug = BY_ID.get(int(rest.split('/')[4]), 'kaanplays')
            return self.file(f'thumbs/{CH[slug][4]}.jpg')
        if host == 'kick.com' and rest.startswith('/img/default'):
            return self.file('thumbs/slate.jpg')
        if host == 'web.kick.com' and rest.endswith('preview.mp4'):
            return self.file('clip.mp4')
        if host == 'files.kick.com' and rest.startswith('/images/subcategories/'):
            return self.kick_picture(rest)
        if host == 'files.kick.com' and rest.startswith('/emotes/'):
            eid = int(rest.split('/')[2])
            name = next((n for n, i in EMOTE_ID.items() if i == eid), 'laugh')
            return self.file(f'emotes/{name}.png')
        try:
            data = route(world, self.command, host, rest, parse_qs(url.query), body)
        except Exception as e:  # A bug here should show as a 500, not kill the server.
            print(f'500 {self.command} {host}{rest}: {e!r}')
            return self.reply(500, '{}')
        if data is None:
            print(f'404 {self.command} {host}{rest}')
            return self.reply(404, '{"message":"Not found"}')
        print(f'200 {self.command} {host}{rest}')
        self.reply(200, json.dumps(data))

    do_GET = do_POST = do_PUT = do_PATCH = do_DELETE = do_HEAD = handle_any


# ---------- chat: Kick's Centrifugo socket, with a made-up crowd ----------

async def chat_socket(ws):
    world = World(f'127.0.0.1:{HTTP_PORT}')
    rooms = set()
    stop = asyncio.Event()

    async def crowd():
        rnd = random.Random()
        while not stop.is_set():
            await asyncio.sleep(rnd.uniform(0.6, 2.2))
            for channel in list(rooms):
                room = int(channel.split('.')[1])
                msg = world.message(room, rnd.choice(CHATTERS), rnd.choice(LINES))
                push = {'push': {'channel': channel, 'pub': {'data': {'event': 'App\\Events\\ChatMessageEvent',
                                                                       'data': json.dumps(msg)}}}}
                await ws.send(json.dumps(push))

    async def pings():
        while not stop.is_set():
            await asyncio.sleep(20)
            await ws.send('{}')

    tasks = [asyncio.create_task(crowd()), asyncio.create_task(pings())]
    try:
        async for text in ws:
            for line in str(text).splitlines():
                if not line.strip() or line.strip() == '{}':
                    continue
                cmd = json.loads(line)
                cid = cmd.get('id')
                if 'connect' in cmd:
                    await ws.send(json.dumps({'id': cid, 'connect': {'client': 'demo', 'version': '6', 'ping': 25,
                                                                     'pong': True}}))
                elif 'subscribe' in cmd:
                    channel = cmd['subscribe'].get('channel', '')
                    if channel.startswith('chatrooms.') and channel.endswith('.v2'):
                        rooms.add(channel)
                    await ws.send(json.dumps({'id': cid, 'subscribe': {}}))
                elif 'unsubscribe' in cmd:
                    rooms.discard(cmd['unsubscribe'].get('channel', ''))
                    await ws.send(json.dumps({'id': cid, 'unsubscribe': {}}))
                elif cid is not None:
                    await ws.send(json.dumps({'id': cid, next(k for k in cmd if k != 'id'): {}}))
    except websockets.ConnectionClosed:
        pass
    finally:
        stop.set()
        for t in tasks:
            t.cancel()


async def socket_main():
    async with serve(chat_socket, '127.0.0.1', WS_PORT):
        await asyncio.Future()


def main():
    threading.Thread(target=lambda: asyncio.run(socket_main()), daemon=True).start()
    server = ThreadingHTTPServer(('127.0.0.1', HTTP_PORT), Handler)
    print(f'demo server: http on {HTTP_PORT}, chat on {WS_PORT}')
    server.serve_forever()


if __name__ == '__main__':
    main()
