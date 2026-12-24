JEAdmin.onDocument('click', async event => {
    const button = event.target.closest?.('[data-fe-splash]');
    if (!button) return;
    const row = button.closest('[data-fe-splash-row]');
    const input = row.querySelector('input');
    const status = row.querySelector('[role=status]');
    const remove = button.dataset.feSplash === 'remove';
    const file = input.files?.[0];
    if (!remove && (!file || !['image/png','image/jpeg','image/webp'].includes(file.type) || !file.size || file.size > 5*1024*1024)) {
        status.textContent = 'Choose a PNG, JPEG or WebP file up to 5 MiB.';
        return;
    }
    if (!window.confirm((remove ? 'Remove' : 'Replace') + ' the server splash image for all users?')) return;
    const buttons = row.querySelectorAll('button');
    buttons.forEach(b=>b.disabled=true);
    try {
        const options = {type:remove?'DELETE':'POST',url:ApiClient.getUrl('Branding/Splashscreen')};
        if (!remove) {
            options.contentType = file.type;
            options.data = await new Promise((resolve,reject)=>{
                const reader = new FileReader();
                reader.onload = () => resolve(reader.result.split(',')[1]);
                reader.onerror = reject;
                reader.readAsDataURL(file);
            });
        }
        await ApiClient.ajax(options);
        input.value = '';
        status.textContent = remove ? 'Server image removed.' : 'Server image uploaded.';
    } catch {
        status.textContent = 'Ferrofin could not update the server image.';
    } finally {
        buttons.forEach(b=>b.disabled=false);
    }
});
