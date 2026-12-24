// Use the current web client's authenticated library API. No admin token or
// server-side impersonation. Chunk IDs to stay within typical URI limits.
async function ferrofinItems(userId,ids) {
    const current = () => userId && ApiClient.getCurrentUserId()===userId;
    if (!current()) throw Error('Session changed');
    const items=[];
    const unique=[...new Set(ids)].filter(id=>/^[a-f0-9-]{1,64}$/i.test(id));
    for(let i=0;i<unique.length;i+=40) {
        if(!current()) throw Error('Session changed');
        const part=unique.slice(i,i+40);
        const result=await ApiClient.ajax({type:'GET',dataType:'json',
            url:ApiClient.getUrl('/Items',{UserId:userId,Ids:part.join(','),Limit:part.length,
                Fields:'MediaSources,MediaStreams,Genres,ProviderIds,DateCreated,Tags,Studios,People,ProductionLocations,Overview,OriginalTitle,ParentId'})});
        if(!current()) throw Error('Session changed');
        items.push(...(result.Items||[]));
    }
    return {Items:items};
}

async function ferrofinStats(itemId,mediaSourceId,signal) {
    const user=ApiClient.getCurrentUserId();
    const first=(await ferrofinItems(user,[itemId])).Items[0];
    if(!first) throw Error('Item unavailable');
    const container=['Series','Season','BoxSet'].includes(first.Type);
    const stats={size:0,totalRuntimeTicks:0,totalPlaybackTicks:0,progress:0};
    const add=item=>{
        const source=item.MediaSources?.find(m=>m.Id===mediaSourceId) || item.MediaSources?.[0];
        const ticks=source?.RunTimeTicks || item.RunTimeTicks || 0;
        stats.totalRuntimeTicks+=ticks;
        stats.totalPlaybackTicks+=item.UserData?.Played ? ticks : Math.min(ticks,item.UserData?.PlaybackPositionTicks||0);
        stats.size+=source?.Size || item.Size || 0;
    };
    if(!container) add(first);
    else {
        let offset=0;
        while(true) {
            if(signal?.aborted || ApiClient.getCurrentUserId()!==user) throw Error('Visit ended');
            const page=await ApiClient.ajax({type:'GET',dataType:'json',url:ApiClient.getUrl('/Items',{
                UserId:user,ParentId:itemId,Recursive:true,IncludeItemTypes:'Movie,Episode,Video',
                Fields:'MediaSources',StartIndex:offset,Limit:100})});
            if(ApiClient.getCurrentUserId()!==user) throw Error('Session changed');
            if(!page.Items?.length) break;
            page.Items.forEach(add);
            offset+=page.Items.length;
            if(offset>=page.TotalRecordCount || page.Items.length<100 || offset>=10000) break;
        }
    }
    if(stats.totalRuntimeTicks) stats.progress=Math.round(stats.totalPlaybackTicks*100/stats.totalRuntimeTicks);
    return stats;
}
