# Changelog

## Unreleased
- `lay` (`Lay`, `Laid`, `Gave`, `Bar::laid`, `Bar::touching`, `Bar::hit_laid`, `Bar::bend_laid`): a piece laid any way about its length and tipped rests on the lower hull of its corners over the anvil face (a bent piece is a bridge); a blow works the section as flat or on edge by the roll, presses the curl where it touches, and bends it where it does not (between two supports a 3-point bend that straightens the convex side, a free tip bends down); a bar nearly upright is upset. Metal is conserved.
- `Bar::hit_blow_on_edge` and `Bar::edge_firm`: a bar rolled onto its edge is narrowed and thickened by the same hammer that spreads and thins it lying flat; the iron's heat colours are deeper (dull red, cherry, orange, yellow).

## 0.2.0
- Pieces with a real eye (`Shape::Axe`, `Hammer`; the eye caps in `Bar::punch` are wider so a sturdy haft fits), a spear head (`Shape::Spear`) and a chisel (`Shape::Chisel`).
- `wood`: a haft carved by hand from a block (`Wood`, `Tool`, `stroke`, three species); cuts are made by distance travelled, so the result does not depend on the frame rate.
- `fit`: the head on its haft (`fit_eye`, `fit_tang`, `tang_of`, `blow`, `finish`): the wedge, the test blows on a dummy, a haft that splits, and the stats of head + haft + fit.
- `repair`: a worn or broken piece rebuilt as a bar (`worn_bar`), mended by hand and judged (`assess`: wear left, durability kept).
- `skill`: the smith's level and body help and never gate (`Skill`: steadier hand, cold-iron tolerance, small quality bonus; Strength a harder blow, Dexterity a finer aim).

## 0.1.0
- First version: the bar, the judge, the drawing, the `Forge` resource and the `smith` module.
