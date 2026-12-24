"""Pack pinned Jellyfin Enhanced resources and adapt their server URL prefix."""
import json, re, sys, mimetypes
from pathlib import Path

root = Path('upstream')
out = Path(sys.argv[1])
out.mkdir(parents=True, exist_ok=True)
guid = re.search(r'guid = "([^"]+)"', Path('Cargo.toml').read_text())[1]
prefix = 'Plugins/'+guid+'/web'
def adapt(s):
    s = s.replace('f69e946a-4b3c-4e9a-8f0a-8d7c1b2c4d9b',guid)
    return re.sub(r"""(?<=['"`/])JellyfinEnhanced(?=/|\$\{path\})""",prefix,s)

def library_adapter(path, source):
    # Preserve the upstream renderers, substitute the host's native item projection.
    pattern = r"ApiClient[.]ajax[(][{]\s*type: 'POST',(?:\s*//[^\n]*)*\s*url: ApiClient[.]getUrl[(]\s*`/JellyfinEnhanced/tag-data/[$][{]userId[}]`.*?data: JSON[.]stringify[(]([^\n]+)[)],\s*contentType: 'application/json',\s*dataType: 'json'\s*[}][)]"
    source, count = re.subn(pattern, r'ferrofinItems(userId, \1)', source, flags=re.S)
    assert count == (5 if path.name=='tag-pipeline.js' else 1), path
    if path.name=='features-details-media-info.js':
        i=source.index('const promise = JE.core?.api?.plugin')
        j=source.index('const entry = { promise',i)
        source=source[:i]+"const promise = ferrofinStats(itemId, mediaSourceId, ctl?.signal);\n        "+source[j:]
    return "(() => {\n"+Path('port/library.js').read_text()+source+"\n})();"

def content(path):
    source=path.read_text(encoding='utf-8-sig')
    if path==root/'Configuration/admin/sections.js':
        start=source.index("                { id: 'activeStreamsEnabled'")
        source=source[:start]+"{ type:'custom', html:"+json.dumps(Path('port/server-key.html').read_text())+"},\n"+source[start:]
    if path==root/'js/plugin.js':
        i=source.index('    const JE = window.JellyfinEnhanced;')
        j=source.index('\n',i)
        source=source[:j]+'\n'+Path('port/native.js').read_text()+source[j:]
    if path.parent.name=='discovery' and path.name in ['collection-discovery.js','genre-discovery.js','network-discovery.js','person-discovery.js']:
        source,n=re.subn(r'fetchWithManagedRequest\(`/JellyfinEnhanced/(?:boxset|genre|studio|person)/\$\{(\w+)\}`, \{ signal \}\)',r'JE.ferrofinLibrary.detail(\1)',source)
        assert n==1,path
    if path.name=='activity-page.js':
        source=source.replace('JE.core.api.plugin(`/activity?limit=${FEED_LIMIT}`)','JE.ferrofinLibrary.activity(FEED_LIMIT)')
    if path.name=='statustags.js':
        i=source.rindex('ApiClient.ajax(',0,source.index("ApiClient.getUrl('JellyfinEnhanced/status-tags/series'"))
        j=source.index('});',i)+2
        source=source[:i]+'JE.ferrofinLibrary.series(batch)'+source[j:]
    if path.name=='peopletags.js':
        source=source.replace('JE.core.api.plugin(path, { signal, skipRetry: true })','JE.ferrofinLibrary.people(ids)')
        source=source.replace('JE.core.api.plugin(peopleInfoPath(chunk), { signal: ctl.signal, skipRetry: true })','JE.ferrofinLibrary.people(chunk)')
    if path.name=='calendar-page-data.js':
        i=source.index('const data = await JE.core.api.plugin("/arr/calendar/user-data"')
        j=source.index('});',i)+3
        source=source[:i]+'const data = await JE.ferrofinLibrary.calendar(eventsToCheck);'+source[j:]
        i=source.index('        const params = new URLSearchParams();',source.index('const lookup = async (providers, types)'))
        j=source.index('          return itemId || null;',i)
        source=source[:i]+'        try {\n          const itemId = await JE.ferrofinLibrary.provider(providers, types);\n'+source[j:]
    if path==root/'js/enhanced/spoilerguard/state.js':
        i=source.index('        const result = await request(`/spoiler-blur/movies/')
        j=source.index('    };',i)
        source=source[:i]+'        return JE.ferrofinLibrary.inCollection(id, enabledCollections);\n'+source[j:]
    if path.name=='features-details-media-info.js':
        i=source.rindex('ApiClient.ajax({',0,source.index('/JellyfinEnhanced/audio-language-tags'))
        j=source.index(': Promise.resolve({})',i)
        source=source[:i]+'JE.ferrofinLibrary.languageTags(unknown)\n                    '+source[j:]
    if path.name=='75-extras.js':
        i=source.index("const url = ApiClient.getUrl('/JellyfinEnhanced/mdblist-ratings/account-status'")
        j=source.index("if (statusIndicator)",i)
        source=source[:i]+"""const url = ApiClient.getUrl('/JellyfinEnhanced/mdblist-ratings/account-status');
                const status = await ApiClient.ajax({type:'POST',url,data:JSON.stringify({apiKey}),contentType:'application/json',dataType:'json'});
                """+source[j:]
    if path.name=='requests-page-render-cards.js':
        source=source.replace('ARR_LINKS_BATCH_MAX_IDS = 100;', 'ARR_LINKS_BATCH_MAX_IDS = 6;')
    if path.name=='25-arr-instances.js':
        i=source.index("ApiClient.getUrl('/JellyfinEnhanced/jellyfin-urls')")
        a=source.rindex("ApiClient.ajax({",0,i)
        b=source.index(".catch(",i)
        source=source[:a]+"Promise.resolve({externalUrl:ApiClient.serverAddress?.() || location.origin, internalUrl:'http://ferrofin:8096'})"+source[b:]
    if path.name=='ui-badges.js':
        source=source.replace('const PROVIDER_BATCH_MAX = 100;', 'const PROVIDER_BATCH_MAX = 5;')
    if path==root/'js/jellyseerr/api.js':
        source=source.replace('MOVIE_COLLECTIONS_IDS_PER_REQUEST = 40;', 'MOVIE_COLLECTIONS_IDS_PER_REQUEST = 5;')
    if path.name=='35-load.js':
        i=source.index("document.getElementById('mmAction_remote').checked")
        j=source.index('\n',i)
        source=source[:j]+'''
                for (const id of ['mmAction_accounts','mmAction_remote','mmSchedAction_accounts','mmSchedAction_remote','maintenanceScheduleEnabled','maintenanceModeRemindOnPlayback']) {
                    const control=document.getElementById(id);
                    if(control){control.checked=false;control.disabled=true;control.title='Unavailable in Ferrofin Enhanced';}
                }
                '''+source[j:]
    if path==root/'js/enhanced/events.js':
        # Keep the original automatic PiP and seek tracking, replace only tab playback.
        start=source.index('                if (!video.paused && JE.currentSettings.autoPauseEnabled)')
        end=source.index('                if (JE.currentSettings.autoPipEnabled',start)
        source=source[:start]+source[end:]
        start=source.index('                if (video.paused && video.dataset.wasPlayingBeforeHidden')
        end=source.index('                exitAutoPip();',start)
        source=source[:start]+source[end:]
        i=source.index('    JE.initializeEnhancedScript =')
        source=source[:i]+Path('port/visibility.js').read_text()+source[i:]
    # Keep server-wide looks private until library access filtering is verified.
    if path.name=='catchup-core.js':
        source=source.replace('itemId: item.Id, ok,','itemId: item.Id, itemName: item.Name, ok,')
    if path.name=='quality-images.js':
        i=source.index('        const form = new FormData();')
        j=source.index('        const response = await fetch',i)
        source=source[:i]+source[j:].replace('body: form,','body: file,',1)
    if path.name=='tag-item-editor.js':
        source=source.replace('serverMode ? Promise.resolve(true) : isAdministrator()', 'Promise.resolve(false)')
    if path==root/'js/enhanced/admintags/sections/rules.js':
        start=source.index("    A.registerSection({\n        id: 'item-looks'")
        source=source[:start]+source[source.index('    // Exposed for tests.',start):]
    if path.name=='tag-look.js':
        start=source.index('        const api = options.api || {',source.index('async function saveItemOverride('))
        end=source.index('        for (let attempt',start)
        source=source[:start]+'        const api = options.api;\n        if (!api) return false;\n'+source[end:]
    if path.name=='20-connections-plugins.js':
        # The host strips apiKey query parameters. Send the unsaved field as JSON.
        i=source.index('const validationUrl =',source.index('async function testTmdbConnection('))
        j=source.index("statusIndicator.textContent = 'check_circle'",i)
        source=source[:i]+'''await ApiClient.ajax({
                    type: 'POST', url: ApiClient.getUrl('/JellyfinEnhanced/tmdb/validate'),
                    contentType: 'application/json', dataType: 'json',
                    data: JSON.stringify({apiKey})
                });
                '''+source[j:]
        i=source.index("console.error('TMDB validation failed:")
        j=source.index('if (e.status === 401)',i)
        source=source[:i]+'''var errorMessage;
                if (e.status === 403) {
                    errorMessage = 'Sign in as a Ferrofin administrator to test TMDB.';
                } else if (e.status === 429) {
                    errorMessage = 'TMDB rate limit reached. Try again later.';
                } else if (e.status === 502) {
                    errorMessage = 'Ferrofin could not reach api.themoviedb.org over HTTPS. Check server DNS and outbound access.';
                } else '''+source[j:]
    if path.name=='plugin.js':
        source=Path('port/branding.js').read_text()+source
    if path.name=='45-maintenance-branding.js':
        source=source.replace('const maxFileSize = 10 * 1024 * 1024;', 'const maxFileSize = 1024 * 1024;')
        for action in ['Upload','Delete']:
            route='/JellyfinEnhanced/'+action+'BrandingImage'
            start=source.index("ApiClient.getUrl('"+route+"')")
            tail=source[start:].replace("ApiClient.getUrl('"+route+"')","ApiClient.getUrl('"+route+"',{fileName:config.fileName})",1)
            source=source[:start]+tail.replace('body: formData,','body: '+('file' if action=='Upload' else 'null')+',',1)
    if path.name in ('tag-pipeline.js' ,'features-details-media-info.js'):
        source=library_adapter(path,source)
    if path.name=='admin-tags.js' or path.parent.name=='page':
        for var in ['pluginId','PLUGIN_ID']:
            source=source.replace('ApiClient.getPluginConfiguration('+var+')','window.ferrofinEnhancedRead('+var+')')
    return adapt(source)

files = {}
def add(path, data, mime):
    assert path not in files
    files[path] = (data.encode() if isinstance(data,str) else data,mime)

conf=root/'Configuration'
js=root/'js'
for ext,mime in [('css','text/css'),('js','application/javascript')]:
    main='jeAdmin.'+ext
    parts=[conf/main,*sorted((conf/'admin').glob('*.'+ext))]
    engine='\n'.join(map(content,parts))
    if ext=='js':
        engine+='\n'+content(Path('port/config-bridge.js'))
    add('/Configuration/'+main,engine,mime)
page='\n'.join(map(content,sorted((conf/'page').glob('*.js'))))
page=page.replace("' setting(s) to ' + r.userCount + ' user(s). Users see the change after they refresh.'","' setting(s) to all users. Users see the change after they refresh.'")
start=page.index('return jeHoldMediaTags(() => ApiClient.ajax({',page.index('function jePost('))
end=page.index('}));',start)+4
page=page[:start]+'return jeHoldMediaTags(() => window.ferrofinEnhancedPatch(changes, expected));'+page[end:]
start=page.index('await ApiClient.ajax({',page.index('async function jeClearClientTagCachesNow'))
end=page.index('Dashboard.hideLoadingMsg()',start)
page=page[:start]+'await window.ferrofinEnhancedPatch({ClearLocalStorageTimestamp:Date.now()},{});\n'+page[end:]
page+='\n'+content(Path('port/server-key.js'))
add('/Configuration/page.js','(() => {\n'+page+'\n})();','application/javascript')
pages={'Jellyfin Enhanced':conf/'configPage.html','JellyfinEnhancedMediaTags':conf/'mediaTagsPage.html'}
for path in sorted((root/'PluginPages').glob('*.html')):
    pages[path.stem[0].lower()+path.stem[1:]]=path
for name,path in pages.items():
    add('@'+name,content(path),'text/html')

for folder,base in [(js,'/js/'),(root/'Assets/Cdn','/cdn/')]:
    for path in sorted(folder.rglob('*')):
        if not path.is_file():continue
        route=base+path.relative_to(folder).as_posix()
        mime={'.js':'application/javascript','.json':'application/json','.woff2':'font/woff2'}.get(path.suffix) or mimetypes.guess_type(str(path))[0] or 'application/octet-stream'
        data=content(path) if path.suffix in ('.js','.css','.html') else path.read_bytes()
        if path.name=='admin-tags.js':
            start=data.index('patch: (changes, expected) => ApiClient.ajax({')
            end=data.index('}),',data.index("dataType: 'json'",start))+3
            data=data[:start]+'patch: (changes, expected) => window.ferrofinEnhancedPatch(changes, expected),'+data[end:]
        add(route,data,mime)
labels=json.loads((root/'Assets/PosterTags/quality-colours.json').read_text())['labels']
slugs={re.sub('[^a-z0-9]+','-',k.lower().replace('+','-plus')).strip('-'):k for k in labels}
assert len(slugs)==len(labels)
add('@quality',json.dumps(slugs),'application/json')
from palette import catalog
add("@styles",json.dumps(catalog()),"application/json")
add("@presets",json.dumps([json.loads(f.read_text()) for f in sorted((root/"Assets/TagPresets").glob("*.json"))]),"application/json")
add('/locales',json.dumps(sorted(f.stem for f in (js/'locales').glob('*.json'))),'application/json')
scripts=[x for x in json.loads((js/'component-scripts.json').read_text()) if not x.startswith('//')]
groups=json.loads((js/'component-groups.json').read_text())['groups']
assigned={name:g['id'] for g in groups for name in g['modules']}
assert all('/js/'+s in files for s in scripts)
assert set(assigned)<=set(scripts)
defaults=json.loads(Path('defaults.json').read_text())
for name in ['Name','Key','Category','Label']: defaults.pop(name,None)
defaults['Shortcuts']=[dict(zip(['Name','Key','Label','Category'],row)) for row in re.findall(r'\{ Name: "(.*?)", Key: "(.*?)", Label: "(.*?)", Category: "(.*?)" \}',page)]
assert len(defaults['Shortcuts'])>=20
defaults['NativePosterTagsEnabled']=False
defaults['TagCacheServerMode']=False
add('@defaults',json.dumps(defaults),'application/json')
engine,mime=files['/Configuration/jeAdmin.js']
files['/Configuration/jeAdmin.js']=(engine.replace(b'__BUILTIN_DEFAULTS__',json.dumps(defaults).encode()),mime)
with (out/'assets.bin').open('wb') as pack,(out/'assets.rs').open('w') as code:
    code.write('static DATA: &[u8] = include_bytes!("assets.bin");\n')
    code.write('static ASSETS: &[(&str,&str,usize,usize)] = &[\n')
    for path,(data,mime) in sorted(files.items()):
        pos=pack.tell()
        pack.write(data)
        code.write(f'("{path}","{mime}",{pos},{pack.tell()}),\n')
    code.write('];\nstatic PAGES:&[&str]=&['+','.join(map(json.dumps,pages))+'];\n')
    code.write('static MODULES:&[(&str,&str)]=&[\n')
    for s in scripts:
        code.write(f'("{assigned.get(s,"core")}","/js/{s}"),\n')
    code.write('];\n')
if '--dump' in sys.argv:
    for name,(data,mime) in files.items():
        path=out/name.lstrip('/')
        path.parent.mkdir(exist_ok=True,parents=True)
        path.write_bytes(data)
