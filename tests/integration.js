const window=globalThis;
let stored={Defaults:{autoPauseEnabled:false},Other:10},user='abc';
const ApiClient={
    getPluginConfiguration:async id=>JSON.parse(JSON.stringify(stored)),
    updatePluginConfiguration:async(id,next)=>{stored=next;},
    getCurrentUserId:()=>user,
    getUrl:(url,query)=>query,
    ajax:async opts=>({Items:opts.url.Ids.split(',').map(Id=>({Id,Type:'Movie',RunTimeTicks:100,UserData:{PlaybackPositionTicks:20},MediaSources:[{Size:333}]}))})
};
function check(x,msg){if(!x) throw Error(msg);}
async function integration(){
    await nativeChecks();
    await leavingHomeChecks();
    await animeChecks();
    const read=await window.ferrofinEnhancedRead('test');
    check(read.AutoPauseEnabled===false && read.Shortcuts.length>20,'defaults');
    const result=await window.ferrofinEnhancedPatch({AutoPauseEnabled:true,SonarrApiKey:'dummy'},{AutoPauseEnabled:false});
    check(stored.Other===10 && stored.AutoPauseEnabled && !('SonarrApiKey' in result.values),'patch');
    let conflict=false;
    try{await window.ferrofinEnhancedPatch({Other:11},{Other:2});}catch(e){if(e.status===409) conflict=(await e.json()).conflicts.Other;}
    check(conflict===10 && stored.Other===10,'optimistic conflict');
    await window.ferrofinEnhancedPatch({Other:11},{Other:conflict});
    check(stored.Other===11,'keep mine');
    const a='a'.repeat(32), b='b'.repeat(32);
    const old={ItemId:a,Layout:'old'}, other={ItemId:b}, next={ItemId:a,Layout:'new'};
    stored.TagLookItemOverrides=[old,other];
    const edit=mutation=>window.ferrofinEnhancedPatch({TagLookItemOverrides:mutation},{});
    const saved=await edit({Set:[next],Remove:[],Expected:{[a]:old}});
    check(saved.values.TagLookItemOverrides[0].Layout==='new' && stored.TagLookItemOverrides[1].ItemId===b,'edit preserves other looks');
    let remote;
    try {await edit({Set:[],Remove:[a],Expected:{[a]:old}});}
    catch(e){if(e.status===409) remote=(await e.json()).conflicts.TagLookItemOverrides;}
    check(remote?.[0].Layout==='new' && stored.TagLookItemOverrides.length===2,'stale removal');
    await edit({Set:[],Remove:[a],Expected:{[a]:next}});
    check(JSON.stringify(stored.TagLookItemOverrides)===JSON.stringify([other]),'remove one look');
    const stats=await ferrofinStats('abc');
    check(stats.progress===20 && stats.size===333,'playback progress');
    const items=await ferrofinItems(user,Array.from({length:81},(_,i)=>String(i)));
    check(items.Items.length===81,'library chunks');
    user='def';
    let rejected=false;
    try{await ferrofinItems('abc',['0']);}catch(e){rejected=true;}
    check(rejected,'session switch');
}
