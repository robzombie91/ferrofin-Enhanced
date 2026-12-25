{
    const window = { JellyfinEnhanced: {currentSettings:{episodePreviewEnabled:false,franchisePreviewEnabled:false}} };
    let button, dialog, sent, ambiguous = true;
    const events = {};
    let changed, toolbar = false, retry, attempts = 0;
    const setInterval = () => {};
    const setTimeout = (fn, delay) => (retry = {fn, delay});
    const clearTimeout = () => {};
    class MutationObserver {
        constructor(fn) { changed = fn; }
        observe() {}
        disconnect() {}
    }
    const next = 'b'.repeat(32);
    const id = 'a'.repeat(32);
    const video = { src: '/Videos/' + id + '/stream', isConnected: true };
    const anchor = { isConnected: true, before(node) { button = node; node.isConnected = true; } };
    const document = {
        addEventListener(name, fn) { events[name] = fn; },
        querySelector: q => q === 'video' ? video : q.includes('Settings') && !toolbar ? null : anchor,
        body: { append(node) { dialog = node; } },
        createElement: tag => ({
            querySelectorAll() { return []; },
            tag, prepend(node) { this.children.unshift(node); },
            after(...nodes) { this.following = nodes; },
            remove() {}, children: [], setAttribute(k,v) { this[k] = v; },
            append(...nodes) {
                this.children.push(...nodes);
                for (const node of nodes) if (node.selected) this.value = node.value;
            },
            replaceChildren() { this.children = []; },
            get childElementCount() { return this.children.length; },
            querySelector(q) { if (q === 'strong') return this.children.find(c => c.tag === q); return this.children.find(c => c['aria-current']); },
            scrollIntoView() {}, showModal() { this.open = true; }, close() { this.open = false; }
        })
    };
    const session = { Id:'local', DeviceId:'device', UserId:'user', NowPlayingItem:{Id:id} };
    const ApiClient = window.ApiClient = {
        getCurrentUserId: () => 'user', deviceId: () => 'device',
        getItem: async (_, item) => {
            if (++attempts === 1) throw Error('Not ready');
            return { Type:'Episode', SeriesId:'series', SeasonId:item === next ? 'two' : 'one' };
        },
        getUrl: (path, args) => ({ path, args }),
        ajax: async ({ url, type }) => {
            if (type === 'POST') sent = url;
            if (url.path === '/Sessions') return ambiguous ? [session, session] : [session];
            if (url.path.endsWith('/Seasons')) return { Items:[{Id:'one'}, {Id:'two'}] };
            return { Items: url.args.SeasonId === 'one' ? [{Id:id}] :
                [{Id:next, UserData:{PlaybackPositionTicks:123}}] };
        }
    };
    // PLAYER
    async function previewTest() {
        window.JellyfinEnhanced.currentSettings = {episodePreviewEnabled:false,franchisePreviewEnabled:false};
        await events.loadstart();
        if (button) throw Error("Disabled preview visible");
        window.JellyfinEnhanced.currentSettings.episodePreviewEnabled = true;
        await events.loadstart();
        if (!retry || retry.delay > 200) throw Error('Slow startup retry');
        await events.loadedmetadata();
        if (button || attempts !== 2) throw Error('Metadata should precede toolbar');
        toolbar = true;
        changed();
        if (!button) throw Error('Missing button on toolbar insertion');
        button.isConnected = false;
        changed();
        if (!button.isConnected || attempts !== 2) throw Error('Toolbar rebuild failed');
        button.onclick({stopPropagation() {}});
        for (let i=0; i<8; i++) await Promise.resolve();
        const [,header,,list] = dialog.children;
        if (!list.querySelector()) throw Error('Current episode missing');
        const select = header.children[1];
        select.value = 'two';
        await select.onchange();
        await list.children[0].onclick();
        if (sent || !dialog.open) throw Error('Ambiguous playback');
        ambiguous = false;
        await list.children[0].onclick();
        if (dialog.open || sent.path !== '/Sessions/local/Playing' ||
            sent.args.itemIds !== next || sent.args.startPositionTicks !== 123) throw Error('Resume failed '+JSON.stringify(sent)+' '+dialog.children[2].textContent);

        // A late stop for the previous stream can clear or lag NowPlayingItem.
        for (const [current, target, reported] of [[next, id, null], [id, next, {Id:next}]]) {
            sent = null;
            session.NowPlayingItem = reported;
            video.src = '/Videos/' + current + '/stream';
            await events.loadstart();
            button.onclick({stopPropagation() {}});
            for (let i=0; i<8; i++) await Promise.resolve();
            const [,newHeader,,rows] = dialog.children;
            if (!rows.querySelector()) throw Error('New episode not highlighted');
            const picker = newHeader.children[1];
            picker.value = target === id ? 'one' : 'two';
            await picker.onchange();
            session.UserId = 'other';
            await rows.children[0].onclick();
            if (sent || !dialog.open) throw Error('Wrong viewer');
            session.UserId = 'user';
            await rows.children[0].onclick();
            if (sent?.args.itemIds !== target || dialog.open) throw Error('Repeated switch failed');
        }
        const flush = async () => { for (let i=0; i<20; i++) await Promise.resolve(); };
        const settings = window.JellyfinEnhanced.currentSettings;
        settings.franchisePreviewEnabled = true;
        const ajax = ApiClient.ajax;
        let missing = false, lastPage;
        const movie = {Id:next, Type:'Movie', Name:'Film', UserData:{PlaybackPositionTicks:987}};
        const entry = {Index:51, Item:movie};
        ApiClient.ajax = async args => {
            const {path, args:query} = args.url;
            if (!path.startsWith('Plugins/d89ae449-6231-413b-b41c-3b68a8d851ca/web/')) return ajax(args);
            if (missing) throw Error('Organizer disabled');
            if (path.endsWith('/LibraryEntries')) return {Franchises:[
                {FranchiseId:'other', Members:['unrelated']},
                {FranchiseId:'first', Name:'Saga', Members:['series', next]},
                {FranchiseId:'second', Name:'Crossover', Members:['series']}
            ]};
            if (path.endsWith('/Views')) return [{Id:'v1', Name:'One'}, {Id:'v2', Name:'Two'}];
            if (path.includes('/Preferences/')) return JSON.stringify({ViewId:'v2', Mode:'manual'});
            if (path.endsWith('/Outline')) return {Revision:'r1', Entries:[{ItemId:id,Index:50}]};
            if (path.endsWith('/Next')) return JSON.stringify(entry);
            if (path.endsWith('/Timeline')) {
                lastPage = args.url;
                return {TotalRecordCount:52, Items:[{Index:50,Item:{Id:id,Name:'Special'}}, entry]};
            }
            return {};
        };
        await events.loadstart();
        await flush();
        button.onclick({stopPropagation() {}});
        await flush();
        const [,head,,items] = dialog.children;
        const picker = head.children[0];
        if (picker.children.length !== 3 || picker.value !== '') throw Error('Wrong franchise membership');
        picker.value = 'second';
        await picker.onchange();
        if (!lastPage.path.endsWith('second/Views/v2/Timeline') || lastPage.args.order !== 'manual' ||
            lastPage.args.startIndex !== 50 || lastPage.args.ifRevision !== 'r1' || !items.querySelector())
            throw Error('Saved view or current page missing');
        const [controls, shortcut] = head.following;
        const [view, mode] = controls.children;
        view.value = 'v1';
        mode.value = 'chronological';
        await mode.onchange();
        if (!lastPage.path.endsWith('second/Views/v1/Timeline') || lastPage.args.order !== mode.value)
            throw Error('Order change failed');
        picker.value = '';
        await picker.onchange();
        if (!controls.hidden || items.childElementCount !== 1) throw Error('Season restore failed');
        picker.value = 'first';
        await picker.onchange();
        sent = null;
        await shortcut.children[0].onclick();
        if (sent?.args.itemIds !== next || sent.args.startPositionTicks !== 987) throw Error('Next Up resume failed');
        settings.episodePreviewEnabled = false;
        video.src = '/Videos/' + next + '/stream';
        const getItem = ApiClient.getItem;
        ApiClient.getItem = async () => movie;
        await events.loadstart();
        await flush();
        if (button.title !== 'Franchise') throw Error('Missing movie button');
        button.onclick({stopPropagation() {}});
        await flush();
        if (!dialog.children[3].querySelector()) throw Error('Movie not highlighted');
        dialog.close();
        missing = true;
        settings.episodePreviewEnabled = true;
        ApiClient.getItem = getItem;
        video.src = '/Videos/' + id + '/stream';
        await events.loadstart();
        await flush();
        if (button.title !== 'Episodes') throw Error('Optional organizer blocked episodes');
    }
    previewTest().catch(e => globalThis.failure = String(e));
}
