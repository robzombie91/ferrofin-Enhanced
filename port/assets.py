"""Pack pinned Jellyfin Enhanced resources and adapt their server URL prefix."""
import base64, json, re, sys, mimetypes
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
    library=Path('port/library.js').read_text()
    if path.name=='tag-pipeline.js':
        library=library.replace('    return {Items:items};',"""    await window.JellyfinEnhanced?.ferrofinLibrary?.addLeaving(items);
    if (!current()) throw Error('Session changed');
    return {Items:items};""")
    return "(() => {\n"+library+source+"\n})();"

def content(path):
    source=path.read_text(encoding='utf-8-sig')
    if path==root/'js/enhanced/config.js':
        source=source.replace('autoPipEnabled: false,', 'autoPipEnabled: false, episodePreviewEnabled: true, franchisePreviewEnabled: true,', 1)
    if path==root/'js/enhanced/settingspanel/ui-panel-template.js':
        # Match the surrounding playback controls, including theme colors.
        start=source.rindex('<div style="margin-bottom:', 0, source.index('id="autoPipToggle"'))
        end=source.index('</label>', start)
        end=source.index('</div>', end)+6
        def preview_toggle(key, title, description):
            control=source[start:end].replace('autoPipToggle',key+'Toggle').replace('autoPipEnabled',key+'Enabled')
            return control.replace("${JE.t('panel_settings_auto_pip')}",title).replace("${JE.t('panel_settings_auto_pip_desc')}",description)
        toggle=preview_toggle('episodePreview','In-player episode preview',
            'Browse seasons and play episodes from the player. Inspired by <a href="https://github.com/Namo2/InPlayerEpisodePreview" target="_blank" rel="noopener noreferrer">Namo2’s InPlayerEpisodePreview</a>.')
        franchise=preview_toggle('franchisePreview','In-player Franchise Organizer integration',
            'Browse franchise watch orders and Next Up during playback. Requires Franchise Organizer.')
        source=source[:end]+'\n'+toggle+'\n'+franchise+source[end:]
    if path==root/'js/enhanced/settingspanel/ui-panel-settings.js':
        i=source.index("addSettingToggleListener('autoPipToggle'")
        source=source[:i]+"addSettingToggleListener('episodePreviewToggle', 'episodePreviewEnabled', 'panel_settings_ui_rating_tags_scope_episodes');\n        addSettingToggleListener('franchisePreviewToggle', 'franchisePreviewEnabled', 'panel_settings_random_button_source_collections');\n        "+source[i:]
    if path==root/'js/enhanced/player/now-playing.js':
        source += '\n' + Path('port/franchise-preview.js').read_text() + '\n' + Path('port/episode-preview.js').read_text()
    if path==root/'js/enhanced/admintags/sections/server.js':
        source=source.replace("            { id: 'tagCacheExcludeLibraries'", """            { id: 'tagCacheViewerMode', key: 'TagCacheViewerMode', type: 'switch', label: 'Personal tag snapshots', desc: 'Unrestricted users can load their own library pages. Protected titles are omitted when Spoiler Guard is on. Excluded libraries are skipped.' },
            { id: 'tagCacheBudgetMiB', key: 'TagCacheBudgetMiB', type: 'number', min: 1, max: 16, fallback: 2, label: 'Snapshot limit (MiB)', desc: 'Leave space for two snapshots and other settings. Raise the Ferrofin plugin state quota before increasing this limit.' },
            { id: 'tagCacheExcludeLibraries'""")
        i=source.index("        title: 'Native poster tags'")
        j=source.index("    });",i)
        source=source[:i]+Path('port/poster-preview.js').read_text()+source[j:]
        i=source.index("desc: 'Tags load at once")
        j=source.index("', read:",i)
        source=source[:i]+"desc: 'Administrator snapshots default to 2 MiB. Other viewers use their signed-in library. Rebuild after changing library exclusions. Turn off Spoiler Guard to use the snapshot."+source[j:]
    if path==root/'Configuration/page/55-overview.js':
        source=source.replace("|| bool('syncJellyseerrWatchlist');", "|| bool('syncJellyseerrWatchlist') || bool('syncJellyfinWatchlistToSeerr');")
        source=source.replace('var watchlistWarn = watchlistAny && hasKefinTweaks !== true;', 'var watchlistWarn = false;')
    if path.name=='reviews.js':
        source=source.replace('body: { text, target: targets.server }', "body: { text, source: 'auto', target: targets.server }")
    if path==root/'Configuration/admin/sections.js':
        start=source.index('    const shot = (alt, file, small)')
        end=source.index('    JEAdmin.define(',start)
        source=source[:start]+"""    const shot = (alt, file) => ' <a href="https://cdn.jsdelivr.net/gh/n00bcodr/Jellyfin-Enhanced@main/docs/images/' + file + '" target="_blank" rel="noopener noreferrer">View screenshot: ' + alt + '</a>';
""" +source[end:]
        source=source.replace("title: 'Audio Language Tags'", "title: 'Ferrofin Metadata and Audio Language Tags'")
        source=source.replace("                { id: 'audioLanguageTagSyncEnabled'", """                { id: 'ferrofinMetadataEnabled', prop: 'FerrofinMetadataEnabled', type: 'toggle', label: 'Enable Ferrofin metadata provider', desc: 'Review the audio and Arr tag switches first. Tags are visible throughout the library. Enable Ferrofin Enhanced in the library metadata downloaders for movies and series. Schedule Refresh Enhanced metadata to check existing items ten at a time. Existing tags cannot be deleted by a provider.' },
                { id: 'ferrofinCommunityRating', prop: 'FerrofinCommunityRating', type: 'toggle', label: 'Offer cached MDBList community scores', desc: 'Enable MDBList and fetch ratings first. The provider uses your community rating source and fallback. Put Enhanced last to fill gaps. Ferrofin applies the library provider order and field locks.' },
                { id: 'audioLanguageTagSyncEnabled'""")
        source=re.sub(r"desc: 'Adds each movie.*audio languages as Jellyfin tags.*", "desc: 'Adds base and regional audio language tags from movie versions and series episodes. Requires the metadata provider and a local Ferrofin API key.' },",source)
        source=re.sub(r"desc: 'Fetches all tags from Radarr.*", "desc: 'Adds matching Radarr and Sonarr tags using the Ferrofin metadata provider. Enable it under Ferrofin Metadata and Audio Language Tags. Leave the filter empty to include all labels. Existing tags remain in the library.' },",source)
        a=source.index("            { id: 'arrTagsClearOldTags'")
        b=source.index("            { id: 'arrTagsShowAsLinks'",a)
        source=source[:a]+source[b:]
        source=source.replace("Sync to Jellyfin Filter","Sync to Ferrofin Filter").replace("specific tags from *arr to Jellyfin","specific tags from *arr to Ferrofin")
    if path.name=='50-dependencies.js':
        source=source.replace("'arrTagsClearOldTags',", "")
    if path==root/'Configuration/admin/sections.js':
        source=source.replace(r"Can fill in Jellyfin\'s own missing Community/Critic Rating fields", "Can fill missing scores in Enhanced tag snapshots")
        source=source.replace('Sync ratings into Jellyfin (scheduled task)', 'Ratings in Enhanced tag snapshots')
        a=source.index("                    tog('mdblistRatingsAutoSyncEnabled'")
        b=source.index("                    sel('mdblistCommunityRatingSource'",a)
        source=source[:a]+"""                    tog('mdblistRatingsAutoSyncEnabled', 'Use cached MDBList scores in Media Tags', 'Enable server tag snapshots and rebuild after fetching ratings. Ferrofin library metadata stays unchanged.'),
"""+source[b:]
        source=source.replace('shown by Jellyfin,','shown by Enhanced,')
        a=source.index("                    tog('mdblistRatingsOverwriteExisting'")
        b=source.index('\n',a)
        source=source[:a]+"""                    tog('mdblistRatingsOverwriteExisting', 'Prefer cached scores', 'Replace existing scores in the tag snapshot when a cached score is available.', { showIf: 'mdblistRatingsAutoSyncEnabled' })"""+source[b:]
        source=source.replace('A found title stays cached', 'The cache holds up to 128 entries. A found title stays cached').replace('Already-fresh titles are skipped on a re-run, so it', 'Each run scans up to 100 titles, fetches up to 20 missing scores and skips fresh entries. It')
        source=source.replace("prop: 'AutoSeasonRequestEnabled'", "prop: 'FerrofinAutoSeasonRequests'").replace("prop: 'AutoMovieRequestEnabled'", "prop: 'FerrofinAutoMovieRequests'")
        source=source.replace("prop: 'AutoRequestRemovalEnabled'","prop: 'FerrofinRemoveWatchedRequests'").replace('Runs daily through the','Schedule the').replace('scheduled task (Dashboard &gt; Scheduled Tasks)','daily (Dashboard &gt; Scheduled Tasks)')
        start=source.index("            { type: 'note', html: 'A <strong>Jellyfin watchlist")
        end=source.index("            ] }",source.index("{ id: 'watchlistRemovalSync'",start))
        block=source[start:end]
        block=re.sub(r"A <strong>Jellyfin watchlist.*", "Ferrofin likes are your watchlist. Schedule the enabled tasks in Ferrofin. Only linked accounts and unique library matches can sync.' },",block)
        block=re.sub(r"Decide whose removals count.*", 'Schedule "Sync watchlist removals" after the addition tasks. The first run records shared titles. Later runs can clear likes or remove Seerr entries for those titles. Library files are unaffected.\' },',block)
        block=re.sub(r"desc: '<strong>Jellyfin decides.*", "desc: 'Clearing a like counts as a removal. Choose which side can remove entries from the other list.' }",block)
        block=block.replace(' Changing it needs a Jellyfin restart.', '').replace('Sync Watchlist from','Sync watchlists from')
        source=source[:start]+re.sub(r'\bJellyfin\b','Ferrofin',block)+source[end:]
    if path==root/'Configuration/admin/sections.js':
        source=source.replace("                        T('activityFeedShowFavorited'", """                        T('activityFeedPlaybackHistory','ActivityFeedPlaybackHistory','Keep repeat plays','Keep up to 100 recent playback records per account. Earlier plays appear alongside current titles under the same activity visibility settings.',{default:false}),
                        T('activityFeedShowFavorited'""")
        source=source.replace('Show recently favorited','Show current favorites').replace('Titles users added to their favorites.', 'Current favorites have no date in Ferrofin.').replace('Titles users finished watching.', 'Recent playback, including unfinished titles.')
        source=source.replace('Auto import Jellyfin users to Seerr','Auto import Ferrofin users to Seerr')
        source=re.sub(r"Automatically import Jellyfin users into Seerr.*", "Create missing accounts when the web client checks Seerr access. Schedule Import Ferrofin users to Seerr for bulk imports. Save exclusions first. Only unrestricted users are eligible.' },",source)
        source=source.replace(" + ', next ' + when(s.NextRefresh)", " + ' (on demand)'")
        source=source.replace("manual: true, attrs: { checked: 'checked' }, label: 'Disable user accounts'", "manual: true, label: 'Disable user accounts'")
        source=source.replace("Users cannot log in at all until maintenance ends.", "Signs out affected non-admin users. Schedule Reconcile maintenance access every minute for timed and scheduled windows. End maintenance before removing the key or plugin.")
        source=source.replace("Scheduled action (leave both off for a banner-only window)", "Scheduled action (UTC). Schedule Reconcile maintenance access every minute for restrictions and restoration.")
    if path.name=='35-load.js':
        source=re.sub(r"const saved(Sched)?Action = config[.](Maintenance\w+Action)[^;]+;", r"const saved\1Action = config.MaintenancePolicyOptIn ? config.\2 : 'none';", source)
    if path.name=='40-save.js':
        source=source.replace("config.MaintenanceModeAffectedUsers = affectedUsers;", "config.MaintenanceModeAffectedUsers = affectedUsers; config.MaintenancePolicyOptIn = config.MaintenanceModeAction !== 'none' || config.MaintenanceScheduleAction !== 'none';")
        source=source.replace("action: config.MaintenanceModeAction || 'disable_accounts'", "action: config.MaintenanceModeAction || 'none'")
        source=source.replace("console.warn('[JE] Maintenance mode apply failed:', mmErr);", "console.warn('[JE] Maintenance mode apply failed:', mmErr); alert('Maintenance access update failed. Check accounts, the Ferrofin key and the Reconcile maintenance access task.');")
    if path==root/'Configuration/admin/sections.js':
        slot=source.index("                { id: 'splashScreenImageUrl'")
        end=source.index("                { type: 'note'",slot)
        source=source[:end]+"                { type: 'custom', html:"+json.dumps(Path('port/splash.html').read_text())+"},\n"+source[end:]
        start=source.index("                { id: 'activeStreamsEnabled'")
        source=source[:start]+"{ type:'custom', html:"+json.dumps(Path('port/server-key.html').read_text())+"},\n"+source[start:]
    if path==root/'js/enhanced/themer.js':
        source=source.replace('    JE.themer = {',Path('port/netfin.js').read_text()+'\n    JE.themer = {',1)
        source=source.replace('            let found = null;', '            syncNetFinRows(rootStyle);\n            let found = null;',1)
        source=source.replace('            this.detectActiveTheme();',"""            this.detectActiveTheme();
            window.addEventListener('load', () => this.detectActiveTheme(), {once:true});
            window.addEventListener('viewshow', () => this.detectActiveTheme(), true);""",1)
    if path==root/'js/plugin.js':
        start=source.index("            flagPng(code,")
        end=source.index("            // Material Symbols",start)
        source=source[:start]+"""            flagPng(code) { return this.flagSvg(code); },
            flagSvg(code) {
                const id=String(code).toLowerCase();
                return ApiClient.getUrl('/JellyfinEnhanced/cdn/flags.svg')+'#'+(id==='uk'?'gb':encodeURIComponent(id));
            },
"""+source[end:]
        i=source.index('    const JE = window.JellyfinEnhanced;')
        j=source.index('\n',i)
        source=source[:j]+'\n'+adapt(Path('port/native.js').read_text()+'\n'+Path('port/leaving-home.js').read_text())+source[j:]
        source=source.replace('JE.initialized = true;', 'JE.initialized = true; JE.ferrofinLeavingHome.start();')
        source=source.replace('seedDisplayLanguage(userId);', 'seedDisplayLanguage(userId); JE.ferrofinLeavingHome.start();',1)
    if path==root/'js/enhanced/admintags/sections/badges.js':
        source=source.replace("registered: 'Home row:", "web: 'Home row enabled in Ferrofin web.', registered: 'Home row:")
        source=source.replace('!maintainerr || !s ?', '!configured || !s ?')
        source=source.replace('Cards never ask the removal tool: the server reads it on a schedule and keeps the answer in the tag cache.', 'Provider membership refreshes on expiry or through the Refresh Leaving Soon task. Named collections use live viewer data.')
    if path==root/'Configuration/admin/sections.js':
        source=re.sub(r'A <strong>Leaving soon</strong> row on the .*', "Show up to 20 titles on the Ferrofin web home page, earliest removal first. Turn this off if you already use a KefinTweaks row.' },",source)
    if path.parent.name=='discovery' and path.name in ['collection-discovery.js','genre-discovery.js','network-discovery.js','person-discovery.js']:
        source,n=re.subn(r'fetchWithManagedRequest\(`/JellyfinEnhanced/(?:boxset|genre|studio|person)/\$\{(\w+)\}`, \{ signal \}\)',r'JE.ferrofinLibrary.detail(\1)',source)
        assert n==1,path
    if path==root/'js/elsewhere/reviews.js':
        start=source.index('        // Needs the AniList id')
        end=source.index('        /**',source.index('async function fetchExternalReviews',start))
        source=source[:start]+Path('port/anilist.js').read_text()+source[end:]
        source=source.replace('reviews.slice(0, 10).forEach','reviews.forEach')
        source=source.replace('reviewsSection.appendChild(summary);',"""reviewsSection.appendChild(summary);
                if (viewerIsAdmin && reviews?.anilistMessage) {
                    const note=document.createElement('p');
                    note.textContent=reviews.anilistMessage;
                    reviewsSection.appendChild(note);
                }""")
        source=source.replace('userReviewsEnabled ? fetchUserReviews','userReviewsEnabled && tmdbKey ? fetchUserReviews')
        source=source.replace('if (userReviewsEnabled && !ownReview)', 'if (tmdbId && userReviewsEnabled && !ownReview)')
        source=source.replace('if (!tmdbId) return;', 'if (!tmdbId && !(anilistReviewsEnabled && anilistQuery(item))) return;')
        source=source.replace('tmdbKey = String(tmdbId);','tmdbKey = tmdbId ? String(tmdbId) : null;')
        source=source.replace('if (tmdbKey) {','if (tmdbKey || (anilistReviewsEnabled && anilistQuery(item))) {')
    if path==root/'Configuration/admin/sections.js':
        source=source.replace('Will only work if AniList is a metadata provider, since items are matched by their AniList ID.', 'Uses an existing AniList ID first. For animated movies and series or titles without genres, missing IDs trigger a title and original title search on AniList. Only a unique release-year match is used.')
    if path.name in ('osd-rating.js','ratingtags.js'):
        for kind in ('fresh','rotten'):
            source=source.replace('assets/img/'+kind+'.svg', "${JE.cdn.url('mdblist-logos', 'rottentomatoes_"+kind+".png')}")
    if path.name=='activity-page.js':
        source=source.replace('time.textContent = relativeTime(entry.Timestamp);', "time.textContent = entry.Timestamp == null ? '' : relativeTime(entry.Timestamp);")
        source=source.replace('JE.core.api.plugin(`/activity?limit=${FEED_LIMIT}`)','JE.ferrofinLibrary.activity(FEED_LIMIT,0)')
        source=source.replace('        let feed = [];','        let feed = [];\n'+Path('port/activity-more.js').read_text())
        source=source.replace('feed = data?.items || [];','feed = data?.items || []; olderOffset = data?.nextOffset; older.hidden = olderOffset == null;')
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
        status="const status = JE.takePrefetched?.('SeerrUserStatus') || await get('/user-status', { skipCache: true });"
        source=source.replace(status,status.replace('const status','let status')+"""
            if (isCurrent() && status?.reason === 'unlinked' && JE.pluginConfig?.JellyseerrAutoImportUsers) {
                try {
                    await post('/import-self', {});
                    if (isCurrent()) status = await get('/user-status', { skipCache: true });
                } catch (error) {
                    console.warn('Seerr account import could not be confirmed');
                }
            }""")
        source=source.replace('MOVIE_COLLECTIONS_IDS_PER_REQUEST = 40;', 'MOVIE_COLLECTIONS_IDS_PER_REQUEST = 5;')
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
    if isinstance(data, str):
        data = data.encode()
    # Keep dashboard links and script selectors in sync with the display name.
    # Locale JSON arrives as bytes. Preserve compact JS and storage identifiers.
    if mime.startswith('text/') or mime in ('application/javascript', 'application/json'):
        data = data.replace(b'Jellyfin Enhanced', b'Ferrofin Enhanced')
        data = data.replace(b'Jellyfin%20Enhanced', b'Ferrofin%20Enhanced')
        data = data.replace(b'jellyfin enhanced', b'ferrofin enhanced')
    if path == '/Configuration/jeAdmin.js':
        credits = b'<ul class="jea-credits">'
        assert data.count(credits) == 1
        data = data.replace(credits, credits +
            b'<li><strong>Original plugin</strong><span>Based on '
            b'<a href="https://github.com/n00bcodr/Jellyfin-Enhanced" target="_blank" rel="noopener">'
            b'Jellyfin Enhanced</a> by n00bcodr</span></li>')
    files[path] = (data, mime)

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
page+='\n'+content(Path('port/splash.js'))+'\n'+content(Path('port/server-key.js'))
add('/Configuration/page.js','(() => {\n'+page+'\n})();','application/javascript')
pages={'Ferrofin Enhanced':conf/'configPage.html','JellyfinEnhancedMediaTags':conf/'mediaTagsPage.html'}
for path in sorted((root/'PluginPages').glob('*.html')):
    pages[path.stem[0].lower()+path.stem[1:]]=path
for name,path in pages.items():
    add('@'+name,content(path),'text/html')

for folder,base in [(js,'/js/'),(root/'Assets/Cdn','/cdn/'),(Path('port/cdn'),'/cdn/')]:
    for path in sorted(folder.rglob('*')):
        if not path.is_file():continue
        if path.parent.name=='je-docs-img':continue
        route=base+path.relative_to(folder).as_posix()
        mime={'.js':'application/javascript','.json':'application/json','.woff2':'font/woff2'}.get(path.suffix) or mimetypes.guess_type(str(path))[0] or 'application/octet-stream'
        data=content(path) if path.suffix in ('.js','.css','.html') else path.read_bytes()
        if path.name=='admin-tags.js':
            start=data.index('patch: (changes, expected) => ApiClient.ajax({')
            end=data.index('}),',data.index("dataType: 'json'",start))+3
            data=data[:start]+'patch: (changes, expected) => window.ferrofinEnhancedPatch(changes, expected),'+data[end:]
        add(route,data,mime)
# The original browser uses logical CDN paths, including extensionless award IDs.
icons=Path('port/icons')
for route,file,mime in [
    ('zesty/images/logo/jellyfin-logo-light.png','zesty.png','image/png'),
    ('selfhst/png/youtube.png','youtube.svg','image/svg+xml'),
    ('dashboard-icons/svg/javascript.svg','javascript.svg','image/svg+xml'),
    ('jellyfish/logos/favicon.ico','jellyfish.png','image/png'),
    ('jelly-helper/media/favicon.ico','helper.ico','image/x-icon'),
]:
    add('/cdn/'+route,(icons/file).read_bytes(),mime)

# One shared SVG with named views over the original 2x sprite.
views=[]
for line in (icons/'flags.txt').read_text().splitlines():
    code,x,w,h=line.split()
    assert re.fullmatch('[a-z]{2}',code) and 0<=int(x)<=5652-int(w) and 0<int(h)<=15
    # Narrow flags need a tight viewport to avoid showing their neighbors.
    fit=' preserveAspectRatio="none"' if int(w)<18 else ''
    views.append(f'<view id="{code}" viewBox="{x} 0 {w} {h}"{fit}/>')
sprite=base64.b64encode((icons/'flags.png').read_bytes()).decode()
add('/cdn/flags.svg','<svg xmlns="http://www.w3.org/2000/svg" xmlns:xlink="http://www.w3.org/1999/xlink" width="20" height="15" viewBox="0 0 20 15">'+''.join(views)+f'<image width="5652" height="15" xlink:href="data:image/png;base64,{sprite}"/></svg>','image/svg+xml')
add('/cdn/flags-LICENSE',(icons/'flags-LICENSE').read_bytes(),'text/plain')

# Local metadata icons. Leave the original link text intact for unknown providers.
links={'anilist.co':'misc/anilist-icon.svg','youtube.com':'selfhst/png/youtube.png',
       'themoviedb.org':'selfhst/svg/tmdb.svg','letterboxd.com':'selfhst/svg/letterboxd.svg',
       'imdb.com':'mdblist-logos/imdb.png','trakt.tv':'mdblist-logos/trakt.png',
       'myanimelist.net':'mdblist-logos/myanimelist.png','rottentomatoes.com':'mdblist-logos/rottentomatoes.png',
        'doesthedogdie.com':'misc/ddd-favicon.ico','rogerebert.com':'mdblist-logos/rogerebert.png',
       'youtu.be':'selfhst/png/youtube.png','shokoanime.com':'selfhst/svg/shoko-server.svg',
       'jellyfin.org':'selfhst/svg/jellyfin.svg','sonarr.tv':'selfhst/svg/sonarr.svg',
       'radarr.video':'selfhst/svg/radarr-light-hybrid-light.svg','bazarr.media':'selfhst/svg/bazarr.svg',
       'metacritic.com':'mdblist-logos/metacritic.png' ,'mdblist.com':'mdblist-logos/master.png'}
rules=[]
for domain,file in links.items():
    assert '/cdn/'+file in files
    selector=f'.itemExternalLinks a:is([href*="://{domain}/"],[href*="://www.{domain}/"])'
    rules.append(selector+'{display:inline-block;width:1.6rem;height:1.6rem;vertical-align:middle;overflow:hidden;text-indent:-9999px;background:url("../'+file+'") center/contain no-repeat!important}')
add('/cdn/icon-metadata/public-icon.css','\n'.join(rules),'text/css')
labels=json.loads((root/'Assets/PosterTags/quality-colours.json').read_text())['labels']
slugs={re.sub('[^a-z0-9]+','-',k.lower().replace('+','-plus')).strip('-'):k for k in labels}
assert len(slugs)==len(labels)
# Use the same vocabulary and order as the card renderer, preserving stored slugs.
quality_source=(root/'js/tags/qualitytags.js').read_text()
editions=json.loads(re.search(r'const EDITIONS = (\{.*\});',quality_source)[1])
groups={label:('edition',None) for label in editions}
for name in ('resolution','dynamicRange','codec','audio','source','specialFormat'):
    group={'codec':'videoCodec','audio':'audioInfo'}.get(name,name)
    order=re.search(r'const '+name+r'Order = \[(.*?)\];',quality_source)[1]
    for rank,label in enumerate(re.findall(r"'([^']+)'",order)):
        groups[label]=(group,rank)
assert set(labels)-groups.keys()=={'Mixed'}
catalogue={slug:(label,*groups.get(label,('other',None))) for slug,label in slugs.items()}
add('@quality',json.dumps(catalogue),'application/json')
from palette import catalog
add("@styles",json.dumps(catalog({label:group for label,(group,_) in groups.items()})),"application/json")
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
