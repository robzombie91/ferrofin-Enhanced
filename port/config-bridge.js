// The native configuration endpoint is admin-only. Preserve unrelated edits and
// compare the values read by the original settings page before committing.
window.ferrofinEnhancedPatch = async function(changes, expected) {
    const id = 'f69e946a-4b3c-4e9a-8f0a-8d7c1b2c4d9b';
    const config = await window.ferrofinEnhancedRead(id);
    const conflicts = {};
    for (const [key, previous] of Object.entries(expected || {})) {
        if (JSON.stringify(config[key]) !== JSON.stringify(previous) &&
            JSON.stringify(changes[key]) !== JSON.stringify(config[key])) conflicts[key] = config[key];
    }
    const field = 'TagLookItemOverrides';
    const mutation = changes[field];
    if (mutation != null && !Array.isArray(mutation)) {
        const {Set: updates, Remove: removals, Expected: before} = mutation;
        if (!Array.isArray(updates) || !Array.isArray(removals) || !before) throw Error('Invalid item edits');
        const normalize = raw => {
            const id = String(raw).trim().replace(/-/g, '').toLowerCase();
            if (!/^[a-f0-9]{32}$/.test(id)) throw Error('Invalid item id');
            return id;
        };
        const itemId = entry => normalize(entry.ItemId ?? entry.itemId);
        const current = config[field] ?? [];
        const entries = new Map(current.map(entry => [itemId(entry), entry]));
        if (entries.size !== current.length) throw Error('Duplicate item id');
        const edit = (id, next) => {
            const actual = entries.get(id) ?? null;
            if (JSON.stringify(actual) !== JSON.stringify(before[id] ?? null) &&
                JSON.stringify(actual) !== JSON.stringify(next)) conflicts[field] = current;
            if (next) entries.set(id, next);
            else entries.delete(id);
        };
        for (const id of removals) edit(normalize(id), null);
        for (const entry of updates) edit(itemId(entry), entry);
        if (entries.size > 500) throw Error('Too many item looks');
        changes = {...changes, [field]: Array.from(entries.values())};
    }
    if (Object.keys(conflicts).length) throw { status:409, json:async()=>({conflicts}) };
    const values = {};
    for (const [key,value] of Object.entries(changes)) {
        if (!/^[A-Za-z][A-Za-z0-9_]*$/.test(key) || key === 'constructor') throw Error('Invalid field');
        config[key] = value;
        if (!/key|token|secret|password/i.test(key)) values[key] = value;
    }
    await ApiClient.updatePluginConfiguration(id,config);
    return {values};
};

// Older Ferrofin Enhanced builds persisted only a Defaults object. Seed the
// original editor on first visit without writing anything until a real edit.
window.ferrofinEnhancedRead = async function(id) {
    const saved = await ApiClient.getPluginConfiguration(id);
    const config = { ...__BUILTIN_DEFAULTS__, ...saved };
    if (saved?.Defaults && saved.AutoPauseEnabled === undefined) {
        for (const [name,value] of Object.entries(saved.Defaults)) {
            const field = name.charAt(0).toUpperCase()+name.slice(1);
            if (typeof config[field] === 'boolean' && typeof value === 'boolean') config[field]=value;
        }
    }
    return config;
};
