    // NetFin inherits ElegantFin's identifiers but uses a four-column detail grid.
    function syncNetFinRows(rootStyle) {
        const footer = rootStyle.getPropertyValue('--elegantFinFooterText').replace(/["']/g, '').trim();
        const netfin = /^(matrix red|netfin)$/i.test(footer) ||
            (footer && /Rajdhani/i.test(rootStyle.fontFamily));
        const id = 'fe-netfin-series-rows';
        const existing = document.getElementById(id);
        if (!netfin) {
            existing?.remove();
            return;
        }
        if (existing) return;
        const style = document.createElement('style');
        style.id = id;
        style.textContent = `
            .layout-desktop #itemDetailPage .detailSection > :is(.nextUpSection, #childrenCollapsible, #listChildrenCollapsible) {
                grid-column: 1 / -1 !important;
                min-width: 0;
                width: 100%;
                box-sizing: border-box;
            }
        `;
        document.head.appendChild(style);
    }
