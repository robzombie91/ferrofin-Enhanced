const groups = __SCHEMA__;
const rules = Object.assign({}, ...Object.values(groups));
const hints = {
  'Display':'Hover to reveal blurred images and hidden titles. Played status uses the web card indicator.',
  'Media tags':'Uses available metadata on visible movie, series and episode cards. Missing values are omitted.',
  'Auto skip':'Requires matching media segments on the server. Each segment is skipped once per video.',
  'Subtitles':'Applies to browser text tracks. Burned-in and custom rendered subtitles are unaffected.',
  'Keyboard':'Use a different letter or digit for each action. Leave a key empty to disable it.',
  'Service links':'Links appear in Enhanced. Enter HTTP or HTTPS addresses only, without credentials, tokens or query strings. These shortcuts do not synchronize data.'
};
function node(parent, tag, text) {
  const el = document.createElement(tag);
  if (text !== undefined) el.textContent = text;
  parent.append(el);
  return el;
}
function preferences(root, values) {
  const controls = {}, sections = [];
  const search = node(root,'input');
  search.type = 'search';
  search.placeholder = 'Find a setting…';
  search.setAttribute('aria-label','Find a setting');
  search.style.cssText='width:100%;padding:.7em;margin:.5em 0';
  for (const [title,fields] of Object.entries(groups)) {
    const section=node(root,'details');
    section.style.cssText='padding:.8em 0;border-bottom:1px solid #8886';
    section.open = title==='Display';
    node(section,'summary',title).style.cssText='font-weight:600;cursor:pointer';
    if (hints[title]) node(section,'p',hints[title]).style.cssText='font-size:.9em;opacity:.8';
    const rows=[];
    for (const [key,[label,initial,kind,max]] of Object.entries(fields)) {
      const row = node(section,'label');
      row.style.cssText='display:flex;align-items:center;justify-content:space-between;gap:.8em;margin:.9em 0;flex-wrap:wrap';
      node(row,'span',label);
      const input = node(row,Array.isArray(kind)?'select':'input');
      controls[key]=input;
      input.name=key;
      input.style.cssText='max-width:100%;min-height:1.5em;accent-color:#00a4dc';
      if (Array.isArray(kind)) {
        for (const choice of kind) node(input,'option',choice).value=choice;
      } else if (typeof initial==='boolean') input.type='checkbox';
      else if (typeof initial==='number') {
        input.type='number'; input.min=kind; input.max=max;
      } else {
        input.type=['color','url'].includes(kind)?kind:'text';
        input.maxLength=kind==='key'?1:kind==='id'?64:256;
        if (kind==='key') input.size=3;
      }
      rows.push([row,(title+' '+label).toLowerCase()]);
    }
    sections.push([section,rows]);
  }
  search.oninput=()=>{
    const term=search.value.trim().toLowerCase();
    for (const [section,rows] of sections) {
      for (const [row,label] of rows) row.hidden=!label.includes(term);
      section.hidden=rows.every(([row])=>row.hidden);
      section.open=term?!section.hidden:section===sections[0][0];
      for (const [row] of rows) row.style.display=row.hidden?'none':'flex';
    }
  };
  function fill(data) {
    for (const [name,input] of Object.entries(controls)) {
      const value=data[name] ?? rules[name][1];
      if(input.type==='checkbox') input.checked=value;
      else input.value=String(value);
    }
  }
  fill(values);
  return {fill, read() {
    const data={}, keys=new Set();
    for (const [name,input] of Object.entries(controls)) {
      const [label,,kind,max]=rules[name];
      let value=input.type==='checkbox'?input.checked:input.value.trim();
      if(input.type==='number') {
        if(!value || !Number.isInteger(+value) || +value<kind || +value>max)
          throw Error(label+' must be a whole number from '+kind+' to '+max+'.');
        value=+value;
      }
      if(kind==='key' && value) {
        value=value.toLowerCase();
        if(!/^[a-z0-9]$/.test(value) || keys.has(value)) throw Error('Choose distinct letters or digits for shortcuts.');
        keys.add(value);
      }
      if(kind==='id' && value && !/^[a-f0-9-]{1,64}$/i.test(value)) throw Error('Enter the collection ID without the URL.');
      if(kind==='url' && value && (!/^https?:\/\/[^/?#@\s\\]+(?:\/[^?#@\s\\]*)?$/.test(value) || value.length>256))
        throw Error('Check the '+label+' address. Remove credentials and query strings.');
      data[name]=value;
    }
    if(data.randomButtonEnabled && !data.randomIncludeMovies && !data.randomIncludeShows)
      throw Error('Select movies or series for the random picker.');
    if(data.autoPipEnabled && data.autoPauseEnabled) throw Error('Choose either automatic pause or picture-in-picture.');
    return data;
  }};
}
