# Halflight — design brief and API brainstorm (draft, 2026-12-14)

Small, original 3D action-puzzle, built entirely with Studio, Gobo and plugins. It is the acceptance test for "Studio 1.0" and the first real client of the plugin APIs. Volley stays the 2D/shmup dogfood.

## Pillars
- **Light is the only verb.** You carry a prism. White light goes in, coloured beams come out. Beams open doors, wake crystals, and burn shades.
- **Readable puzzles.** Each room fits on one screen. Every element shows its state through colour.
- **Painted world, luminous light.** The halls look like a watercolour. The light is the only thing that glows.

## Decisions (user + recommendations)
1. **Combat: puzzle-first, with no separate weapon.** Shades are threats you defeat by routing or holding light on them. Holding the beam costs "prism heat" (a short overheat), so there is tension without a combat system.
2. **Camera: fixed isometric angle that follows the player, framed per room.** Each room fits the view; a short pan plays between rooms. There is no rotation, so puzzles stay readable.
3. **Look: watercolour.**
   - Painterly materials: pigment noise, edge darkening, paper texture.
   - Post stack: Kuwahara/painterly filter, edge-darkening outline, paper grain, slight colour bleed, vignette.
   - Light beams and crystals are emissive and bloomed, and they cut through the paint.
   - Fallback if watercolour fails the spike: low-poly stylised with emissive + bloom.
4. **Scope: start small.**
   - Vertical slice: 1 room.
   - Then 3 rooms, no boss.
   - The boss and 5 rooms come only if the slice is fun.
5. **Start now.** Write this brief and run a technical spike (H0) next, so the beam and look requirements shape the physics plugin API (K4) and the Prism asks.

## Core mechanics
- **Prism (player):** the player aims a white beam. Passing it through a prism splits it into R, G and B. Mixing beams gives secondary colours, for example R+G=Y.
- **Mirrors and prisms in rooms:** rotate them in 45° steps, or freely, to route beams. Some can be pushed.
- **Receptors (crystals, doors):** each needs a colour; some need two colours at once. They hold state while lit and decay when unlit.
- **Shades:** creep through dark areas and avoid light. A beam damages them; area light repels them. They path around lit zones.
- **Dark and light zones:** lit areas are safe. The darkness comes from Prism lighting and is real.

## Vertical slice — Room 1, "The Split"
- **Start:** one torch-lit entry, a locked red door, a mirror, a prism pedestal, and a shade spawning from a dark corner.
- **Goal:** route the beam through the prism, aim the red component at the door's crystal, and keep the shade away with the green beam.
- **Length:** about 2 minutes. It exercises every pillar once.

## Rooms after the slice (3-room cut)
2. **"Two Keys":** a door that needs Y = R+G, with two mirrors.
3. **"Hunt":** shades escort a moving crystal, and you must keep light on it while it travels.

## What it needs → features, plugins and APIs (brainstorm)
| Need | Feature/plugin | API to design |
|---|---|---|
| Beam bounce/refract | physics plugin (Rapier) queries | `rapier::raycast(origin, dir, max, filter) -> Hit{entity, point, normal}`; recursive beam solver in Gobo; collision layers for "optical" surfaces |
| Optical surfaces | game components | `Mirror`, `Prism{split}`, `Receptor{needs: [Color]}`, `Absorber` as reflected Rust types or Gobo data |
| Beam visuals | Prism VFX + material graph | a beam mesh/ribbon from a list of points, updated each frame (a `vfx::` or `draw::ribbon` API); emissive per colour; impact VFX at hits |
| Watercolour look | Prism post + material graphs | post-process stack as assets (`.post.ron`?); painterly surface graph; per-camera post config from the scene |
| Darkness / lit zones | Prism lighting | query "is point lit?" (`light::lit_at(p) -> f32`), or approximate it with beam and light volumes in Gobo |
| Shade AI | navmesh plugin + Gobo coroutines | `nav::path(from, to, avoid: cost_fn)`; dynamic costs for lit zones |
| Player move + push | Rapier character controller | `rapier::move_and_slide`; kinematic pushables |
| Rotate mirrors | input + interaction | `interact::` (focus nearest, prompt UI) — maybe a small plugin |
| Room framing camera | `camera::` | `camera::frame(bounds, ease)`; room triggers via rapier sensors and `@on(enter_sensor)` |
| Puzzle state, checkpoints | `state`, `save` | `Room(n)` state, per-room solved flags |
| Heat meter, prompts | UI editor | HUD `.ui.ron` with bindings |
| Audio | `audio::` | hum per beam colour, a chord when a receptor wakes |

## H0 technical spike (next)
1. Beam solver in Gobo, bouncing off mirrors and splitting at a prism. Use Bevy mesh raycast if Rapier isn't ready; record which raycast API shape felt right.
2. Beam rendering: an emissive ribbon plus impact VFX.
3. Watercolour post stack prototype in Prism: Kuwahara, edges and paper. Measure the cost at 1080p.
4. Lit-zone query prototype.
5. Output: the list of API decisions for K4 (Rapier), the Prism asks (post stack as asset, ribbon VFX, lit query), and a go/no-go on watercolour.
