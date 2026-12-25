# Ferrofin Enhanced 0.8.3 preview

Fixes repeated switches in the [episode browser introduced in 0.8.2](BATCH-0.8.2.md), inspired by [Namo2’s InPlayerEpisodePreview](https://github.com/Namo2/InPlayerEpisodePreview).

When a previous stream reports its stop late, the server can report an empty or outdated current item. The browser now targets the unique session matching the signed-in viewer and device. Missing or ambiguous sessions still block playback.

Restart Ferrofin after staging the update and reload the web client. To verify, start an episode and use **Episodes** to switch twice without leaving the player. Automated tests simulate delayed session state. Live verification is pending.
