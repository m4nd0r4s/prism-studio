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

## H0 technical spike — DONE (2026-12-14, bead nq1.149)
Full report: `~/dev/.personal/halflight/docs/h0-report.md` (repo `~/dev/.personal/halflight`, commits `ba0ca5c`, `5eb8cfa`; screenshots in `docs/img/`).

**Verdict: all four risks are answered, and the watercolour look is a GO** (technically; the look still needs an art pass, slice H1.1).

1. **Beam solver in Gobo** — works. Mirrors, a prism split (R/G/B at ±24°), receptors that need a colour, absorbers and a bounce cap. Solve is 0.06–0.10 ms per frame (cap 8 and cap 40 stress rooms); one `MeshRayCast` cast costs about 6 µs. Bevy `MeshRayCast` is enough for the slice (needs the `mesh_picking` feature; backfaces culled).
2. **Beam visuals** — an additive HDR ribbon rebuilt every frame plus a Prism particle module for impacts. R+G blends to yellow by additive blending. Missing in Prism: see asks nq1.150–.158.
3. **Watercolour** — painterly (Kuwahara) + edges + paper post stack, with a luminance bypass so beams and crystals stay luminous through bloom. GPU cost of the whole stack at 1080p is about 1.6–2.0 ms (derived from 4K and 8K differentials, because 1080p is CPU-bound); Kuwahara dominates. Fallback (post off + bloom) is one env switch. No separate low-poly material set was built.
4. **Lit-zone query** — `rig::lit(p)` in Gobo (torch falloff + beam reach term) is enough; the shade steers away from light at 0.016 ms per shade per frame.

**K4 (Rapier) API decisions:** `rapier::raycast` / `raycast_all` return `Hit?` / `[Hit]` (entity, point, normal facing the ray, dist, front, tag), with `Filter{groups, exclude, sensors}`, a `solid` flag and a limit; `shapecast` and `overlap`; sensors with `@on(enter_sensor/exit_sensor)` and `sensed()`; a named layers asset that generates a `Layer` enum; `move_and_slide` returning `Move{moved, grounded, hit}`. Baseline to beat: 6 µs per cast. Also appended to nq1.145.

**Beads:** Prism asks nq1.150–.158, Studio gaps nq1.159–.161, Gobo gaps gobo-cm1, gobo-rsf, gobo-dli, gobo-2wm, gobo-470, vertical-slice list nq1.24.1–.7 (H1.1–H1.7).

## Prefab files (F2)

Halflight's 13 prefabs (`assets/prefabs/*.prefab.ron`: absorber, beam_seg, filter, kit_arch, kit_floor, kit_pillar, kit_wall, mirror, player, prism, receptor, shade, torch) are the Studio's prefab asset type; the rooms, the menu and `scripts/director.gobo` / `emitter.gobo` name them by those paths.
