JEAdmin.onDocument('click', async event => {
    const button = event.target.closest?.('[data-fe-key]');
    if (!button) return;
    const row = button.closest('[data-fe-connection]');
    const field = row.querySelector('input');
    const status = row.querySelector('[role=status]');
    const action = button.dataset.feKey;
    const key = field.value.trim();
    if (action === 'save' && !key) {status.textContent = 'Enter a key to save.'; return;}
    const buttons = row.querySelectorAll('button');
    buttons.forEach(b => b.disabled = true);
    status.textContent = 'Connecting…';
    try {
        const options = {type:action==='clear'?'DELETE':'POST',dataType:'json',
            url:ApiClient.getUrl('/JellyfinEnhanced/admin/ferrofin-key')};
        if (action !== 'clear') {
            options.contentType = 'application/json';
            options.data = JSON.stringify({key,save:action==='save'});
        }
        await ApiClient.ajax(options);
        if (action !== 'test') field.value = '';
        status.textContent = {test:'Connection successful.',save:'Connection verified and key saved.',clear:'Key removed.'}[action];
    } catch (e) {
        status.textContent = ({403:'Check the API key and administrator permissions.',503:'Enter a key first.',507:'Plugin storage is full.'})[e.status] ||
            'Connection failed. Check the private HTTP grant and local port 8096.';
    } finally {buttons.forEach(b => b.disabled = false);}
});
