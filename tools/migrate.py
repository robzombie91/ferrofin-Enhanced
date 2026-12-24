"""Import selected Enhanced settings from a local C# installation into Ferrofin."""
import argparse
import getpass
import json
import os
import re
import sys
import uuid
import xml.etree.ElementTree as ET
from pathlib import Path
from urllib.request import Request, build_opener, HTTPRedirectHandler, ProxyHandler
from urllib.error import HTTPError, URLError

ROOT = Path(__file__).resolve().parents[1]
GUID = re.search(r'^guid = "([^"]+)"', (ROOT / 'Cargo.toml').read_text(), re.M)[1]
CONFIG = f'/Plugins/{GUID}/Configuration'
WEB = f'/Plugins/{GUID}/web'
DOCS = ('settings.json', 'bookmark.json', 'shortcuts.json', 'elsewhere.json',
        'hidden-content.json', 'ddd-triggers.json', 'spoilerblur.json')
COLLECTIONS = {
    'discovery-filter-profiles.json': ('discovery-filter-profiles', 'profiles'),
    'media-tag-presets.json': ('media-tags/presets', 'mine'),
}
EXCLUDE = re.compile(r'password|key|secret|token|auth|url|path|script|css|^maintenance|^analytics|'
                     r'^jellyseerr|^reclaimerr|^leavingsoon|^arr|^trusted|^activestreams|'
                     r'^tagcache|^spoiler|^sync|^import|^autoimport|^clear|^admin', re.I)


def read(path):
    if path.is_symlink() or path.stat().st_size > 1024 * 1024:
        raise ValueError(f'Unsupported source file {path.name}')
    return path.read_text(encoding='utf-8-sig')


def settings(xml):
    if '<!DOCTYPE' in xml.upper() or '<!ENTITY' in xml.upper():
        raise ValueError('Use plain configuration XML without a DTD or entities')
    defaults = json.loads(read(ROOT / 'defaults.json'))
    allowed = set(json.loads(read(ROOT / 'public-fields.json')))
    allowed.update(json.loads(read(ROOT / 'user-fields.json')))
    allowed.update(k for k in defaults if k.startswith('HiddenContentDefault'))
    result = {}
    for field in ET.fromstring(xml):
        key = field.tag
        if key not in allowed or EXCLUDE.search(key) or key.startswith('Ferrofin') or len(field):
            continue
        original = defaults.get(key)
        raw = (field.text or '').strip()
        if isinstance(original, bool):
            if raw.lower() in ('true', 'false'):
                result[key] = raw.lower() == 'true'
        elif isinstance(original, (int, float)):
            if re.fullmatch(r'-?\d{1,8}(?:\.\d+)?', raw):
                result[key] = float(raw) if '.' in raw else int(raw)
        elif isinstance(original, str) and len(raw) <= 1024 and not re.search(r'[<>]', raw):
            result[key] = raw
    return result


def safe_object(pairs):
    out = {}
    for k, v in pairs:
        if k in out or k in ('__proto__', 'constructor', 'prototype'):
            raise ValueError('Unsupported or duplicate key')
        if not k.startswith('__') and k.lower() != 'isadmin':
            out[k] = v
    return out


def collection_entries(name, obj):
    profiles = name == 'discovery-filter-profiles.json'
    key = 'Profiles' if profiles else 'Presets'
    rows = obj.get(key, obj.get(key.lower()))
    if not isinstance(rows, list) or len(rows) > (30 if profiles else 10):
        raise ValueError(f'Invalid or oversized {name}')
    entries = []
    names = set()
    for row in rows:
        if not isinstance(row, dict):
            raise ValueError(f'Invalid entry in {name}')
        label = row.get('Name', row.get('name'))
        if not isinstance(label, str) or not label.strip() or label.strip().casefold() in names:
            raise ValueError(f'Invalid or duplicate name in {name}')
        names.add(label.strip().casefold())
        if profiles:
            filters = row.get('Filters', row.get('filters'))
            if not isinstance(filters, str) or not filters or len(filters)>4000:
                raise ValueError(f'Invalid filters in {name}')
            entries.append(dict(name=label.strip(), filters=filters))
        else:
            values = row.get('Settings', row.get('settings'))
            if isinstance(values, str):
                values = json.loads(values, object_pairs_hook=safe_object)
            if not isinstance(values, dict) or not values:
                raise ValueError(f'Invalid settings in {name}')
            entries.append(dict(v=1, kind='je-media-tags-preset', name=label.strip(),
                                description=row.get('Description', row.get('description', '')),
                                settings=values))
    return entries


def sources(xml, directory):
    data = {}
    if xml:
        data['config'] = settings(read(xml))
    if directory:
        if not directory.is_dir():
            raise ValueError('Select a single original user directory')
        for name in (*DOCS, *COLLECTIONS):
            file = directory / name
            if file.exists():
                obj = json.loads(read(file), object_pairs_hook=safe_object)
                if not isinstance(obj, dict):
                    raise ValueError(f'{name} must be an object')
                data[name] = collection_entries(name, obj) if name in COLLECTIONS else obj
    if not any(data.values()):
        raise ValueError('No supported settings found')
    return data


def merge(before, incoming, replace):
    result = dict(before)
    for k, v in incoming.items():
        if isinstance(v, dict) and isinstance(result.get(k), dict):
            result[k] = merge(result[k], v, replace)
        elif k not in result or replace or result[k] in (None, [], {}, ''):
            result[k] = v
    return result


class NoRedirect(HTTPRedirectHandler):
    def redirect_request(self, *args):
        return None


def remap(data, path):
    mapping = json.loads(read(path), object_pairs_hook=safe_object) if path else {}
    if not isinstance(mapping, dict) or not all(isinstance(v, str) for v in mapping.values()):
        raise ValueError('Expected a JSON object of original and replacement UUIDs')
    ids = {uuid.UUID(k).hex: uuid.UUID(v).hex for k, v in mapping.items()}
    if len(ids) != len(mapping) or len(set(ids.values())) != len(ids):
        raise ValueError('Media ID map must be one-to-one')

    def mapped(value, normalize=False):
        if not isinstance(value, str) or not re.fullmatch(r'[0-9a-fA-F-]{32,36}', value):
            return value
        key = uuid.UUID(value).hex
        return ids.get(key, key if normalize else value)

    for name, groups in [('bookmark.json', ['Bookmarks']), ('hidden-content.json', ['Items']),
                         ('spoilerblur.json', ['Movies', 'Series', 'Collections', 'OptOut'])]:
        doc = data.get(name, {})
        for group in groups:
            if group not in doc:
                continue
            if not isinstance(doc[group], dict):
                raise ValueError(f'Invalid {group}')
            result = {}
            for key, row in doc[group].items():
                new = key if group == 'Bookmarks' else mapped(key, True)
                if new in result:
                    raise ValueError(f'Media ID collision in {group}')
                if isinstance(row, dict):
                    for field in ('ItemId', 'SeriesId', 'ParentId', 'SeasonId', 'CollectionId'):
                        if field in row:
                            row[field] = mapped(row[field])
                result[new] = row
            doc[group] = result


def run(args):
    data = sources(args.config, args.user_dir)
    if getattr(args, 'id_map', None) or 'spoilerblur.json' in data:
        remap(data, getattr(args, 'id_map', None))
    for name, obj in data.items():
        print(f'{name} — {len(obj)} source fields')
    if not args.apply:
        print('Offline preview only. No connection to Ferrofin.')
        return
    if not args.backup or not args.target:
        raise ValueError('Applying requires --target USER_UUID and --backup NEW_DIRECTORY')
    target = uuid.UUID(args.target).hex
    token = getpass.getpass('Ferrofin user session token (local server only) ').strip()
    if not re.fullmatch('[a-zA-Z0-9._-]{1,256}', token):
        raise ValueError('Invalid token format')
    opener = build_opener(ProxyHandler({}), NoRedirect())

    def call(path, body=None):
        payload = None if body is None else json.dumps(body, allow_nan=False).encode()
        req = Request('http://127.0.0.1:8096' + path, data=payload,
                      headers={'X-Emby-Token': token, 'Content-Type': 'application/json'})
        with opener.open(req, timeout=30) as res:
            raw = res.read()
            return json.loads(raw) if raw else None

    identity = call('/Users/Me')
    if uuid.UUID(identity['Id']).hex != target:
        raise ValueError('Session and target account differ')
    if 'config' in data and identity.get('Policy', {}).get('IsAdministrator') is not True:
        raise ValueError('Server configuration requires an administrator session')
    plans = []
    for name, obj in data.items():
        if name in COLLECTIONS:
            endpoint, field = COLLECTIONS[name]
            path = f'{WEB}/user-settings/{target}/{endpoint}'
            before = call(path)[field]
            payload = dict(before=before, entries=obj, replace=args.replace, apply=False)
            if len(json.dumps(payload, allow_nan=False).encode()) > 1024 * 1024:
                raise ValueError(f'{name} exceeds the host request limit')
            result = call(path + '/import', payload)
            if result['skipped']:
                print(f'{name} — unsupported preset fields skipped in {len(result["skipped"])} entries')
            if before != result['list']:
                plans.append((name, path, before, result['list']))
            continue
        path = CONFIG if name == 'config' else f'{WEB}/user-settings/{target}/{name}'
        before = call(path)
        if not isinstance(before, dict):
            raise ValueError(f'Unexpected {name} response')
        after = merge(before, obj, args.replace)
        if after == before:
            print(f'{name} — no changes')
            continue
        if len(json.dumps(after, allow_nan=False).encode()) > 1024 * 1024:
            raise ValueError(f'{name} exceeds the host request limit')
        plans.append((name, path, before, after))
    if not plans:
        return
    args.backup.mkdir(mode=0o700, exist_ok=False)
    for name, _, before, _ in plans:
        file = args.backup / ('server.json' if name == 'config' else name)
        with os.fdopen(os.open(file, os.O_WRONLY | os.O_CREAT | os.O_EXCL, 0o600), 'w') as f:
            json.dump(before, f)
    for name, path, before, after in plans:
        if name in COLLECTIONS:
            field = COLLECTIONS[name][1]
            result = call(path + '/import', dict(before=before, entries=data[name],
                                                  replace=args.replace, apply=True))
            if result['list'] != after or call(path)[field] != after:
                raise ValueError(f'{name} verification failed. Inspect the backup.')
            print(f'{name} — applied and verified')
            continue
        if call(path) != before:
            raise ValueError(f'{name} changed during migration. Stopping.')
        call(path, after)
        saved = call(path)
        if any(saved.get(k) != v for k, v in after.items() if k != 'IsAdmin'):
            raise ValueError(f'{name} verification failed. Inspect the backup.')
        print(f'{name} — applied and verified')


if __name__ == '__main__':
    parser = argparse.ArgumentParser(description=__doc__)
    parser.add_argument('--config', type=Path, help='Original plugin configuration XML')
    parser.add_argument('--user-dir', type=Path, help='Original settings folder for one account')
    parser.add_argument('--id-map', type=Path, help='JSON object mapping old media UUIDs to Ferrofin UUIDs')
    parser.add_argument('--apply', action='store_true', help='Write to local Ferrofin on port 8096')
    parser.add_argument('--target', help='Ferrofin user ID matching the session')
    parser.add_argument('--backup', type=Path, help='New private directory for pre-migration data')
    parser.add_argument('--replace', action='store_true', help='Replace conflicting fields and lists')
    try:
        run(parser.parse_args())
    except (OSError, ValueError, ET.ParseError, HTTPError, URLError, KeyError) as error:
        sys.exit(f'Migration stopped. {error}')
