// Bind once when the core module loads, independently of dashboard/UI setup.
let pausedForTab = null;
document.addEventListener('visibilitychange', () => {
    const settings = JE.currentSettings;
    if (document.hidden) {
        if (!settings?.autoPauseEnabled || pausedForTab) return;
        const playing = Array.from(document.querySelectorAll('video'))
            .filter(video => !video.paused && !video.ended);
        const video = playing.find(v => v.closest('.videoPlayerContainer, #videoOsdPage'))
            || playing.find(v => !v.muted) || playing[0];
        if (!video || video === document.pictureInPictureElement) return;
        pausedForTab = {video, source: video.currentSrc, user: window.ApiClient?.getCurrentUserId?.()};
        video.pause();
        return;
    }

    const pending = pausedForTab;
    pausedForTab = null;
    if (!pending || !settings?.autoResumeEnabled) return;
    const {video, source, user} = pending;
    if (!video.isConnected || !video.paused || video.ended || video.currentSrc !== source ||
        user !== window.ApiClient?.getCurrentUserId?.()) return;
    video.play()?.catch(error => console.warn('Ferrofin Enhanced could not resume playback', error));
}, true);
