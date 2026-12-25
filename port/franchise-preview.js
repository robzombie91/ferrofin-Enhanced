// Franchise Organizer 0.2.1. All requests use the current viewer's web session.
(function (JE) {
    const root = 'Plugins/d89ae449-6231-413b-b41c-3b68a8d851ca/web/';
    const norm = JE.internals.nowPlaying.normalizeId;
    const esc = encodeURIComponent;
    const pageSize = 50;

    async function read(path, params = {}, optional = false) {
        const data = await ApiClient.ajax({
            type: 'GET', url: ApiClient.getUrl(root + path, params), dataType: optional ? 'text' : 'json'
        });
        return optional && typeof data === 'string' ? (data ? JSON.parse(data) : null) : data;
    }

    async function memberships(item, id) {
        const data = await read('LibraryEntries');
        const member = item.Type === 'Episode' ? norm(item.SeriesId) : id;
        if (!member) return [];
        return (data.Franchises || []).filter(f => f.FranchiseId &&
            (f.Members || f.MemberIds || []).some(key => norm(key) === member));
    }

    function attach({state, element, row, valid, list, status, header, seasons, load}) {
        const groups = state.groups;
        const picker = element('select');
        picker.setAttribute('aria-label', 'Browse episodes or franchise');
        const tools = element('div');
        tools.className = 'jeOrderControls';
        const views = element('select');
        const modes = element('select');
        views.setAttribute('aria-label', 'Franchise view');
        modes.setAttribute('aria-label', 'Watch order');
        const shortcuts = element('div');
        shortcuts.className = 'jeNextEntry';
        const pages = element('div');
        pages.className = 'jeOrderControls';
        tools.append(views, modes);
        header.prepend(picker);
        header.after(tools, shortcuts);
        list.after(pages);
        header.querySelector('strong').hidden = true;
        function option(select, value, name) {
            const opt = element('option', name);
            opt.value = value;
            select.append(opt);
        }
        if (state.episodes) option(picker, '', 'Episodes');
        for (const group of groups) option(picker, group.FranchiseId, 'Franchise · ' + group.Name);

        let generation = 0;
        let base;
        const current = token => valid() && generation === token;
        function reset() {
            list.replaceChildren();
            pages.replaceChildren();
            shortcuts.replaceChildren();
            status.textContent = 'Loading watch order…';
            return ++generation;
        }
        async function timeline(start) {
            const token = reset();
            const path = base + '/' + esc(views.value) + '/Timeline';
            const params = modes.value ? {order: modes.value} : {};
            read(path + '/Next', params, true).then(next => {
                if (current(token) && next?.Item?.Id) shortcuts.append(row(next.Item, 'Next Up'));
            }).catch(() => {}); // Next Up is optional, including completed franchises.
            try {
                let revision;
                if (start === undefined) {
                    const outline = await read(path + '/Outline', params).catch(() => null);
                    if (!current(token)) return;
                    const entry = outline?.Entries?.find(e => norm(e.ItemId) === state.id);
                    start = Math.floor((entry?.Index || 0) / pageSize) * pageSize;
                    revision = outline?.Revision;
                }
                const page = await read(path, { ...params, startIndex: start, limit: pageSize,
                    ...(revision ? {ifRevision: revision} : {}) });
                if (!current(token)) return;
                for (const entry of page.Items) {
                    if (entry.Item?.Id) list.append(row(entry.Item, '#' + (entry.Index + 1)));
                }
                const end = start + page.Items.length;
                status.textContent = list.childElementCount ? '' : 'No playable entries in this view.';
                function jump(label, index) {
                    const button = element('button', label);
                    button.onclick = () => timeline(index);
                    pages.append(button);
                }
                if (start) jump('Previous', Math.max(0, start - pageSize));
                if (page.TotalRecordCount > pageSize) pages.append(element('span', (start + 1) + '–' + end + ' of ' + page.TotalRecordCount));
                if (end < page.TotalRecordCount && end > start) jump('More', end);
                list.scrollTop = 0;
                list.querySelector('[aria-current]')?.scrollIntoView({ block: 'center' });
            } catch {
                if (current(token)) status.textContent = 'Could not load this watch order. Try reopening the list.';
            }
        }
        async function choose() {
            const id = picker.value;
            tools.hidden = shortcuts.hidden = pages.hidden = !id;
            seasons.hidden = !!id;
            const token = reset();
            if (!id) return load();
            views.replaceChildren();
            modes.replaceChildren();
            const prefix = 'Franchises/' + esc(id);
            try {
                const [summary, options, saved] = await Promise.all([
                    read(prefix), read(prefix + '/Views'), read('Preferences/' + esc(id), {}, true).catch(() => null)
                ]);
                if (!current(token)) return;
                if (!options.length) throw Error('No visible views');
                base = prefix + '/Views';
                for (const view of options) option(views, view.Id, view.Name);
                views.value = (options.find(v => norm(v.Id) === norm(saved?.ViewId)) ||
                    options.find(v => v.IsDefault) || options[0]).Id;
                const orders = ['manual', 'chronological'].filter(m => !summary.HiddenModes?.includes(m));
                option(modes, '', 'View default');
                for (const order of orders) option(modes, order, order === 'manual' ? 'Manual' : 'Chronological');
                modes.value = orders.includes(saved?.Mode) ? saved.Mode :
                    orders.includes(summary.DefaultMode) ? summary.DefaultMode : '';
                return timeline();
            } catch {
                if (current(token)) status.textContent = 'Could not load franchise views.';
            }
        }
        views.onchange = modes.onchange = () => timeline();
        picker.onchange = choose;
        if (!state.episodes) {
            picker.value = groups[0].FranchiseId;
            choose();
        } else {
            picker.value = '';
            tools.hidden = shortcuts.hidden = pages.hidden = true;
        }
        return () => !!picker.value;
    }
    JE.internals.franchisePreview = { memberships, attach };
})(window.JellyfinEnhanced);
