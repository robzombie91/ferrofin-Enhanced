async function testButton(){
  const indicator={style:{},classList:{add(){},remove(){}}};
  const button={parentElement:{querySelector:()=>indicator}};
  const document={querySelector:()=>({value:'  unsaved-test-key  '}),querySelectorAll:()=>[button]};
  const event={target:{closest:()=>button}};
  let request,alert;
  const jeTestAlert=message=>alert=message;
  const ApiClient={getUrl:path=>path,ajax:async options=>{request=options;return {ok:true}}};
  /* HANDLER */
  await testTmdbConnection(event);
  if(alert.title!=='Success'||button.disabled||request.type!=='POST'||!request.url.endsWith('/web/tmdb/validate')||
     request.contentType!=='application/json'||JSON.parse(request.data).apiKey!=='unsaved-test-key')throw Error('TMDB button payload');
  ApiClient.ajax=async()=>{throw {status:401}};
  await testTmdbConnection(event);
  if(!alert.message.includes('invalid')||button.disabled)throw Error('TMDB error feedback');
}
