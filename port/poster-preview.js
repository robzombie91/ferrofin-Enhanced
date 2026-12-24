        title: 'Poster preview',
        hint: 'Preview rating, year and age badges on a library image. Ferrofin serves the original artwork to native clients.',
        fields: [],
        render(ctx, body) {
            body.innerHTML = '<label>Item ID <input maxlength="36" placeholder="Ferrofin item ID"></label> <select aria-label="Artwork"><option>Primary</option><option>Thumb</option></select> <button type="button" class="je-ta-btn">Preview</button><p role="status"></p><img alt="" style="max-width:100%;width:320px">';
            const button=body.querySelector('button'), image=body.querySelector('img'), status=body.querySelector('p');
            button.onclick=async ()=>{
                const id=body.querySelector('input').value.trim().replace(/-/g,'');
                if(!/^[a-f0-9]{32}$/i.test(id)){status.textContent='Enter a valid item ID.';return;}
                const viewer=ApiClient.getCurrentUserId();
                const imageType=body.querySelector('select').value;
                button.disabled=true;
                status.textContent='Loading…';
                image.removeAttribute('src');
                try {
                    const url=ApiClient.getUrl('/JellyfinEnhanced/native-poster-tags/preview/'+id,{imageType});
                    const reply=await fetch(url,{headers:{'X-Emby-Token':ApiClient.accessToken()}});
                    if(!reply.ok){status.textContent=reply.status===422?'No rating or year available.':'Preview failed (HTTP '+reply.status+').';return;}
                    const blob=await reply.blob();
                    if(viewer!==ApiClient.getCurrentUserId() || !image.isConnected)return;
                    const src=URL.createObjectURL(blob);
                    image.onload=image.onerror=()=>URL.revokeObjectURL(src);
                    image.src=src;
                    status.textContent='';
                } catch {status.textContent='Could not load the preview.';}
                finally { button.disabled=false; }
            };
        },
