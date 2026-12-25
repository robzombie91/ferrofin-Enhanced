{
    const window = { JellyfinEnhanced: {currentSettings:{episodePreviewEnabled:false}} };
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
        createElement: () => ({
            remove() {}, children: [], setAttribute(k,v) { this[k] = v; },
            append(...nodes) {
                this.children.push(...nodes);
                for (const node of nodes) if (node.selected) this.value = node.value;
            },
            replaceChildren() { this.children = []; },
            get childElementCount() { return this.children.length; },
            querySelector() { return this.children.find(c => c['aria-current']); },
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
        window.JellyfinEnhanced.currentSettings = {episodePreviewEnabled:false};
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
    }
    previewTest().catch(e => globalThis.failure = String(e));
}
