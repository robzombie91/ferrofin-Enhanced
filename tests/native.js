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
