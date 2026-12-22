# prism.market

Prices that come from somewhere and say so. A craft says what a thing is worth clean (days of life); the market turns that into what a buyer pays or a counter asks today, and writes every reason.

## The book

One JSON per kind, handed to `Market::load` (Pavio: `assets/data/market/{goods,towns,shops}.json`). A book with a mistake is refused (`Market::check` says what and where).

- `goods`: an id, a name, a class (`basic`, `craft`, `service`), the trade it belongs to, the clean value and the names of the items of the game that are this good.
- `towns`: where the place table, the need table (a number per weekday) and the facts that move the need live (`rain` raises the soup, `hunted` the meat, `harvest` the vegetables).
- `buyers` (`shops.json`): who buys what, with a **purse** of days of life per day, and what each wants (`pay` factor, whether it is taxed). The Market scale buys any basic good at 40%.
- `counters`: what is sold, at what price, with a stock (`cap`) that comes back each day (`restock`).

## A quote

`clean x quality (0.7-1.4) x name or mark (0.85-1.25) x saturation (-8% per unit the buyer already holds) x need (0.8-1.6) x place`, never under 0.35 of the clean value, never more than the purse that is left. The buyer eats a quarter of his stock a day. On a quote sale the town takes 5% and 5% is burned; orders, work, tips and services are `agreed` and pay no tax. The reasons are in `Quote.reasons` (`market::reasons_text`).

## Gobo module `market`

Reading: `quote`, `ask`, `stock`, `purse_left`, `wants`, `sells`, `says`, `why_not`, `reasons`, `seen_*`. Doing: `sell`, `take`, `give_back`, `agreed`. The game says the day (`day`) and the facts (`fact`, `fact_add`) and the marks (`set_mark`). All of the state is kept in the game's save (`mkt.*`). See `scripts/host.goboi`.

The game moves the days of life (it owns the life and the floor): Pavio's `src/shop.rs` does it with the `shop` module (`buy`, `sell`, `fee`, `agreed`).

Tests: `cargo test -p prism_market` (the rules, with a plain map for a save).
