# prism.trades

How a character enters a trade and grows in it. A runtime package: the crate keeps the book of trades (read from a JSON of the game), the saved state in the profile (`trade.<id>.*`) and the queues of the screen; the Gobo module `trades` is what scripts use; `scripts/trades_ui.gobo` draws the master's voice and the feedback line.

## The data (`assets/data/trades.json` of the game)

```json
{ "trades": [ { "id": "blacksmith", "name": "Blacksmith",
    "master": { "name": "Pedoa", "key": "smith", "place": "the smithy", "exists": true,
                "notice_event": "forge_work", "notice_count": 6, "how": "the player forges alone",
                "watch": "...", "offer": "...", "ask": "...", "teach": "..." } } ],
  "gestures": [ { "trade": "blacksmith", "id": "heat", "name": "Colour of the iron", "right": "...", "master_right": "...",
                  "mistakes": [ { "id": "cold_strike", "said": "...", "master": "..." } ] } ],
  "techniques": [ { "id": "hammer_blow", "trade": "blacksmith", "name": "...", "text": "...", "icon": "...",
                    "kind": "active", "side": "fight", "post": "spark", "unlock": "spark",
                    "cost": 30, "cost_kind": "breath", "cooldown": 8, "numbers": { "damage": 2.2 } } ] }
```

A trade adds its master, its gestures and its techniques as data; nothing else changes. `unlock` is `spark` (when the master takes the player in), `rank:N`, `event:name` (an experience the game reports) or `direction` (a choice the game has no system for yet: `trades::grant`).

## Use

```gobo
trades::event("blacksmith", "forge_work")    // the game says what the player did; at the count of the table the master notices, comments and offers
let said = trades::talk("blacksmith")        // the player speaks to the master: the offer is answered, or the trade is asked for
trades::set_rank("blacksmith", rank)          // the game's own rank (what a rank asks is its business); the techniques of the rank are learned
trades::measure("blacksmith", "heat", "cold_strike", "")   // a measured gesture: feedback in words; the master comments a mistake once
trades::measure("blacksmith", "heat", "", "")              // right: after a comment the master says so once and stops commenting this gesture
if trades::known("hardy_arm") { ... }       // a passive does its work where the game asks for it
trades_ui::show_voice("voice", "voice_who", "voice_line")   // every frame
```

Rust code reports a gesture with `TradeBook::report(trade, gesture, mistake, said)`; a system applies it to the save. `TradeBook::take_learned()` gives the techniques learned since the last call so the game can put them in its character (the active ones go to the key slots).
