        // Verified movie cross-references for regional title differences.
        const movieAniListIds=new Map([
            ['10228',528], // Pokémon: The First Movie — Mewtwo Strikes Back (Wikidata Q834799)
        ]);

        function anilistQuery(item) {
            const ids=item?.ProviderIds || {};
            const id=ids.AniList || ids.Anilist || ids.anilist ||
                (item?.Type==='Movie' && movieAniListIds.get(String(ids.Tmdb)));
            if(id) return /^[1-9]\d*$/.test(id) ? 'anilistId='+id : null;
            if(!['Series','Movie'].includes(item?.Type)) return null;
            const genres=item.Genres || [];
            if(genres.length && !genres.some(g=>/anim(?:e|ation)|アニメ/i.test(g))) return null;
            const year=item.ProductionYear || item.PremiereDate?.slice(0,4);
            if(!/^\d{4}$/.test(year)) return null;
            const title=item.Name?.trim(), original=item.OriginalTitle?.trim();
            if(!title && !original) return null;
            return 'kind='+item.Type.toLowerCase()+'&year='+year+(title?'&title='+encodeURIComponent(title):'')+
                (original && original!==title?'&original='+encodeURIComponent(original):'')+
                (/^[1-9]\d{0,9}$/.test(ids.Tmdb)?'&tmdbId='+ids.Tmdb:'');
        }

        async function fetchAnilistReviews(item) {
            const query=anilistQuery(item);
            if(!query) return {message:'AniList lookup skipped. Check the genre, title and release year.'};
            try {
                const data=await JE.core.api.plugin('/anilist/reviews?'+query,{cacheKey:'anilist:'+query,skipRetry:true});
                if(!Array.isArray(data?.Reviews)) throw Error('Invalid AniList response');
                if(!data.AniListId) return {message:'AniList found no unique title and year match.'};
                if(!data.Reviews.length) return {message:'AniList matched ID '+data.AniListId+' but returned no reviews.'};
                return {entries:data.Reviews.map(r=>({
                    source:'anilist', author:r.Author||'Anonymous', created_at:r.CreatedAt,
                    content:r.Summary?'**'+r.Summary+'**\n\n'+r.Content:r.Content,
                    author_details:{rating:r.Score?Number((r.Score/10).toFixed(1)):null}, url:r.Url
                }))};
            } catch(error) {
                const status=error?.status || error?.response?.status;
                return {message:'AniList request failed'+(status?' (HTTP '+status+')':'')+'.'};
            }
        }

        async function fetchExternalReviews(item, tmdbKey, mediaType) {
            if(!['Movie','Series'].includes(mediaType)) return null;
            const [tmdb,ani]=await Promise.all([
                tmdbReviewsEnabled && tmdbKey ? fetchReviews(tmdbKey,mediaType):null,
                anilistReviewsEnabled ? fetchAnilistReviews(item):null
            ]);
            const entries=[];
            for(let i=0;i<10;i++) {
                if(ani?.entries?.[i]) entries.push(ani.entries[i]);
                if(tmdb?.[i]) entries.push(tmdb[i]);
            }
            entries.anilistMessage=ani?.message;
            return entries;
        }

