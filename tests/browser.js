const window = globalThis;
window.addEventListener = () => {};
let visibility, tick, keydown, current = 'user', calls = [], speed = 0;
const setInterval = callback => { tick = callback; };
const setTimeout = () => {};
const player = {currentSrc:'https://media/Videos/abcd/master.m3u8', currentTime:13};
const elements = [];
function element() {
  const el = {style:{},setAttribute(){},children:[], append(...args){this.children.push(...args)}, remove(){this.removed=true},
    replaceChildren(){this.children=[]},classList:{toggle(){},remove(){},add(){}},
    close(){this.open=false},showModal(){this.open=true}};
  elements.push(el);
  return el;
}
const header = element();
const document = {
  body:element(),head:element(),createElement:element,
  querySelectorAll:s=>s==="video"?[player]:[],
  querySelector:s=>s.startsWith('.header')?header:elements.find(e=>'#'+e.id===s && !e.removed),
  getElementById:id=>document.querySelector('#'+id),
  addEventListener:(name,fn)=>{if(name==="keydown") keydown=fn; if(name==="visibilitychange") visibility=fn}
};
window.ApiClient = {
  getCurrentUserId:()=>current,getUrl:p=>p,
  getItem:async()=>({Id:"abcd",Name:"Movie"}),
  ajax:async options=>{
    if(options.url.includes('MediaSegments/')) return {Items:[{Type:'Intro',StartTicks:100000000,EndTicks:200000000}]};
    calls.push(options);
    return {settings:{shortcuts:true, autoPauseEnabled:true, autoResumeEnabled:true, autoSkipIntro:true},bookmarks:{}};
  }
};
let count=0;function check(x){count++;if(!x) throw Error('check failed '+count+' time '+player.currentTime);}
async function test() {
  tick();
  await Promise.resolve();
  tick();
  check(calls.length===1 && calls[0].type==='GET' && calls[0].url.endsWith('/web/profile'));
  document.querySelector('#fe-open').onclick();
  const panel=document.querySelector('#fe-panel');
  check(panel.open);
  panel.children.find(e=>e.textContent==='Save settings').onclick();
  await Promise.resolve();
  check(calls[1].type==='POST' && JSON.parse(calls[1].data).settings.shortcuts);
  panel.close();
  keydown({key:'j',target:{},preventDefault(){},stopImmediatePropagation(){}});
  check(player.currentTime===3);
  player.pause=()=>player.paused=true;
  player.play=async()=>{player.paused=false;};
  document.hidden=true;visibility();check(player.paused);
  document.hidden=false;visibility();check(!player.paused);
  tick(); for(let i=0;i<6;i++) await Promise.resolve();
  player.duration=90;player.currentTime=12;tick();check(player.currentTime===20);
  player.currentTime=12;tick();check(player.currentTime===12);
  current=null;
  tick();
  check(!document.querySelector('#fe-open') && !panel.children.length);
}
