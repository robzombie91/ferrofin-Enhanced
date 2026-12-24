import io
import json
import sys
import tempfile
from contextlib import redirect_stdout
from pathlib import Path
from types import SimpleNamespace
from unittest.mock import patch

sys.path.insert(0, str(Path(__file__).resolve().parents[1]))
from tools import migrate

uid = 'a' * 32
user_path = migrate.WEB + '/user-settings/' + uid + '/settings.json'
db = {'/Users/Me': {'Id': uid, 'Policy': {'IsAdministrator': True}},
      migrate.CONFIG: {'TMDB_API_KEY': 'preserve'}, user_path: {'Existing': True}}


def server(req, timeout):
    assert req.full_url.startswith('http://127.0.0.1:8096/')
    if req.data:
        db[req.selector] = json.loads(req.data)
    return io.BytesIO(json.dumps(db[req.selector]).encode())


with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    xml = root / 'config.xml'
    xml.write_text('<Config><!-- legacy --><MaintenanceModeEnabled>true</MaintenanceModeEnabled>'
                   '<TMDB_API_KEY>ignore</TMDB_API_KEY><AutoPauseEnabled>true</AutoPauseEnabled></Config>')
    (root / 'settings.json').write_text('{"Existing":false,"IsAdmin":true,"nested":{"Auto":true}}')
    args = SimpleNamespace(config=xml, user_dir=root, apply=False, backup=root/'backup',
                           target=uid, replace=False)
    with patch.object(migrate, 'build_opener') as opener, patch.object(migrate.getpass, 'getpass', return_value='session'):
        opener.return_value.open.side_effect = server
        with redirect_stdout(io.StringIO()):
            migrate.run(args)
            opener.assert_not_called()
            args.apply = True
            migrate.run(args)
    assert db[migrate.CONFIG] == {'AutoPauseEnabled': True, 'TMDB_API_KEY': 'preserve'}
    assert db[user_path] == {'Existing': True, 'nested': {'Auto': True}}
    assert (args.backup/'server.json').stat().st_mode & 0o777 == 0o600
    assert json.loads((args.backup/'settings.json').read_text()) == {'Existing': True}
print('migration passed')
with tempfile.TemporaryDirectory() as tmp:
    path = Path(tmp)/'map.json'
    new = 'b'*32
    path.write_text(json.dumps({uid:new}))
    source = {'bookmark.json':{'Bookmarks':{'mark':{'ItemId':uid, 'Label':uid}}},
              'spoilerblur.json':{'Movies':{uid:{}}},
              'hidden-content.json':{'Items':{uid:{'ItemId':uid}}}}
    migrate.remap(source,path)
    assert source['bookmark.json']['Bookmarks']['mark']=={'ItemId':new,'Label':uid}
    assert source['hidden-content.json']['Items'][new]['ItemId']==new
    assert new in source['spoilerblur.json']['Movies']
    try:
        migrate.remap({'spoilerblur.json':{'Series':{uid:{},new:{}}}},path)
    except ValueError:
        pass
    else:
        raise AssertionError('Expected collision')
print('media remapping passed')

with tempfile.TemporaryDirectory() as tmp:
    root = Path(tmp)
    (root/'media-tag-presets.json').write_text(json.dumps({'Presets':[
        {'Id':'old','Name':'Cinema','Settings':json.dumps({'GenreTagsEnabled':True})}]}))
    (root/'discovery-filter-profiles.json').write_text(json.dumps({'Profiles':[
        {'Name':'Series','Filters':'jeType=tv'}]}))
    args = SimpleNamespace(config=None, user_dir=root, apply=True, backup=root/'backup',
                            target=uid, replace=False)
    paths = {migrate.WEB+'/user-settings/'+uid+'/'+endpoint:field
             for endpoint,field in migrate.COLLECTIONS.values()}
    lists = {path:[] for path in paths}
    def collections(req,timeout):
        if req.selector == '/Users/Me':
            return server(req,timeout)
        path = req.selector.removesuffix('/import')
        if req.data:
            payload = json.loads(req.data)
            assert payload['before'] == lists[path]
            result = [dict(row,id='new') for row in payload['entries']]
            if payload['apply']:
                assert all((args.backup/name).exists() for name in migrate.COLLECTIONS)
                lists[path]=result
            return io.BytesIO(json.dumps({'list':result,'skipped':[]}).encode())
        return io.BytesIO(json.dumps({paths[path]:lists[path]}).encode())
    with patch.object(migrate,'build_opener') as opener, patch.object(migrate.getpass,'getpass',return_value='session'):
        opener.return_value.open.side_effect=collections
        migrate.run(args)
        migrate.run(args)
    assert next(v[0] for k,v in lists.items() if k.endswith('/presets'))['settings']=={'GenreTagsEnabled':True}
    assert next(v[0] for k,v in lists.items() if k.endswith('-profiles'))['filters']=='jeType=tv'
print('preset and profile migration passed')
