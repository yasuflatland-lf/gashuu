# Shared demo player

The hero and three feature panels share one Astro component. Each renders a
poster and a direct MP4 link. The controller attaches video sources only
after activation.
Pass a `DemoMedia` with public-root-relative paths, the localized `DemoCopy`
(label and description), a `PlayerCopy` from `PLAYER_COPY[locale]`, and either
`hero` or `feature` for the presentation. The component applies the Pages base.
Render each `DemoId` once per page because it determines the description ID.
Only the viewport or an ancestor query container can trigger the narrow layout.

For example, given a typed media map, a locale and the corresponding hero
and features copy, use these imports from either sibling directory.

```astro
---
import DemoPlayer from '../media/DemoPlayer.astro';
import { PLAYER_COPY } from '../media/playerCopy.ts';

const { media, locale, hero, features } = Astro.props;
const playerCopy = PLAYER_COPY[locale];
---

<DemoPlayer media={media.hero} copy={hero.demo} playerCopy={playerCopy} presentation="hero" />

{features.entries.map((entry) => (
  <DemoPlayer
    media={media[entry.id]}
    copy={entry.demo}
    playerCopy={playerCopy}
    presentation="feature"
  />
))}
```

## Accordion and lifecycle

The component script already calls `setUpDemoPlayers(document)`. Playback
exclusivity is automatic across all players in the document. A consumer
hiding a panel must call `resetDemoPlayer` on the player's
`[data-demo-player]` host before hiding it. Move focus to the accordion
trigger first if focus is inside the panel.
Activating Play or Retry moves focus to the video without scrolling when
playback starts, unless focus has left the player or the panel is hidden.
Releasing Space toggles playback on the focused video. After Tab, the browser
handles Space until focus leaves the video.

```ts
import { resetDemoPlayer } from '../media/demoPlayer.ts';

function closePanel(panel: HTMLElement, trigger: HTMLButtonElement) {
  if (panel.contains(document.activeElement)) trigger.focus({ preventScroll: true });
  const host = panel.querySelector('[data-demo-player]');
  if (host) resetDemoPlayer(host);
  panel.hidden = true;
}
```

- `resetDemoPlayer(host)` cancels pending playback, rewinds, clears errors
  and restores the poster. It is safe before setup.
- `setUpDemoPlayer(host)` returns the same controller for repeated setup.
  Use `controller.reset()` to stop playback or `controller.destroy()` before
  removing the host. Destruction restores the direct MP4 link.
- For dynamically inserted panels, `setUpDemoPlayers(root)` initializes
  descendant hosts and returns a cleanup function that destroys those
  players. Call it when removing the group.
