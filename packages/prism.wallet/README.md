# Wallet

What the player earns in the game, and what they get for it. Everything is in the save by itself.

```gobo
use wallet

@on(enter(Screen::Title))
fn begin() {
    wallet::price("hat_red", "coins", 250)
    wallet::price("boots", "coins", 100)
    wallet::steps("boots", 5, 1.5)            // five steps: 100, 150, 225, 338, 506
}

fn won(points: int) { wallet::earn("coins", points / 10) }

fn tapped_hat() {
    if wallet::owns("hat_red") or wallet::buy("hat_red") { wallet::wear("head", "hat_red") }
}

fn speed() -> float { 4.0 + 0.5 * (wallet::level("boots") as float) }
```

| Function | |
|---|---|
| `earn(coin, n)` | more of it. The name is yours: `"coins"`, `"gems"`; each is counted by itself |
| `has(coin)` | how many |
| `pay(coin, n)` | false when there is not enough: then nothing is taken |
| `price(thing, coin, n)` | what a thing costs. Say it at each start: prices are not in the save |
| `steps(thing, most, times)` | it can be bought so many times, each time at `times` the price before |
| `cost(thing)` | what it costs now; 0 when there is nothing more to buy |
| `can_buy(thing)`, `buy(thing)` | is there enough and is it not yet owned; pays and gives it |
| `give(thing)` | a present: without paying |
| `owns(thing)`, `level(thing)` | bought at all; how many times |
| `wear(place, thing)`, `worn(place)` | what the player has on, `""` for nothing. Only what is owned can be worn; `wear(place, "")` takes it off |
| `short(n)` | `950`, `1.2K`, `34.5M`: never more than the player has |

**This is money inside the game.** For real money there is `prism.store`; when a pack of coins was bought there, `earn` them here. The save is a file on the player's
device, and whoever wants to can change it: do not let anything depend on it that other players can see.
