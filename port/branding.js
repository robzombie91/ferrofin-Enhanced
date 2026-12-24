// Ferrofin cannot replace files in the server web root. Apply uploaded artwork
// to the current web document only, leaving unconfigured slots alone.
(async function(){
    const base=new URL('.',document.currentScript.src);
    try {
        const res=await fetch(new URL('BrandingStatus',base));
        if(!res.ok) return;
        const enabled=await res.json();
        const url=name=>new URL('BrandingImage?fileName='+encodeURIComponent(name),base).href;
        const style=document.createElement('style');
        for(const [name,selector] of [['banner-light.png','.pageTitleWithLogo,.emby-logo'],['banner-dark.png','.skinHeader-withBackground.headroom--top .pageTitleWithLogo:where(.lightTheme *)'],['icon-transparent.png','.splashLogo']]){
            if(enabled[name]) style.textContent+=selector+'{background-image:url("'+url(name)+'")!important}';
        }
        if(style.textContent) document.head.append(style);
        for(const [name,rel] of [['favicon.ico','icon'],['apple-touch-icon.png','apple-touch-icon']]){
            if(!enabled[name]) continue;
            const link=document.createElement('link');
            link.rel=rel;link.href=url(name);document.head.append(link);
        }
    }catch(e){console.warn('Enhanced branding unavailable',e);}
})();
