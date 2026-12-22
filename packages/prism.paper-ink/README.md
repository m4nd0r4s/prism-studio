# prism.paper-ink

What a hand puts on paper and what the paper keeps.

- **Two skills**, the hand (the letters) and the art (drawings and decorations), each from 0 to 1 and both starting at 0.2. `paperink::train` grows one with an effort, slowly and more slowly the better it is; `paperink::spill` gives the art a quarter of what the hand gained and never the other way round; `paperink::effect` makes a skill from an attribute (35%) and a proficiency (65%).
- **What leaves the hand.** A page written by the owner is always whole. When it is given, sold or copied it keeps only `paperink::legible_share(hand, copies, days)` of what it said: less with a poor hand, with every copy of a copy and with age. `paperink::lost_parts`, `paperink::is_lost` and `paperink::blot` say which parts are gone (the same seed loses the same ones).
- **Worth.** `paperink::value_factor(hand, art)` is what a page fetches against a plain one.

A runtime package: the Rust module `paperink` is pure arithmetic; `scripts/paper_ink.gobo` keeps the two skills in the save (`notebook.handwriting`, `notebook.art`, the keys the notebook reads) and has the helpers a game calls when somebody writes or draws.

```gobo
use pkg::prism_paper_ink::paper_ink

paper_ink::wrote(0.5)                       // a page was written: the hand grows, the art a little with it
paper_ink::drew(0.5)                        // a drawing was made: the art alone
let said = paper_ink::read_by_other(text, hand, 1, 0.0, seed)   // the text as a stranger reads it
```
