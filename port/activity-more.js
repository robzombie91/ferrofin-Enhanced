        let olderOffset = null;
        const older = document.createElement('button');
        older.hidden = true;
        older.className = 'emby-button raised';
        older.type = 'button';
        older.textContent = JE.t('common_show_more') || 'Show more';
        container.appendChild(older);
        older.addEventListener('click', async () => {
            if (older.disabled || olderOffset == null) return;
            older.disabled = true;
            const current = feed;
            try {
                const page = await JE.ferrofinLibrary.activity(FEED_LIMIT,olderOffset);
                if (generation !== pollGeneration || !container.isConnected || current !== feed) return;
                const key = r => JSON.stringify([r.ActivityType,r.UserId,r.Item?.Id,r.Timestamp]);
                const seen = new Set(feed.map(key));
                for (const entry of page.items) {
                    if (!seen.has(key(entry))) feed.push(entry);
                    seen.add(key(entry));
                }
                olderOffset = page.nextOffset;
                older.hidden = olderOffset == null;
                syncUserFilter();
                paintFeed();
            } catch {
                JE.toast?.(JE.t('activity_error') || 'Failed to load older activity.');
            } finally { older.disabled = false; }
        });
