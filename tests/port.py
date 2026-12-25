"""Generate the client adapter tests from the actual packed runtime assets."""
import subprocess
import tempfile
from pathlib import Path
import json, re
with tempfile.TemporaryDirectory() as temp:
    root=Path(temp)
    subprocess.run(['python3','-B','port/assets.py',temp,'--dump'],check=True)
    panel=(root/"js/enhanced/settingspanel/ui-panel-template.js").read_text()
    assert panel.count("episodePreviewToggle")==1 and "github.com/Namo2/InPlayerEpisodePreview" in panel
    assert panel.count("franchisePreviewToggle")==1 and "franchisePreviewEnabled" in (root/"js/enhanced/settingspanel/ui-panel-settings.js").read_text()
    assert "episodePreviewEnabled" in (root/"js/enhanced/settingspanel/ui-panel-settings.js").read_text()
    print(Path('tests/episode-preview.js').read_text().replace('// PLAYER', (root/'js/enhanced/player/now-playing.js').read_text()))
    html=(root/'@Ferrofin Enhanced').read_text()
    assert '<title>Ferrofin Enhanced</title>' in html
    assert 'plugin="Ferrofin Enhanced"' in html
    assert 'Ferrofin%20Enhanced' in (root/'Configuration/page.js').read_text()
    assert 'Ferrofin Enhanced' in (root/'js/locales/en.json').read_text()
    server=(root/'js/enhanced/admintags/sections/server.js').read_text()
    engine=(root/'Configuration/jeAdmin.js').read_text()
    assert 'Jellyfin Enhanced</a> by n00bcodr' in engine
    assert 'Ferrofin Enhanced' in panel and 'Jellyfin Enhanced' not in panel
    assert 'je-docs-img/' not in engine and 'View screenshot' in engine
    assert not (root/'cdn/je-docs-img').exists()
    assert 'arrTagsClearOldTags' not in engine and 'Refresh Enhanced metadata' in engine
    assert '/audio-language-tags' in (root/'js/enhanced/itemdetails/features-details-media-info.js').read_text()
    for key in ('FerrofinMetadataEnabled','FerrofinCommunityRating','FerrofinAutoSeasonRequests','FerrofinAutoMovieRequests','FerrofinRemoveWatchedRequests'):
        assert f"prop: '{key}'" in engine
    assert "source: 'auto'" in (root/'js/elsewhere/reviews.js').read_text()
    assert len(list((root/'cdn/jellyfish/colors').glob('*.css')))==16
    assert 'native-poster-tags/preview/'  in server and 'nativePosterTagsEnabled' not in server
    assert 'addLeaving(items)' in (root/'js/tags/tag-pipeline.js').read_text()
    assert (root/'Configuration/jeAdmin.js').read_text().count('Reconcile maintenance access')>=2
    assert "const savedAction = config.MaintenancePolicyOptIn ? config.MaintenanceModeAction : 'none';" in (root/'Configuration/page.js').read_text()
    assert len(re.findall(r'<button[^>]+data-tab=',html))==14
    assert (root/'Configuration/jeAdmin.css').stat().st_size>30000
    assert ' : isAdministrator()' not in (root/'js/tags/tag-item-editor.js').read_text()
    assert "id: 'item-looks'" not in (root/'js/enhanced/admintags/sections/rules.js').read_text()
    assert '/admin/configuration' not in (root/'js/core/tag-look.js').read_text()
    assert 'TagLookItemOverrides' not in json.loads(Path('public-fields.json').read_text())
    assert "await post('/import-self', {})" in (root/'js/jellyseerr/api.js').read_text()
    assert 'Import Ferrofin users to Seerr' in (root/'Configuration/jeAdmin.js').read_text()
    reviews=(root/'js/elsewhere/reviews.js').read_text()
    assert 'if (tmdbKey || (anilistReviewsEnabled && anilistQuery(item)))' in reviews
    assert 'tmdbReviewsEnabled && tmdbKey ? fetchReviews' in reviews
    print(reviews[reviews.index('const movieAniListIds='):reviews.index('async function fetchAnilistReviews')])
    print("""
    const pokemon={Type:'Movie',Name:'Pokémon: The First Movie – Mewtwo Strikes Back',ProductionYear:1999,Genres:['Adventure'],ProviderIds:{Tmdb:'10228'}};
    if(anilistQuery(pokemon)!=='anilistId=528') throw Error('Regional movie cross-reference');
    if(anilistQuery({...pokemon,Type:'Series'})!==null) throw Error('Movie ID applied to TV');
    if(anilistQuery({...pokemon,ProviderIds:{Tmdb:10228,AniList:42}})!=='anilistId=42') throw Error('Explicit AniList override');
    const animeFilm={Type:'Movie',Name:'A & B',OriginalTitle:'Original',ProductionYear:2000,Genres:['Animation']};
    if(anilistQuery(animeFilm)!=='kind=movie&year=2000&title=A%20%26%20B&original=Original') throw Error('AniList movie lookup');
    if(!anilistQuery({...animeFilm,ProviderIds:{Tmdb:'101'}}).endsWith('&tmdbId=101')) throw Error('AniList regional movie');
    if(anilistQuery({...animeFilm,ProviderIds:{AniList:42,Tmdb:'101'}})!=='anilistId=42') throw Error('AniList explicit ID');
    if(anilistQuery({...animeFilm,Type:'Series'})?.startsWith('kind=series')!==true || anilistQuery({...animeFilm,Genres:['Drama']})) throw Error('AniList scope');
    """)
    assert 'reviews.slice(0, 10)' not in reviews
    print("async function animeChecks(){")
    print(reviews[reviews.index('async function fetchAnilistReviews'):reviews.index('        /**',reviews.index('async function fetchExternalReviews'))])
    print("""
    const anilistReviewsEnabled=true,tmdbReviewsEnabled=true;
    const fetchReviews=async()=>Array(10).fill({source:'tmdb'});
    const JE={core:{api:{plugin:async()=>({AniListId:42,Reviews:[{Author:'A',Score:80}]})}}};
    const mixed=await fetchExternalReviews(animeFilm,'10','Movie');
    check(mixed.length===11 && mixed[0].source==='anilist' && mixed[0].author_details.rating===8,'AniList with full TMDB page');
    JE.core.api.plugin=async()=>({Reviews:[]});
    check((await fetchExternalReviews(animeFilm,null,'Movie')).anilistMessage.includes('no unique'),'unmatched title');
    JE.core.api.plugin=async()=>({AniListId:42,Reviews:[]});
    check((await fetchExternalReviews(animeFilm,null,'Movie')).anilistMessage.includes('ID 42'),'empty catalog');
    JE.core.api.plugin=async()=>{throw {status:429}};
    check((await fetchExternalReviews(animeFilm,null,'Movie')).anilistMessage.includes('429'),'rate limit');
    }
    """)
    import xml.etree.ElementTree as ET
    sprite=ET.parse(root/'cdn/flags.svg')
    flags={v.attrib['id'] for v in sprite.findall('{http://www.w3.org/2000/svg}view')}
    assert len(flags)==258 and {'us','jp','gb','br','in'}<=flags
    assert '/web/cdn/flags.svg' in (root/'js/plugin.js').read_text()
    for file in ['tags/ratingtags.js','enhanced/player/osd-rating.js']:
        rating=(root/'js'/file).read_text()
        assert 'assets/img/' not in rating and 'rottentomatoes_fresh.png' in rating
    for ref in re.findall(r"iconImg: '([^']+)'", (root/'Configuration/jeAdmin.js').read_text()):
        assert (root/'cdn'/ref).is_file() or ref in ('anilist-static/icon.svg','mdblist-static/favicon.ico','ddd-static/favicon.ico'), ref
    theme=(root/'js/enhanced/themer.js').read_text()
    print("""(function(){
        const window={JellyfinEnhanced:{cdn:{url:()=>""}},addEventListener(){}};
        let sheet=null, footer='"Matrix Red"';
        const document={documentElement:{},head:{appendChild(node){sheet=node;}},
            getElementById:id=>sheet?.id===id?sheet:null,
            createElement:()=>({remove(){sheet=null;}})};
        const getComputedStyle=()=>({getPropertyValue:name=>name==='--elegantFinFooterText'?footer:''});
        const console={log(){}};
    """)
    print(theme)
    print("""
        const theme=window.JellyfinEnhanced.themer;
        theme.init();
        const css=sheet.textContent;
        for(const rule of ['.layout-desktop #itemDetailPage','.nextUpSection','#listChildrenCollapsible','grid-column: 1 / -1'])
            if(!css.includes(rule)) throw Error('Missing NetFin rule '+rule);
        const first=sheet;
        theme.detectActiveTheme();
        if(sheet!==first) throw Error('Duplicate NetFin override');
        footer='ElegantFin';
        theme.detectActiveTheme();
        if(sheet) throw Error('Leaked NetFin override');
    })();""")
    for js in root.rglob('*.js'):
        print('new Function('+json.dumps(js.read_text())+');')
    for page in root.glob('@*'):
        for snippet in re.findall(r'<script[^>]*>(.*?)</script>',page.read_text(),re.S):
            print('new Function('+json.dumps(snippet)+');')
    print(Path('tests/visibility.js').read_text().replace('/* PACKED_EVENTS */',(root/'js/enhanced/events.js').read_text()))
    page=(root/'Configuration/page.js').read_text()
    assert 'Branding/Splashscreen' in page and 'data-fe-splash' in (root/'Configuration/jeAdmin.js').read_text()
    assert 'olderOffset' in (root/'js/extras/activity-page.js').read_text()
    key=page[page.rindex("JEAdmin.onDocument('click', async event => {"):page.rindex('})();')]
    plugin=(root/'js/plugin.js').read_text()
    home=plugin.index('JE.ferrofinLeavingHome =')
    assert 'JE.initialized = true; JE.ferrofinLeavingHome.start();' in plugin
    assert 'Home row enabled in Ferrofin web.' in (root/'js/enhanced/admintags/sections/badges.js').read_text()
    assert 'Show up to 20 titles' in (root/'Configuration/jeAdmin.js').read_text()
    print(Path('tests/leaving-home.js').read_text().replace('/* HOME */',plugin[home:plugin.index('})();',home)+5]))
    i=plugin.index('JE.ferrofinLibrary =')
    native=plugin[i:plugin.index('})();',i)+5]
    print(Path('tests/native.js').read_text().replace('/* NATIVE */',native).replace('/* KEY */',key))
    print(Path('tests/integration.js').read_text())
    bridge=(root/'Configuration/jeAdmin.js').read_text()
    for name in ['Sync watchlists from Ferrofin to Seerr','Sync watchlists from Seerr to Ferrofin','Sync watchlist removals','SyncJellyfinWatchlistToSeerr']:
        assert name in bridge, name
    print(bridge[bridge.index('window.ferrofinEnhancedPatch ='):])
    print(Path('port/library.js').read_text())
    print('integration().catch(e=>{console.error(e);process.exitCode=1})')
    page=(root/'Configuration/page.js').read_text()
    handler=page[page.index('async function testTmdbConnection('):page.index('// Plugin detection state.')]
    print(Path('tests/tmdb-button.js').read_text().replace('/* HANDLER */',handler))
    print('testButton().catch(e=>{console.error(e);process.exitCode=1})')
