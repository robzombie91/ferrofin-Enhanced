# Ferrofin Enhanced 0.8.4 preview

The Episodes button now responds to playback events and toolbar changes. An early lookup that misses the current episode retries after 150 milliseconds, with progressively longer waits if the session remains unavailable. Rebuilding the toolbar reuses the episode details already loaded.

The button still waits for confirmation that the video is an episode. The browser was inspired by [Namo2’s InPlayerEpisodePreview](https://github.com/Namo2/InPlayerEpisodePreview).

Restart Ferrofin after staging the update and reload the web client. Check the button when starting an episode and after switching episodes. Automated tests cover delayed metadata and toolbar replacement. Live verification is pending.
