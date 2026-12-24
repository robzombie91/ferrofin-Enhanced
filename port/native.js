// All item reads run with the viewing account. Reject results arriving after sign-out.
JE.ferrofinLibrary = (() => {
    const norm = id => String(id || '').replace(/-/g,'').toLowerCase();
    async function query(options) {
        const user = ApiClient.getCurrentUserId();
        if (!user) throw Error('No signed-in viewer');
        const data = await ApiClient.ajax({type:'GET', dataType:'json',
            url:ApiClient.getUrl('/Items',{Recursive:true, Fields:'ProviderIds,ProductionLocations,EndDate,Status', ...options, UserId:user})});
        if (user !== ApiClient.getCurrentUserId()) throw Error('Session changed');
        return data.Items || [];
    }
    async function byIds(ids) {
        const wanted = new Set(ids.map(norm).filter(id=>/^[a-f0-9]{32}$/.test(id)));
        if (!wanted.size) return [];
        const matches = await query({Ids:[...wanted].join(','),Limit:wanted.size});
        return matches.filter(item=>wanted.has(norm(item.Id)));
    }
    function describe(i) {
        return {id:i.Id,name:i.Name,type:i.Type,tmdbId:i.ProviderIds?.Tmdb,
            birthDate:i.PremiereDate,deathDate:i.EndDate,birthPlace:i.ProductionLocations?.[0]};
    }
    async function detail(id) {
        const user = ApiClient.getCurrentUserId();
        if (!user) throw Error('No signed-in viewer');
        const item = await ApiClient.getItem(user,id);
        if (user !== ApiClient.getCurrentUserId() || norm(item.Id)!==norm(id)) throw Error('Item unavailable');
        return describe(item);
    }
    async function people(ids) {
        const items = await byIds(ids);
        return {people:Object.fromEntries(items.filter(i=>i.Type==='Person').map(i=>[norm(i.Id),describe(i)]))};
    }
    async function provider(providers,types) {
        const pairs=Object.entries(providers).filter(([,v])=>v && /^[\w-]+$/.test(v));
        if(!pairs.length) return null;
        const rows=await query({AnyProviderIdEquals:pairs.map(([k,v])=>k+'.'+v).join(','),IncludeItemTypes:types,Limit:50});
        return rows.find(i=>i.Type===types && pairs.some(([k,v])=>String(i.ProviderIds?.[k])===String(v)))?.Id || null;
    }
    async function calendar(events) {
        const results=[];
        const user=ApiClient.getCurrentUserId();
        for (let i=0;i<events.length;i+=30) {
            if(user!==ApiClient.getCurrentUserId()) throw Error('Session changed');
            const batch=events.slice(i,i+30);
            const providers=batch.map(e=>[e.tmdbId && 'Tmdb.'+e.tmdbId,e.tvdbId && 'Tvdb.'+e.tvdbId,e.imdbId && 'Imdb.'+e.imdbId].filter(Boolean));
            const values=[...new Set(providers.flat())];
            const rows=values.length ? await query({AnyProviderIdEquals:values.join(','),IncludeItemTypes:'Series,Movie',Limit:100}) : [];
            for (const [j,event] of batch.entries()) {
                const found=rows.find(item=>item.Type===event.type && Object.entries(item.ProviderIds || {}).some(([k,v])=>providers[j].includes(k+'.'+v)));
                if (found) results.push({id:event.id,isFavorite:!!found.UserData?.IsFavorite,isWatched:!!found.UserData?.Played});
            }
        }
        return {results};
    }
    async function inCollection(movie,collections) {
        const user=ApiClient.getCurrentUserId();
        for (const parent of collections) {
            if(user!==ApiClient.getCurrentUserId()) throw Error('Session changed');
            const rows=await query({ParentId:parent,Ids:movie,Limit:1});
            if(rows.some(i=>norm(i.Id)===norm(movie))) return true;
        }
        return false;
    }
    async function activity(limit,offset) {
        const UserId=ApiClient.getCurrentUserId();
        if(JE.pluginConfig?.ActivityFeedEnabled===false) return {items:[]};
        if(JE.core?.api?.plugin && UserId) {
            let page;
            try {
                page=await JE.core.api.plugin('/activity?limit='+Math.min(limit,200)+(offset==null?'':'&offset='+offset),{skipCache:true,skipRetry:true});
            } catch(e) {
                if(e?.status===403 || e?.status===401) return {items:[]};
                if(offset>0) throw e;
            }
            if(UserId!==ApiClient.getCurrentUserId()) throw Error('Session changed');
            if(Array.isArray(page?.items)) return page;
        }
        if(JE.pluginConfig?.ActivityFeedShowWatched===false) return {items:[]};
        const rows=await query({IncludeItemTypes:'Movie,Episode,Video',SortBy:'DatePlayed',
            SortOrder:'Descending',EnableUserData:true,Limit:Math.min(limit,200)});
        const items=[];
        for(const Item of rows) {
            const data=Item.UserData;
            const Timestamp=Date.parse(data?.LastPlayedDate);
            if(!Number.isFinite(Timestamp)) continue;
            const Completed=!!data.Played && !data.PlaybackPositionTicks;
            const Progress=Completed ? 1 : Math.min(1,(data.PlaybackPositionTicks||0)/(Item.RunTimeTicks||Infinity));
            items.push({ActivityType:'Watched',UserId,UserName:'You',Item,Timestamp,Completed,Progress});
        }
        return {items};
    }
    function aired(ep) {
        const date=ep?.air_date;
        if(!/^\d{4}-\d{2}-\d{2}$/.test(date) || !Number.isFinite(Date.parse(date)) ||
            new Date(date).toISOString().slice(0,10)!==date ||
            !Number.isInteger(ep.season_number) || ep.season_number<0 ||
            !Number.isInteger(ep.episode_number) || ep.episode_number<1) return null;
        return {date,season:ep.season_number,episode:ep.episode_number,type:ep.episode_type||null};
    }
    async function series(ids) {
        const viewer=ApiClient.getCurrentUserId();
        const rows=await byIds(ids), result={}, pending=new Map();
        for(const row of rows) {
            if(row.Type!=='Series') continue;
            const id=norm(row.Id), tmdb=String(row.ProviderIds?.Tmdb || '');
            if(row.Status) result[id]={status:row.Status==='Continuing'?'Returning Series':row.Status};
            if(!JE.pluginConfig?.TmdbEnabled || !/^[1-9]\d{0,9}$/.test(tmdb)) continue;
            if(!pending.has(tmdb)) pending.set(tmdb,[]);
            pending.get(tmdb).push(id);
        }
        const queue=[...pending.entries()];
        const current=()=>viewer===ApiClient.getCurrentUserId();
        async function worker() {
            while(queue.length && current()) {
                const [tmdb,keys]=queue.shift();
                try {
                    const path='/tmdb/tv/'+tmdb;
                    const show=await JE.core.api.plugin(path+'?scheduleItem='+keys[0],{skipRetry:true,skipCache:true});
                    if(!current() || String(show?.id)!==tmdb) continue;
                    const lastAired=aired(show.last_episode_to_air), nextAired=aired(show.next_episode_to_air);
                    const seasonEpisodes={};
                    for(const s of show.seasons||[]) {
                        if(Number.isInteger(s.season_number) && s.season_number>0 &&
                            Number.isInteger(s.episode_count) && s.episode_count>0)
                            seasonEpisodes[s.season_number]=s.episode_count;
                    }
                    let lastRegularAired=lastAired?.season>0 ? lastAired : null;
                    // A special can be newer than the most recent regular episode.
                    if(lastAired?.season===0) {
                        const season=Math.max(0,...(show.seasons||[]).filter(s=>s.air_date && s.air_date<=lastAired.date)
                            .map(s=>s.season_number).filter(n=>seasonEpisodes[n]));
                        if(season && current()) {
                            try {
                                const data=await JE.core.api.plugin(path+'/season/'+season,{skipRetry:true});
                                lastRegularAired=data.episodes.map(aired).filter(e=>e?.season===season && e.date<=lastAired.date)
                                    .sort((a,b)=>b.date.localeCompare(a.date)||b.episode-a.episode)[0]||null;
                            } catch { /* keep the series facts */ }
                        }
                    }
                    for(const id of keys) result[id]={status:show.status||result[id]?.status,
                        lastAired,lastRegularAired,nextAired,seasonEpisodes};
                } catch(e) {
                    if([401,429,503].includes(e?.status)) queue.length=0;
                }
            }
        }
        await Promise.all(Array.from({length:Math.min(3,queue.length)},worker));
        if(!current()) throw Error('Session changed');
        return result;
    }
    let leavingCache;
    async function addLeaving(items) {
        if (!JE.pluginConfig?.LeavingSoonAvailable || !(JE.currentSettings?.statusTagsLeaving ?? JE.pluginConfig.StatusTagsLeaving)) return;
        const user=ApiClient.getCurrentUserId();
        if (!user) return;
        if (leavingCache?.user!==user || Date.now()>=leavingCache.expires) {
            const pending=ApiClient.ajax({type:'GET',dataType:'json',url:ApiClient.getUrl('/JellyfinEnhanced/leaving-soon/list',{badges:1,userId:user})});
            leavingCache={user,expires:Date.now()+60000,rows:Promise.resolve(pending)
                .then(data=>new Map(data.items.map(i=>[norm(i.id),{DeleteAt:i.deleteAt}]))).catch(()=>new Map())};
        }
        const leaving=await leavingCache.rows;
        if (user!==ApiClient.getCurrentUserId()) throw Error('Session changed');
        for(const item of items) {
            const badge=[item.Id,item.SeasonId,item.SeriesId].map(id=>leaving.get(norm(id))).filter(Boolean)
                .sort((a,b)=>(a.DeleteAt??Infinity)-(b.DeleteAt??Infinity))[0];
            if(badge) item.Leaving=badge;
        }
    }
    return {addLeaving,activity,series,detail,people,provider,calendar,inCollection,byIds};
})();
