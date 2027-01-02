# Ads

Ads in a mobile game, from Google AdMob. Android now; iOS comes with the iOS export.

```gobo
use ads

@on(enter(Screen::Menu))
fn menu() {
    ads::start()                    // asks for consent where the law wants it
    ads::prepare("rewarded")        // fetched now, there when it is needed
}

// the button "watch an ad for a life": only offer it when `ads::is_ready("rewarded")`
fn on_watch() {
    let _ = ads::show("rewarded")
}

@system(Update)
fn reward() {
    if ads::result("rewarded") == "rewarded" {     // said once; "closed": left before the end
        var g = res<mut Game>()
        g.lives += 1
    }
}
```

| Kind | For |
|---|---|
| `"rewarded"` | the player chooses to watch it and gets something: a life, double coins |
| `"interstitial"` | the whole screen, between two levels; never in the middle of play |
| `show_banner("bottom")` | a strip; `ads::banner_height()` is the room your interface leaves free |

## On the computer

A debug build shows a stand-in with the same rules: it has to be fetched, the game stands still behind it, and the reward needs the
whole five seconds. A release build for a computer has no ads (`is_ready` is always false).

## Your own ads

Until you say otherwise every ad is one of Google's **test ads**. To earn money:

1. Make an account at [AdMob](https://admob.google.com), add your app and an ad unit for each kind.
2. The **app** id (with `~`) goes into the game's `Prism.toml`:

   ```toml
   [export.android.meta_data]
   "com.google.android.gms.ads.APPLICATION_ID" = "ca-app-pub-…~…"
   ```

3. The **unit** ids (with `/`) go into a script, before `prepare`:

   ```gobo
   ads::set_unit("rewarded", "android", "ca-app-pub-…/…")
   ```

4. In AdMob, "Privacy & messaging", make the consent message for Europe. Without it `start` finds no form and European players
   may get no ads. When `ads::has_privacy_choices()`, the settings screen must have an entry that calls
   `ads::show_privacy_choices()`. To see the form in the emulator, call `ads::pretend_europe()` before `start`.

**Never click your own real ads**: Google closes accounts for it. Debug builds always use test ads; for a release build that only
testers have, `ads::set_test(true)`.

A game for children must say so before `start`: `ads::set_audience("child")` (and `ads::set_rating("G")`).

In the Play Store's form, say that the app has ads and that it uses the advertising id.
