async function leavingHomeChecks() {
    const JE = {pluginConfig:{LeavingSoonAvailable:true,LeavingSoonHomeRow:true}};
    let user = 'first', observe, resolve, count = 0;
    const listeners = {}, location = {hash:'#/home'};
    const element = () => ({
        children:[], style:{}, isConnected:true,
        append(...nodes) { for(const n of nodes){ this.children.push(n); n.parentNode = this; } },
        remove() { this.parentNode.children = this.parentNode.children.filter(n=>n!==this); this.parentNode = null; }
    });
    const home = element();
    const document = {
        createElement:element, querySelector:()=>home,
        addEventListener:(name,fn)=>listeners[name]=fn
    };
    const window = document;
    const MutationObserver = class {observe(){} disconnect(){} constructor(fn){observe=fn;}};
    const setTimeout=()=>1, clearTimeout=()=>{};
    const ApiClient = {
        getCurrentUserId:()=>user, getImageUrl:()=>'/poster',
        getUrl:(url,q)=>{check(url.includes('/web/leaving-soon/items')&&q.limit===20&&q.userId===user,'home query');return url;},
        ajax:()=>{count++;return new Promise(done=>resolve=done);}
    };
    /* HOME */
    const start = JE.ferrofinLeavingHome.start;
    const items = [{Id:'a',Name:'<Film>',ImageTags:{Primary:'test'},DeleteAt:1800000000000}];
    const deliver = async Items=>{resolve({Items});for(let i=0;i<5;i++)await Promise.resolve();};
    start();
    user='second';
    listeners['je:user-changed']();
    await deliver(items);
    check(!home.children.length,'stale home response');
    start();
    listeners.viewshow();
    observe();
    await deliver(items);
    observe();
    check(home.children.length===1&&count===2,'duplicate row or fetch');
    const card = home.children[0].children[1].children[0];
    check(card.href==='#/details?id=a' && card.children[1].textContent==='<Film>' && card.children[2].dateTime,'home card');
    listeners['je:user-changed']();
    check(!home.children.length,'signed-out row');
    start();
    await deliver([]);
    check(!home.children.length,'empty row');
    location.hash='#/details?id=a';
    start();
    location.hash='#/home';
    JE.pluginConfig.LeavingSoonHomeRow=false;
    start();
    check(count===3,'disabled row');
}
