// Loaded alongside the shared now-playing resolver.
(function (JE) {
    const resolver = JE.internals.nowPlaying;
    const norm = resolver.normalizeId;
    const organizer = JE.internals.franchisePreview;
    const episodesEnabled = () => JE.currentSettings?.episodePreviewEnabled !== false;
    const franchisesEnabled = () => JE.currentSettings?.franchisePreviewEnabled !== false;
    let active;

    function element(tag, text) {
        const node = document.createElement(tag);
        if (text != null) node.textContent = text;
        return node;
    }

    async function play(state, episode, valid) {
        const device = ApiClient.deviceId();
        if (!device) throw Error('Missing device');
        const sessions = await ApiClient.ajax({
            type: 'GET', dataType: 'json',
            url: ApiClient.getUrl('/Sessions', { ControllableByUserId: state.user })
        });
        // A late stop from the previous stream can clear NowPlayingItem after
        // PlayNow. Identify the session by viewer and device across switches.
        const matches = sessions.filter(s => s.DeviceId === device &&
            norm(s.UserId) === norm(state.user));
        if (matches.length !== 1 || !matches[0].Id) throw Error('Ambiguous session');
        if (!valid()) return;
        await ApiClient.ajax({
            type: 'POST',
            url: ApiClient.getUrl('/Sessions/' + encodeURIComponent(matches[0].Id) + '/Playing', {
                playCommand: 'PlayNow', itemIds: episode.Id,
                startPositionTicks: episode.UserData?.Played ? 0 : episode.UserData?.PlaybackPositionTicks || 0
            })
        });
    }

    function browse(state, item) {
        const dialog = state.dialog = element('dialog');
        dialog.className = 'jeEpisodes';
        dialog.setAttribute('aria-label', state.button.title);
        const style = element('style', `
            .jeEpisodes {background:#15171bf7;color:white;border:0;border-radius:1em;
                width:min(38em,90vw);padding:1em;box-sizing:border-box}
            .jeEpisodes::backdrop {background:#0005}
            .jeEpisodes [hidden] {display:none!important}
            .jeEpisodes .jeOrderControls {display:flex;align-items:center;justify-content:space-between;gap:.5em;margin:.5em 0}
            .jeEpisodes header select:first-child {flex:1;min-width:0;max-width:100%}
            .jeEpisodes .jeNextEntry button {width:100%;text-align:left;background:#16445b;margin-bottom:.5em}
            .jeEpisodes .jeNextEntry img,.jeEpisodes .jeNextEntry small {display:none}
            .jeEpisodes header {display:flex;align-items:center;gap:.6em;margin-bottom:.7em}
            .jeEpisodes strong {flex:1;overflow:hidden;text-overflow:ellipsis;white-space:nowrap}
            .jeEpisodes button,.jeEpisodes select {font:inherit;color:white;background:#30343a;
                padding:.55em;border:0;border-radius:.5em;cursor:pointer}
            .jeEpisodes select {max-width:45%}
            .jeEpisodes section {overflow:auto;max-height:55vh;overscroll-behavior:contain}
            .jeEpisodes section button {display:flex;align-items:center;text-align:left;
                width:100%;gap:.8em;margin-bottom:.4em;background:#ffffff0a}
            .jeEpisodes button[aria-current],.jeEpisodes button:hover {background:#176487}
            .jeEpisodes img {width:28%;aspect-ratio:16/9;object-fit:cover;border-radius:.3em}
            .jeEpisodes small {display:-webkit-box;-webkit-line-clamp:3;-webkit-box-orient:vertical;
                overflow:hidden;opacity:.8;margin-top:.35em}
        `);
        const header = element('header');
        const seasons = element('select');
        seasons.setAttribute('aria-label', 'Season');
        const close = element('button', 'Close');
        close.onclick = () => dialog.close();
        header.append(element('strong', item.SeriesName || 'Episodes'), seasons, close);
        const status = element('div', 'Loading episodes…');
        status.setAttribute('role', 'status');
        const list = element('section');
        dialog.append(style, header, status, list);
        dialog.onclose = () => dialog.remove();
        dialog.onkeydown = event => event.stopPropagation();
        dialog.onclick = event => event.stopPropagation();
        (document.fullscreenElement || document.body).append(dialog);
        dialog.showModal();
        const valid = () => state.current() && dialog.open && state.dialog === dialog;
        const get = async (path, params) => {
            const data = await ApiClient.ajax({
                type: 'GET', dataType: 'json',
                url: ApiClient.getUrl('/Shows/' + encodeURIComponent(item.SeriesId) + '/' + path,
                    { UserId: state.user, IsMissing: false, ...params })
            });
            return data.Items || [];
        };
        let pending = false;
        function row(ep, prefix) {
            const button = element('button');
            const current = norm(ep.Id) === state.id;
            if (current) button.setAttribute('aria-current', 'true');
            if (ep.ImageTags?.Primary && prefix !== 'Next Up') {
                const img = element('img');
                img.alt = '';
                img.loading = 'lazy';
                img.src = ApiClient.getUrl('/Items/' + encodeURIComponent(ep.Id) + '/Images/Primary',
                    { maxWidth: 320, tag: ep.ImageTags.Primary });
                button.append(img);
            }
            const progress = !ep.UserData?.Played && ep.UserData?.PlaybackPositionTicks && ep.RunTimeTicks
                ? Math.min(99, Math.floor(ep.UserData.PlaybackPositionTicks * 100 / ep.RunTimeTicks)) + '%' : '';
            const label = element('span', [prefix, progress, current && 'Playing', ep.UserData?.Played && '✓',
                prefix && ep.SeriesName, prefix && ep.ParentIndexNumber != null && 'S' + ep.ParentIndexNumber,
                ep.IndexNumber != null && 'E' + ep.IndexNumber, ep.Name,
                ep.RunTimeTicks && Math.round(ep.RunTimeTicks / 6e8) + ' min'].filter(Boolean).join(' · '));
            if (ep.Overview) label.append(element('small', ep.Overview));
            button.append(label);
            button.onclick = async () => {
                if (pending || !valid()) return;
                if (current) return dialog.close();
                pending = seasons.disabled = true;
                for (const control of dialog.querySelectorAll('select')) control.disabled = true;
                status.textContent = 'Starting playback…';
                try {
                    await play(state, ep, valid);
                    if (valid()) dialog.close();
                } catch {
                    status.textContent = 'Could not start this item on this device.';
                } finally {
                    pending = seasons.disabled = false;
                    for (const control of dialog.querySelectorAll('select')) control.disabled = false;
                }
            };
            return button;
        }
        let seasonStatus = 'Loading seasons…';
        let request = 0;
        let inFranchise = () => false;
        function attach() {
            if (!valid() || !state.groups?.length) return;
            inFranchise = organizer.attach({state, element, row, valid, list, status, header,
                seasons, load});
        }
        state.attach = attach;
        attach();
        if (!state.episodes) return;
        async function load() {
            if (!seasons.value) {
                status.textContent = seasonStatus;
                return;
            }
            const token = ++request;
            list.replaceChildren();
            status.textContent = 'Loading episodes…';
            try {
                const episodes = await get('Episodes', { SeasonId: seasons.value, Fields: 'Overview' });
                if (!valid() || inFranchise() || token !== request) return;
                list.append(...episodes.filter(e => e.Id && !e.IsMissing && e.LocationType !== 'Virtual').map(ep => row(ep)));
                status.textContent = list.childElementCount ? '' : 'No episodes available.';
                list.scrollTop = 0;
                list.querySelector('[aria-current]')?.scrollIntoView({ block: 'center' });
            } catch {
                if (!inFranchise() && token === request) status.textContent = 'Could not load episodes.';
            }
        }
        seasons.onchange = load;
        get('Seasons', {}).then(items => {
            if (!valid()) return;
            for (const season of items) {
                const option = element('option', season.Name || 'Season ' + season.IndexNumber);
                option.value = season.Id;
                option.selected = item.SeasonId ? norm(season.Id) === norm(item.SeasonId)
                    : season.IndexNumber === item.ParentIndexNumber;
                seasons.append(option);
            }
            seasonStatus = 'No seasons available.';
            if (!inFranchise()) return load();
        }).catch(() => {
            seasonStatus = 'Could not load seasons.';
            if (!inFranchise()) status.textContent = seasonStatus;
        });
    }

    // Resolve the episode while the player builds its controls. A rebuilt
    // toolbar can reuse the same button without another metadata request.
    function mount(state) {
        if (!state.button) return;
        const anchor = document.querySelector('#videoOsdPage:not(.hide) .btnVideoOsdSettings');
        if (anchor && (anchor !== state.anchor || !state.button.isConnected)) {
            state.anchor = anchor;
            anchor.before(state.button);
        }
    }

    async function sync() {
        if (active?.current()) {
            mount(active);
            if (!active.retry) return;
            clearTimeout(active.retry);
            active.retry = null;
        } else {
            active?.button?.remove();
            active?.dialog?.close();
            active = null;
            if (!episodesEnabled() && !franchisesEnabled()) return;
            const video = document.querySelector('video');
            const user = window.ApiClient?.getCurrentUserId?.();
            const src = video?.currentSrc || video?.src;
            if (!video || !src || !user || (!observed && !resolver.itemIdFromSource(video))) return;
            const state = active = {
                user, video, delay: 150, episodesEnabled: episodesEnabled(), franchisesEnabled: franchisesEnabled(),
                current: () => active === state && state.episodesEnabled === episodesEnabled() &&
                    state.franchisesEnabled === franchisesEnabled() &&
                    video.isConnected && (video.currentSrc || video.src) === src &&
                    window.ApiClient?.getCurrentUserId?.() === user
            };
        }
        const state = active;
        try {
            state.id = await resolver.resolveItemId(state.video);
            if (!state.current()) return;
            if (!state.id) throw Error('Waiting for session');
            const item = await ApiClient.getItem(state.user, state.id);
            if (!state.current() || !['Episode', 'Movie'].includes(item.Type)) return;
            state.episodes = state.episodesEnabled && item.Type === 'Episode' && !!item.SeriesId;
            if (state.franchisesEnabled) {
                organizer.memberships(item, state.id).then(groups => {
                    if (!state.current() || !groups.length) return;
                    state.groups = groups;
                    if (state.button) {
                        state.button.title = 'Episodes and franchises';
                        state.button.setAttribute('aria-label', state.button.title);
                        state.attach?.();
                    } else addButton(state, item);
                }).catch(() => {}); // Organizer is an optional plugin.
            }
            if (state.episodes) addButton(state, item);
        } catch {
            if (!state.current()) return;
            state.retry = setTimeout(() => {
                if (state.current()) sync();
            }, state.delay);
            state.delay = Math.min(5000, state.delay * 2);
        }
    }

    function addButton(state, item) {
        const button = state.button = element('button');
        button.className = 'paper-icon-button-light autoSize';
        button.title = state.episodes ? 'Episodes' : 'Franchise';
        button.setAttribute('aria-label', button.title);
        const icon = element('span');
        icon.className = 'xlargePaperIconButton material-icons view_list';
        button.append(icon);
        button.onclick = event => {
            event.stopPropagation();
            if (state.current() && !state.dialog?.open) browse(state, item);
        };
        mount(state);
    }
    for (const event of ['loadstart', 'loadedmetadata', 'playing']) {
        document.addEventListener(event, () => watchPlayer(true), true);
    }
    document.addEventListener('emptied', event => {
        if (event.target === document.querySelector('video') && active) {
            active.button?.remove();
            active.dialog?.close();
            active = null;
        }
    }, true);
    // Watch only the player controls for late creation or replacement.
    let observed;
    const observer = new MutationObserver(() => {
        if (active?.current()) mount(active);
    });
    function watchPlayer(mediaEvent = false) {
        const page = document.querySelector('#videoOsdPage:not(.hide)');
        if (page !== observed) {
            observer.disconnect();
            observed = page;
            if (page) observer.observe(page, { childList: true, subtree: true });
        }
        if (mediaEvent || !active?.current()) return sync();
        else mount(active);
    }
    document.addEventListener('viewshow', watchPlayer, true);
    setInterval(watchPlayer, 1000);
    watchPlayer();
})(window.JellyfinEnhanced);
