// One row per active home view. Discard requests from earlier views and logins.
JE.ferrofinLeavingHome = (() => {
    let generation = 0, row, observer, timer, pending;
    function reset() {
        generation++;
        observer?.disconnect();
        clearTimeout(timer);
        row?.remove();
        row = null;
    }
    function render(items) {
        const section = document.createElement('section');
        section.id = 'fe-leaving-soon';
        section.className = 'verticalSection';
        const title = document.createElement('h2');
        title.className = 'sectionTitle padded-left';
        title.textContent = JE.t?.('leavingsoon_title') || 'Leaving soon';
        const strip = document.createElement('div');
        strip.className = 'padded-left padded-right';
        strip.style.cssText = 'display:flex;gap:1em;overflow-x:auto;padding-block:.4em 1em;scroll-snap-type:x proximity';
        section.append(title, strip);
        for (const item of items) {
            const link = document.createElement('a');
            link.href = '#/details?id=' + encodeURIComponent(item.Id);
            link.style.cssText = 'flex:0 0 clamp(8rem,13vw,14rem);min-width:0;color:inherit;text-decoration:none;scroll-snap-align:start';
            const poster = document.createElement('img');
            poster.loading = 'lazy';
            poster.alt = '';
            poster.style.cssText = 'display:block;width:100%;aspect-ratio:2/3;object-fit:cover;border-radius:.4em;background:#8882';
            if (item.ImageTags?.Primary) poster.src = ApiClient.getImageUrl(item.Id, {
                type:'Primary', tag:item.ImageTags.Primary, maxWidth:420
            });
            const label = document.createElement('div');
            label.style.cssText = 'overflow:hidden;white-space:nowrap;text-overflow:ellipsis;margin-top:.4em';
            label.textContent = item.Name;
            link.append(poster, label);
            if (item.DeleteAt) {
                const date = document.createElement('time');
                date.dateTime = new Date(item.DeleteAt).toISOString();
                date.textContent = new Date(item.DeleteAt).toLocaleDateString();
                link.append(date);
            }
            strip.append(link);
        }
        return section;
    }
    function start() {
        reset();
        if (!JE.pluginConfig?.LeavingSoonHomeRow || !JE.pluginConfig.LeavingSoonAvailable ||
            location.hash && !/^#\/?home(?:\.html)?(?:[/?#]|$)/i.test(location.hash)) return;
        const userId = ApiClient.getCurrentUserId();
        if (!userId) return;
        const token = generation;
        const current = () => generation === token && userId === ApiClient.getCurrentUserId();
        let result, waiting;
        function sync() {
            if (!current()) return;
            const home = document.querySelector(':is(#indexPage,#homePage):not(.hide) .homeSectionsContainer');
            if (!home || waiting === home || row?.parentNode === home) return;
            waiting = home;
            if (!result && pending?.userId === userId) result = pending.promise;
            if (!result) {
                result = ApiClient.ajax({type:'GET', dataType:'json',
                    url:ApiClient.getUrl('/JellyfinEnhanced/leaving-soon/items',{userId,limit:20})})
                    .then(data => data.Items || []).catch(() => []);
                pending = {userId, promise:result};
                result.then(() => { if (pending?.promise === result) pending = null; });
            }
            result.then(items => {
                waiting = null;
                if (!current() || !home.isConnected || !items.length || row?.parentNode === home) return;
                row ||= render(items);
                home.append(row);
            });
        }
        // The host builds and sometimes replaces the sections after viewshow.
        observer = new MutationObserver(sync);
        observer.observe(document.body, {childList:true,subtree:true});
        timer = setTimeout(() => { if (current()) observer.disconnect(); }, 10000);
        sync();
    }
    document.addEventListener('je:user-changed', () => { pending = null; reset(); });
    document.addEventListener('viewshow', start);
    window.addEventListener('hashchange', start);
    return {start};
})();
