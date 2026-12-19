# prism.cooking

Cooking as heat going through food, slice by slice. A runtime package without a screen: the game draws the kitchen and turns the player's hands into `Stove` and `Piece` calls.

* `Kind` / `Ingredient`: what a piece is made of (water, sugars, savour, how it softens).
* `Piece`: a flat piece cut from an ingredient, eight layers deep. Heat conducts through the layers, water leaves, a crust forms on the face that touches the plate, the middle softens.
* `Stove`: firewood burns into fire, fire heats the plate (hotter in the middle) and the pot of water; oil, steam, smoke, salt, the stock the pot builds from what boils in it. `Stove::pull` slides the plate off the fire.
* `taste`: what a mouth finds in a piece (how done the inside is, how brown, how soft, how juicy).
* `dish`: what a plate or a pot of stew is worth, with the notes a cook would say.
* `cut`: splits a piece along a line, keeping every bit of food.

Time is in seconds; the game may run it faster than the clock.
