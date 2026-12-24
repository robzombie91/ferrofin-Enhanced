async function nativeChecks() {
    const JE={pluginConfig:{}};
    let user='viewer', reply, request, click;
    const ApiClient={getCurrentUserId:()=>user,getUrl:(path,query)=>({path,query}),
        ajax:async options=>{request=options;return reply;}};
    const JEAdmin={onDocument:(event,handler)=>{click=handler;}};
    /* NATIVE */
    /* KEY */
    const Id='a'.repeat(32);
    reply={Items:[{Id,Type:'Series',Status:'Ended'},{Id:'b'.repeat(32),Type:'Series',Status:'Continuing'}]};
    const series=await JE.ferrofinLibrary.series([Id]);
    check(series[Id].status==='Ended' && Object.keys(series).length===1,'series identity');
    check(request.url.query.UserId===user,'viewer query');
    reply={Items:[{Id,RunTimeTicks:200,UserData:{PlaybackPositionTicks:50,LastPlayedDate:'2025-01-01T00:00:00Z'}},{Id}]};
    const feed=await JE.ferrofinLibrary.activity(10);
    check(feed.items.length===1 && feed.items[0].Progress===0.25,'activity');
    JE.pluginConfig.TmdbEnabled=true;
    const calls=[];
    JE.core={api:{plugin:async path=>{
        calls.push(path);
        if(path==='/tmdb/tv/42/season/2') return {episodes:[
            {air_date:'2026-02-20',episode_number:4,season_number:2,episode_type:'finale'},
            {air_date:'2026-06-01',episode_number:5,season_number:2}]};
        if(path==='/activity?limit=10') return {items:[{UserName:'Other'}]};
        return {id:42,status:'Returning Series',seasons:[{season_number:2,episode_count:4,air_date:'2026-02-01'}],
            last_episode_to_air:{season_number:0,episode_number:1,air_date:'2026-03-01'},
            next_episode_to_air:{season_number:3,episode_number:1,air_date:'2026-04-01'}};
    }}};
    reply={Items:[{Id,Type:'Series',ProviderIds:{Tmdb:'42'},Status:'Ended'}]};
    const facts=(await JE.ferrofinLibrary.series([Id]))[Id];
    check(calls[0]==='/tmdb/tv/42?scheduleItem='+Id && facts.status==='Returning Series','scoped schedule');
    check(facts.lastAired.season===0 && facts.lastRegularAired.type==='finale' &&
        facts.nextAired.season===3 && facts.seasonEpisodes[2]===4,'schedule facts');
    check((await JE.ferrofinLibrary.activity(10)).items[0].UserName==='Other','shared feed');
    JE.core.api.plugin=async()=>{throw {status:403};};
    check((await JE.ferrofinLibrary.series([Id]))[Id].status==='Ended','schedule fallback');
    check(!(await JE.ferrofinLibrary.activity(10)).items.length,'denied feed');
    JE.core.api.plugin=async()=>{user='another';return {items:[{UserName:'Other'}]};};
    check(await JE.ferrofinLibrary.activity(10).then(()=>false,e=>e.message==='Session changed'),'discard stale feed');
    user='viewer';
    delete JE.core;
    JE.pluginConfig={LeavingSoonAvailable:true,StatusTagsLeaving:true};
    reply={items:[{id:Id,deleteAt:1000}]};
    const cards=[{Id},{Id:'b'.repeat(32)}];
    await JE.ferrofinLibrary.addLeaving(cards);
    check(cards[0].Leaving.DeleteAt===1000 && !cards[1].Leaving && request.url.path.startsWith('/Plugins/'),'leaving badges');
    const pending=JE.ferrofinLibrary.byIds([Id]);
    user='other';
    check(await pending.then(()=>false,e=>e.message==='Session changed'),'session switch');
    const field={value:' test-key '},status={},button={dataset:{}};
    const row={querySelector:s=>s==='input'?field:status,querySelectorAll:()=>[button]};
    button.closest=()=>row;
    for(const action of ['test','save','clear']) {
        button.dataset.feKey=action;
        await click({target:{closest:()=>button}});
        check(!button.disabled && request.url.path.startsWith('/Plugins/') && !request.url.path.includes('test-key'),'private key path');
        if(action==='clear') check(request.type==='DELETE' && !request.data,'delete');
        else check(request.type==='POST' && JSON.parse(request.data).key==='test-key' && JSON.parse(request.data).save===(action==='save'),'key action');
        check(!!field.value===(action==='test'),'key retention');
    }
}
