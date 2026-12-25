# Ferrofin Enhanced 0.8.5 preview

## In-player Franchise Organizer integration

With [Franchise Organizer](https://github.com/robzombie91/ferrofin-franchise-organizer) installed, open the list button beside player settings during a movie or episode. Pick a franchise from the dropdown to browse its watch order. Episodes can also switch back to the standard season list. If several franchises contain the same film or series, each has its own entry.

The player reads the signed-in viewer’s library cards, visible views, preferences, timeline and Next Up from Franchise Organizer. Matching uses the movie or parent series ID. Franchises excluded from Organizer’s library cards are unavailable here. A particular episode may be absent from the selected order. Change views or choose manual or chronological ordering without updating saved preferences.

Choose a film, episode, special or Next Up to play that single item. Partially watched items resume at the saved position. This feature does not replace the player’s autoplay queue. The timeline opens around the current item and loads 50 entries at a time.

**Ferrofin Enhanced → Playback → In-player Franchise Organizer integration** is enabled by default and independent of **In-player episode preview**. Turning it off stops new Organizer lookups. The episode browser still works without Organizer.

## Upgrade and verification

Restart Ferrofin after staging the update, then reload the web client. Try a crossover franchise, switch views, play a movie and return to an episode. The integration targets Organizer 0.2.1. Tests use simulated web API responses. Live playback is unverified.

The original episode browser was inspired by [Namo2’s InPlayerEpisodePreview](https://github.com/Namo2/InPlayerEpisodePreview).
