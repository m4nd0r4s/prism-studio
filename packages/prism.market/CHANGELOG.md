# Changelog

## Unreleased
- `Market::shut` / `reopen` / `shut_reason` and `market::shut` / `reopen` / `shut_reason`: a buyer or a counter that is shut for some days gives its reason (`why_not`) and neither buys nor sells (a broken gate shuts the market, pavio-jogo-rra.11). `Market::hold_back` / `held_back` / `release` and `market::hold_back` / `held_back` / `release`: units of a good a game keeps off the shelf for some days, that the restock does not fill (the tavern's beds the hurt lie in, pavio-jogo-rra.14).
- `FactRule.per` / `cap`: a need that moves with the value of a fact (each unit adds `per`, up to `cap` units; `{n}` in the reason is the units counted): a keeper that pays more for each place a sheet shows that his archive does not have (pavio-jogo-81e.2).
- `Buyer.hidden`: a buyer the town does not see (a hidden stall of `prism.secrets`): the town takes no share of what he pays, the flame still burns its 5% (pavio-jogo-81e.1).
- `Market::set_news_age` / `news_age` and `market::set_news_age` / `news_age`: the news of a town can be old (a peddler brings what a town paid when he left it): its weekday table is read that many days back, no fact counts, and the quote says so in its reasons (pavio-jogo-ssu.1).

## 0.1.0
- First version: the book (goods with a clean value, towns with a need table and facts, buyers with a purse a day, counters with stock), `Market::quote_sell` / `sell` / `ask` / `take`, the Market scale, the 5% + 5% tax on quote sales, the 10-days-of-life floor (kept by the game), facts (`rain`, `harvest`, `hunted`), the marks of a trade (doubted, new, known, sought), the last price seen, and the Gobo module `market`.
- Pavio (pavio-jogo-5zg.1): bakery bed and bread, Bram, Ysolde, Ismar, Doran, Orsa, the tavern bard, the smith, the tailor, the archive shelves, saplings, recipe sheets and plates all go by quote.
