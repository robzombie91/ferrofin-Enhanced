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
    function languageTags(codes) {
        const prefix=JE.pluginConfig.AudioLanguageTagPrefix || 'JE Language: ';
        if(typeof Intl.DisplayNames !== 'function') return {};
        const names=new Intl.DisplayNames(['en'],{type:'language'});
        const entries={};
        for (const code of codes) {
            try {
                const tag=code.replace(/_/g,'-');
                const base=names.of(tag.split('-')[0]), variant=names.of(tag);
                entries[code]={baseTag:prefix+base,variantTag:variant===base?null:prefix+variant};
            } catch { /* unknown language */ }
        }
        return entries;
    }
    async function activity(limit) {
        const UserId=ApiClient.getCurrentUserId();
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
    async function series(ids) {
        const rows=await byIds(ids);
        return Object.fromEntries(rows.filter(i=>i.Type==='Series' && i.Status)
            .map(i=>[norm(i.Id),{status:i.Status==='Continuing'?'Returning Series':i.Status}]));
    }
    return {activity,series,detail,people,provider,calendar,inCollection,languageTags,byIds};
})();
