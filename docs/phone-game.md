# A game for a phone, from start to store

What to use for what, in the order you need it. How the export itself works, and what the computer needs for it: [export.md](export.md#android---platform-android).

## 1. Begin with the template

*New project ▸ Phone game*, or `prism new my-game --template phone-game`: a whole small game held upright, with a title, a round and an end, in two
languages. Change it until it is yours. On the computer the mouse is the finger, so *Play* is enough for most of the work.

An existing game becomes one for a phone with `prism.touch` and two settings in `Prism.toml`:

```toml
[export]
platform = "android"

[export.android]
orientation = "portrait"     # or "landscape", "any"
```

## 2. What the packages do

| You want | Package |
|---|---|
| sticks and buttons on the screen; menus clear of the camera hole | `prism.touch` |
| swipe, pinch, hold, tilt | `prism.gestures` |
| vibration, notifications, share, rate the game | `prism.phone` |
| a picture that stays fluid on a slow phone: `screen::set_auto(60.0)` | `prism.screen` |
| several languages | `prism.languages` |
| levels with stars, and the page to choose one | `prism.levels` |
| a settings page | `prism.options` |
| a reward each day, lives that come back | `prism.daily` |
| loot, shuffled pieces, the same level for everybody today | `prism.chance` |
| a puzzle on a grid: three in a row, groups, numbers that join, blocks | `prism.board` |
| coins, hats and upgrades to spend them on | `prism.wallet` |
| goals, and short messages | `prism.achievements`, `prism.toasts` |
| ads; things to buy | `prism.ads`, `prism.store` |

`save::` keeps the progress by itself in the app's own folder. It goes with the app when the player removes it.

## 3. What is different from a computer

- **A finger has no hover and covers what it touches.** Buttons at least 48 pixels high, and nothing important under the thumb.
- **Every phone has another shape.** Give the camera `AutoMin` with the part of the world that must be seen, and menus `width: "100%"`;
  `touch::keep_clear(ui::spawn(..))` keeps a menu off the camera hole.
- **The player leaves at any moment.** What was saved is written then; a game that is not in front stands still.
- **The font needs the letters** of your languages. The token `font` of the style sheet is the font of every text.
- **Ask late.** For notifications when there is something to be told of, for a rating after a good moment, and never both at once.

## 4. See it on a phone

`prism export --platform android --install` puts it on the phone on the cable, or on the emulator, and starts it. On the phone: *Settings ▸ About ▸*
tap *Build number* seven times, then *Developer options ▸ USB debugging*. An emulator shows that it works, a phone shows how fast it is.

## 5. Ads and things to buy

Everything works without an account first: `prism.ads` shows test ads and `prism.store` has a stand-in shop on the computer. Then:

1. ads: make the app and its ad units at AdMob; the app id goes into `[export.android.meta_data]`, the units into `ads::set_unit`. Keep to the test ads while you try the game;
2. things to buy: the same ids in the Play Console as in `store::sell`. They can be bought only by an app that the store has given out, on a test track for instance;
3. `if store::owns("no_ads")`: leave the banner and the full screen ads out. A rewarded ad can stay: the player asks for it.

## 6. To the store

1. Make the key, once, and keep it and its password outside the project ([how](export.md#android---platform-android)). With it in the environment the export also makes the `.aab`.
2. `[export] identifier` is the app's name for the store and can never change; raise `build` with every upload.
3. In the Play Console: the app, its texts and pictures, the age questions, and *Data safety*. With ads or things to buy the answer to
   "does your app collect data" is yes: AdMob and Play Billing say on their own pages what they collect. You need a page with your privacy policy.
4. Begin with a test track. The Console says what it asks of a new account before the game can be public.
