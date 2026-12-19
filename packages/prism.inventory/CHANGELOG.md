# Changelog

## Unreleased
- `inventory::speed_felt(felt)`: the walking pace with the load seen by a back that feels it `felt` times (below 1 for a strong back); `speed()` is `speed_felt(1.0)`.
- `inventory::wear(item)`: how worn the most worn piece of an item is (0 as new, 1 about to break), for what shows its wear in use (a scroll).

## 1.1.0
- Worn things: `Worn` places on the body (head, chest, arms, legs), one thing in each, `wear` and `gear` in the item data, access times, saved with the bag.

## 1.0.0
- Items as data assets (`*.item.data.ron`), the `Inventory` resource and its rules (shaped grids, strap slots, stacks, weight, wear, access times, the rolled hide), the `inventory` Gobo module and the plugin that loads the items folder and keeps the save text.
