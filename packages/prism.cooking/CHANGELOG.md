# Changelog

## 0.3.0
- A lid for the pot: it keeps the heat and the water in, and lets the foam of a hard boil rise (`Stove::put_lid`, `foam`, `froth`). A pot that froths over boils over: it loses a part of its water and stock, half puts out the fire (`boiled_over`, `spilled`).
- The ladle and the sieve: `skim` takes the foam off, `ladle_out` lifts a ladle of broth with its taste and `ladle_back` returns it, `strain` lifts every piece out of the pot and leaves the broth.
- Stew meat goes from just right (about 11-13 minutes at the boil) to overdone (about 14) and falling apart (15) much sooner than before.

## 0.2.0
- Eighteen kinds of food (dark meat, a moth leg, fish, fungus meat, garlic, turnip, cabbage, pumpkin, fava beans, an egg, wild fruit, dough and a bone) with their own shapes, and flesh judged by the heat of its middle (fish done sooner, dark meat later).
- A piece carries the quality of its ingredient, how far dough has risen (`rise`) and how much smoke it has taken.
- More of the kitchen: a grill and a spit over their own coals (the spit turns with a crank), a clay oven that heats slowly and keeps its heat, a smoker with green chips, a pan that is fouled by what burns on it (`scrub` cleans it), a pot that can be bigger or lose its heat faster.
- Bones give the broth its depth.

## 0.1.0
- First version: ingredients, pieces (eight layers each), cutting, the stove (firewood, fire, hot plate that can be pulled off the fire, oil, pot with water and stock), the taste and the dish judge.
