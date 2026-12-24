const window=globalThis, all=[];
function create() {
  const el={style:{},append(){},setAttribute(){},addEventListener(){}};
  all.push(el);return el;
}
const scope={value:'me'}, fields=create(), status={}, save={}, reset={};
const form={querySelector:k=>({'fieldset':fields,'[role="status"]':status,'[type="submit"]':save,'[type="button"]':reset})[k]};
const page={querySelector:k=>k==='form'?form:scope,addEventListener(){}};
const document={getElementById:()=>page,createElement:create};
let posted, updated, events=0;
window.dispatchEvent=()=>events++;
function Event(){}
const ApiClient={
  getCurrentUserId:()=>'abc',getUrl:p=>p,
  ajax:async o=>{
    if(o.data) posted=JSON.parse(o.data);
    return {settings:posted?.settings||{seekSeconds:17,shortcuts:true}};
  },
  getPluginConfiguration:async()=>({Defaults:{seekSeconds:22},Other:34}),
  updatePluginConfiguration:async(id,config)=>{updated=config;}
};
const input=name=>all.find(e=>e.name===name);
const submit=()=>form.onsubmit({preventDefault(){}});
function check(value){if(!value) throw Error('dashboard assertion failed: '+status.textContent);}
async function test() {
  await Promise.resolve();
  check(input('seekSeconds').value==='17' && input('shortcuts').checked);
  input('randomButtonEnabled').checked=true;
  submit();
  check(!posted && status.textContent.includes('movies'));
  input('randomIncludeMovies').checked=true;
  submit();await Promise.resolve();
  check(events===1 && posted.settings.randomIncludeMovies && posted.settings.seekSeconds===17);
  scope.value='defaults';scope.onchange();await Promise.resolve();
  check(input('seekSeconds').value==='22');
  reset.onclick();submit();await Promise.resolve();await Promise.resolve();
  check(events===2 && updated.Defaults.seekSeconds===10 && updated.Other===34);
}
