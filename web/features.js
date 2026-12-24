const theme = node(document.head,'style');
const episode='.card[data-type="Episode" i]:not(:has(.playedIndicator)):not(:hover)';
const cache=new Map();
let generation=0, fetching=false, playback, pausedByUs, hold, fast, overlay;
const settings=()=>owner===user() && profile?.settings || {};
function applyFeatures(s) {
  generation++;
  cache.clear();
  document.querySelectorAll('.fe-tags').forEach(el=>el.remove());
  restoreSpeed();
  playback=null;
  pausedByUs=null;
  overlay?.remove(); overlay=null;
  theme.textContent=[
    s.spoilerBlur?episode+' .cardImageContainer{filter:blur('+s.blurAmount+'px)}':'',
    s.blurTitles?episode+' .cardText{visibility:hidden}':'',
    s.hidePlayed?'.card:is([data-type="Movie" i],[data-type="Episode" i]):has(.playedIndicator){display:none!important}':'',
    s.tagsHideOnHover?'.card:hover .fe-tags{display:none}':'',
    '.fe-tags{position:absolute;z-index:2;pointer-events:none;max-width:92%;display:flex;flex-wrap:wrap;gap:3px;'+
      (s.tagPosition?.startsWith('Top')?'top:5%;':'bottom:6%;')+(s.tagPosition?.endsWith('right')?'right:4%':'left:4%')+'}',
    '.fe-tags span{color:white;background:#0b111ee8;font-size:12px;line-height:1.4;padding:1px 5px;border-radius:4px}',
    s.customSubtitles?'video::cue{font-size:'+s.subtitleSize+'%;color:'+s.subtitleColor+';background-color:'+
      (s.subtitleTransparent?'transparent':s.subtitleBackground)+';font-family:'+s.subtitleFont+';'+
      (s.subtitleOutline?'text-shadow:0 1px 3px black,1px 0 2px black;':'')+'}':''
  ].join('\n');
}
function tags(item,s) {
  const source=item.MediaSources?.[0] || {};
  const streams=source.MediaStreams || item.MediaStreams || [];
  const video=streams.find(x=>x.Type==='Video' && !x.IsExternal) || {};
  const audio=streams.find(x=>x.Type==='Audio' && x.IsDefault) || streams.find(x=>x.Type==='Audio') || {};
  const langs=type=>[...new Set(streams.filter(x=>x.Type===type && x.Language).map(x=>x.Language.toUpperCase()))].join('/');
  const width=video.Width || item.Width, rate=source.Bitrate || item.Bitrate;
  const progress=item.UserData?.PlayedPercentage;
  return [
    s.showResolutionTag && width && (width>=3800?'4K':width>=1900?'1080p':width>=1260?'720p':width+'px'),
    s.showDynamicRangeTag && (video.VideoRangeType || video.VideoRange),
    s.showVideoCodecTag && video.Codec?.toUpperCase(),
    s.showAudioInfoTag && audio.Codec && audio.Codec.toUpperCase()+(audio.Channels?' '+audio.Channels+'ch':''),
    s.showAudioLanguages && langs('Audio'),
    s.showSubtitleLanguages && langs('Subtitle') && 'CC '+langs('Subtitle'),
    s.showFileSizes && source.Size && (source.Size/1073741824).toFixed(1)+' GiB',
    s.showItemBitrate && rate && (rate/1000000).toFixed(1)+' Mbps',
    s.ratingTagsEnabled && item.CommunityRating && '★ '+item.CommunityRating,
    s.ratingTagsShowCritic && item.CriticRating && item.CriticRating+'%',
    s.ageRatingTagsEnabled && item.OfficialRating,
    s.genreTagsEnabled && item.Genres?.slice(0,2).join(' / '),
    s.showYear && item.ProductionYear, s.statusTagsEnabled && item.Status,
    s.showWatchProgress && progress>0 && Math.round(progress)+'% watched'
  ].filter(Boolean);
}
async function decorate(s) {
  if(fetching || !(s.showWatchProgress || Object.keys(groups['Media tags']).some(k=>k!=='tagsHideOnHover' && s[k]===true))) return;
  const epoch=generation;
  const cards=[...document.querySelectorAll('.card[data-id]')].filter(c=>{
    if(!/^(Movie|Series|Episode)$/i.test(c.dataset.type) || !/^[a-f0-9-]+$/i.test(c.dataset.id)) return false;
    const rect=c.getBoundingClientRect();
    return rect.width && rect.bottom>=0 && rect.top<innerHeight;
  });
  const ids=[...new Set(cards.map(c=>c.dataset.id).filter(id=>!cache.has(id)))].slice(0,30);
  if(ids.length) {
    fetching=true;
    try {
      const result=await ApiClient.ajax({type:'GET',dataType:'json',url:ApiClient.getUrl('Users/'+owner+'/Items',
        {Ids:ids.join(','),Fields:'MediaSources,MediaStreams,Genres,UserData',Limit:ids.length})});
      if(epoch!==generation || owner!==user()) return;
      const byId=new Map((result.Items||[]).map(i=>[i.Id.replaceAll('-','').toLowerCase(),i]));
      for(const id of ids) {
        const item=byId.get(id.replaceAll('-','').toLowerCase());
        cache.set(id,item?tags(item,s):[]);
      }
      while(cache.size>600) cache.delete(cache.keys().next().value);
    } catch { if(epoch===generation) ids.forEach(id=>cache.set(id,[])); }
    finally {fetching=false;}
  }
  for(const c of cards) {
    const id=c.dataset.id, old=c.querySelector('.fe-tags');
    if(old?.dataset.item===id) continue;
    old?.remove();
    const target=c.querySelector('.cardImageContainer, .cardScalable');
    if(!target || !cache.get(id)?.length) continue;
    const box=node(target,'div');
    box.className='fe-tags';box.dataset.item=id;
    for(const value of cache.get(id)) node(box,'span',value);
  }
}
async function pip(v) {
  try {
    if(document.pictureInPictureElement) await document.exitPictureInPicture();
    else await v.requestPictureInPicture();
  } catch {toast('Picture-in-picture needs browser support and a user gesture.');}
}
document.addEventListener('visibilitychange',()=>{
  const s=settings(), v=video();
  if(document.hidden) {
    if(!v || v.paused || document.pictureInPictureElement) return;
    if(s.autoPauseEnabled) { pausedByUs=v; v.pause(); }
    else if(s.autoPipEnabled) pip(v);
  } else {
    if(s.autoResumeEnabled && v && v===pausedByUs) v.play().catch(()=>{});
    pausedByUs=null;
  }
});
function restoreSpeed() {
  if(hold) clearTimeout(hold);
  hold=null;
  if(fast) {fast.v.playbackRate=fast.rate;fast=null;}
}
document.addEventListener('pointerdown',event=>{
  const v=video();
  if(!v || event.target!==v || v.paused || event.button!==0 || !settings().longPress2xEnabled) return;
  restoreSpeed();
  hold=setTimeout(()=>{fast={v,rate:v.playbackRate};v.playbackRate=2;},450);
});
for(const name of ['pointerup','pointercancel','blur']) window.addEventListener(name,restoreSpeed);
async function loadPlayback(state,s) {
  try {
    const item=await playing();
    if(!item || state!==playback) return;
    state.item=item;
    if(!Object.keys(groups['Auto skip']).some(k=>s[k])) return;
    const result=await ApiClient.ajax({type:'GET',dataType:'json',url:ApiClient.getUrl('MediaSegments/'+item.Id)});
    state.segments=result.Items || (Array.isArray(result)?result:[]);
  } catch { if(state===playback) toast('Some playback metadata is unavailable.'); }
}
function updateFeatures() {
  const s=settings(), v=video();
  decorate(s);
  if(!v || playback?.src!==v.currentSrc || playback?.v!==v) {
    overlay?.remove();overlay=null;
    playback=null;
    if(!v || !(s.pauseScreenEnabled || Object.keys(groups['Auto skip']).some(k=>s[k]))) return;
    playback={v,src:v.currentSrc,segments:[],used:new Set()};
    loadPlayback(playback,s);
  }
  if(!playback) return;
  const state=playback;
  if(v.paused && s.pauseScreenEnabled) {
    state.since ??= Date.now();
    if(!overlay && state.item && Date.now()-state.since>=1000*s.pauseScreenDelaySeconds) {
      const item=state.item;
      overlay=node(document.fullscreenElement || document.body,'div',item.Name+' · '+Math.floor(v.currentTime/60)+':'+
        String(Math.floor(v.currentTime%60)).padStart(2,'0')+(s.showRatingInPlayer && item.CommunityRating?' · ★ '+item.CommunityRating:''));
      overlay.style.cssText='position:fixed;top:15%;left:6%;padding:1em;background:#111c;color:white;font-size:1.4em;z-index:2147483600;pointer-events:none';
    }
  } else {
    overlay?.remove();overlay=null;state.since=null;
    if(v.paused || v.seeking || /[?&]StartTimeTicks=[1-9]/i.test(v.currentSrc)) return;
    for(const seg of state.segments) {
      const end=seg.EndTicks/1e7;
      if(!s['autoSkip'+seg.Type] || state.used.has(seg) || !(seg.StartTicks>=0 && v.currentTime>=seg.StartTicks/1e7 &&
         v.currentTime<end && end<=v.duration+1)) continue;
      state.used.add(seg);
      v.currentTime=Math.min(end,v.duration);
      break;
    }
  }
}
