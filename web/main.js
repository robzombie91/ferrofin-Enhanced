(() => {
  'use strict';
  if (window.ferrofinEnhancedLoaded) return;
  window.ferrofinEnhancedLoaded = true;
  const endpoint = 'Plugins/__GUID__/web/profile';
  const tray = () => document.querySelector('.headerRight, .headerRightButtons');
  const video = () => [...document.querySelectorAll('video')].find(v => v.currentSrc && !v.ended);
  const user = () => window.ApiClient?.getCurrentUserId?.();
  /* SETTINGS */
  let owner, profile, busy = false, retry = 0;
  const panel = document.createElement('dialog');
  panel.id = 'fe-panel';
  const style = document.createElement('style');
  style.textContent = `
    #fe-panel {background:#181d23;color:white;border:1px solid #677582;border-radius:14px;
      max-width:min(90vw,32rem);max-height:80vh;overflow:auto;padding:1.4rem}
    #fe-panel::backdrop {background:#0009}
    #fe-panel label {display:block;margin:.8rem 0}
    #fe-panel button {padding:.6em;border:0;margin:.25rem;background:#304456;color:white;
      border-radius:.5em;cursor:pointer;overflow-wrap:anywhere}
    #fe-panel button:hover {background:#165f89}
    #randomItemButton svg {width:1.4em;height:1.4em}
    #fe-note {position:fixed;bottom:12%;left:50%;transform:translateX(-50%);padding:1em;
      background:#11232f;color:white;border-radius:10px;z-index:2147483647}
  `;
  document.head.append(style);
  document.body.append(panel);
  function toast(message) {
    const note = document.createElement('div');
    note.id = 'fe-note';
    note.textContent = message;
    (panel.open ? panel : document.body).append(note);
    setTimeout(() => note.remove(), 3000);
  }
  const messages = {
    random_button_tooltip:'Pick something to watch', header_random_item:'Random item',
    toast_random_item_loaded:'Random pick', toast_generic_error:'Could not open item',
    toast_random_source_empty:'No matches here. Picking from the library.'
  };
  const enhanced = {helpers:{getHeaderButtonTray:tray}, t:k=>messages[k] || k,
    icon:()=>'', IconName:{ERROR:''}, escapeHtml:s=>s, toast};
  /* RANDOM */
  /* FEATURES */

  function button(parent, title, action) {
    const b = document.createElement('button');
    b.textContent = title;
    b.type = 'button';
    b.onclick = action;
    parent.append(b);
    return b;
  }
  async function sync(change) {
    if (!owner || owner !== user() || busy) return;
    busy = true;
    const expected = owner;
    try {
      const data = await ApiClient.ajax({type:change?'POST':'GET', url:ApiClient.getUrl(endpoint),
        dataType:'json', ...(change ? {contentType:'application/json', data:JSON.stringify(change)} : {})});
      if (expected !== user() || expected !== owner) return;
      if (!data?.settings || !data.bookmarks) throw Error();
      profile = data;
      enhanced.currentSettings = data.settings;
      applyFeatures(data.settings);
      if (panel.open) render();
      if (change) toast('Saved');
    } catch {
      retry = Date.now() + 30000;
      toast('Enhanced could not load or save. Check your session and plugin settings.');
    } finally { busy = false; }
  }
  window.addEventListener('fe-settings-saved', () => {
    sync();
  });
  async function playing() {
    const v = video();
    if (!v) return null;
    const match = v.currentSrc.match(/\/Videos\/([a-f0-9-]+)\//i);
    if (match) return ApiClient.getItem(user(), match[1]);
    const sessions = await ApiClient.ajax({type:'GET', dataType:'json',
      url:ApiClient.getUrl('Sessions', {DeviceId:ApiClient.deviceId()})});
    return sessions.find(s=>s.DeviceId === ApiClient.deviceId() && s.UserId === user())?.NowPlayingItem;
  }
  async function save() {
    const v = video(), timestamp = v?.currentTime, expected = user();
    try {
      const item = await playing();
      if (!item?.Id || v !== video() || expected !== user()) throw Error();
      const label = prompt('Bookmark label', item.Name);
      if (label === null) return;
      const id = Array.from(crypto.getRandomValues(new Uint8Array(16)), n=>n.toString(16).padStart(2,'0')).join('');
      await sync({action:'save', id, bookmark:{itemId:item.Id,name:item.Name,timestamp,label}});
    } catch { toast('Start a video to add a bookmark.'); }
  }
  async function jump(mark) {
    try {
      if ((await playing())?.Id === mark.itemId && video()) {
        video().currentTime = mark.timestamp;
      } else {
        location.hash = '#!/details?id=' + encodeURIComponent(mark.itemId) + '&serverId=' + encodeURIComponent(ApiClient.serverId());
        toast('Start playback and select the bookmark again to seek.');
      }
      panel.close();
    } catch { toast('Could not find this video.'); }
  }
  function render() {
    panel.replaceChildren();
    button(panel,'Close',()=>panel.close());
    button(panel,'Bookmark current position',save);
    const title = document.createElement('h2');
    title.textContent = 'Ferrofin Enhanced';
    panel.append(title);
    const s=profile.settings;
    if(s.pipButtonEnabled) button(panel,'Picture-in-picture',()=>{if(video()) pip(video());});
    if(s.jumpBackButtonEnabled) button(panel,'Back '+s.seekSeconds+'s',()=>{
      const v=video(); if(v) v.currentTime=Math.max(0,v.currentTime-s.seekSeconds);
    });
    for(const [name,[label]] of Object.entries(groups['Service links'])) {
      if(!s[name] || !/^https?:\/\//.test(s[name])) continue;
      const link=node(panel,'a',label);
      link.href=s[name];link.target='_blank';link.rel='noopener noreferrer';
      link.style.cssText='display:inline-block;color:#86dcff;margin:.7em';
    }
    const prefs=preferences(panel,s);
    button(panel,'Save settings',()=>{
      try {sync({action:'settings',settings:prefs.read()});}
      catch(error) {toast(error.message);}
    });
    const heading = document.createElement('h3');
    heading.textContent = 'Bookmarks (' + Object.keys(profile.bookmarks).length + ')';
    panel.append(heading);
    for (const [id,m] of Object.entries(profile.bookmarks)) {
      const row = document.createElement('div');
      button(row,m.name+' · '+Math.floor(m.timestamp/60)+':'+String(Math.floor(m.timestamp%60)).padStart(2,'0')+' '+m.label,()=>jump(m));
      button(row,'Delete',()=>{if(confirm('Delete this bookmark?')) sync({action:'delete',id});});
      panel.append(row);
    }
  }
  function open() {
    if (!profile || owner !== user()) return;
    render();
    if (!panel.isConnected) document.body.append(panel);
    if (!panel.open) panel.showModal();
  }
  document.addEventListener('keydown',event=>{
    if (panel.open || event.repeat || event.ctrlKey || event.altKey || event.metaKey ||
        event.target.closest?.('input,textarea,select,[contenteditable]') ||
        !profile?.settings.shortcuts || owner !== user()) return;
    const v=video(), key=event.key.toLowerCase(), s=profile.settings;
    const action=['panelKey','bookmarkKey','backKey','forwardKey','pipKey','pauseKey']
      .find(name=>(s[name]??rules[name][1]).toLowerCase()===key);
    if (!v || !action) return;
    event.preventDefault();
    event.stopImmediatePropagation();
    if (action==='panelKey') open();
    else if (action==='bookmarkKey') save();
    else if (action==='pipKey') pip(v);
    else if (action==='pauseKey') v.paused?v.play().catch(()=>{}):v.pause();
    else v.currentTime=Math.max(0,v.currentTime+(action==='backKey'?-1:1)*(s.seekSeconds||10));
  },true);
  setInterval(()=>{
    const current = user();
    if (owner !== current) {
      owner = current;
      profile = null;
      retry = 0;
      panel.close();
      panel.replaceChildren();
      applyFeatures({});
      document.querySelector('#fe-open')?.remove();
      document.querySelector('#randomItemButtonContainer')?.remove();
    }
    if (!current) return;
    if (!profile) { if (Date.now() >= retry) sync(); return; }
    updateFeatures();
    if (!tray()) return;
    if (!document.querySelector('#fe-open')) {
      const b = button(tray(),'Enhanced',open);
      b.id = 'fe-open';
      b.className = 'headerButton paper-icon-button-light';
    }
    enhanced.addRandomButton();
  },1000);
})();
