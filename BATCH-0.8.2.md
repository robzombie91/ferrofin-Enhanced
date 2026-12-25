# Ferrofin Enhanced 0.8.2 preview

This release adds an episode browser to the web player, inspired by [Namo2’s InPlayerEpisodePreview](https://github.com/Namo2/InPlayerEpisodePreview). The original project is credited in the viewer settings.

Back up plugin state before updating. For manual installation, verify the WASM with `sha256sum -c SHA256SUMS`, replace the existing plugin file under its installed name and restart Ferrofin. Reload the web client.

During episode playback, open **Episodes** next to player settings. Check that the current episode is highlighted, switch seasons, then choose a partially watched episode to resume. Switching requires a unique matching playback session for the signed-in viewer and device. The list can reveal spoilers in thumbnails and summaries.

**In-player episode preview** is enabled by default. Disable it in Jellyfin Enhanced settings beside automatic picture-in-picture to remove the button. Verify the preference after reloading.

Automated coverage uses simulated player and session responses. Live playback remains unverified. The backend limitations and storage migration notes in the 0.8.1 release still apply.
