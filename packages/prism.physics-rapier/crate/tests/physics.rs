//! The package in a headless world: the `rapier::` queries against a known scene, sensor and
//! collision events reaching a Gobo behaviour, and the character mover. Every test is a Gobo
//! `@test coro fn` (see `bevy_gobo::WorldTests`): the script is what a game would write.
use bevy::prelude::*;
use bevy_gobo::GoboWorld;
use bevy_gobo::testing::WorldTests;
use prism_physics_rapier::*;
use std::time::Duration;

fn world_tests(src: &str) -> WorldTests {
    WorldTests::new(src)
        .register(|app| {
            app.add_plugins((MinimalPlugins, TransformPlugin));
            // a frame is 1/64 s of game time, whatever the wall clock says, and the step is fixed
            app.insert_resource(bevy::time::TimeUpdateStrategy::ManualDuration(
                Duration::from_secs_f64(1.0 / 64.0),
            ));
            app.insert_resource(bevy_rapier3d::prelude::TimestepMode::Fixed {
                dt: 1.0 / 64.0,
                substeps: 1,
            });
            app.insert_resource(RapierLayers {
                names: vec!["Default".into(), "Solid".into(), "Optical".into()],
                ..Default::default()
            });
            app.add_plugins(PrismPackagePlugin);
        })
        .populate(scene)
}

fn spawn(app: &mut App, name: &str, at: Vec3, body: BodyKind, collider: Collider) -> Entity {
    app.world_mut()
        .spawn((
            Name::new(name.to_string()),
            Transform::from_translation(at),
            RapierBody {
                kind: body,
                ..default()
            },
            collider,
        ))
        .id()
}

/// A known scene: a wall (a box, its faces at x = 4.5 and 5.5) on layer `Optical`, a ball of
/// radius 1 at x = 10 on layer `Solid`, a sensor box at (0, 0, 10) and a floor whose top is y = 0.
fn scene(app: &mut App) {
    let wall = spawn(
        app,
        "wall",
        Vec3::new(5.0, 0.0, 0.0),
        BodyKind::Fixed,
        Collider {
            shape: ColliderShape::Cuboid {
                half_extents: Vec3::new(0.5, 2.0, 2.0),
            },
            tag: 7,
            ..default()
        },
    );
    app.world_mut().entity_mut(wall).insert(RapierGroups {
        member_of: vec!["Optical".into()],
        collides_with: vec![],
    });
    let ball = spawn(
        app,
        "ball",
        Vec3::new(10.0, 0.0, 0.0),
        BodyKind::Fixed,
        Collider {
            shape: ColliderShape::Ball { radius: 1.0 },
            tag: 9,
            ..default()
        },
    );
    app.world_mut().entity_mut(ball).insert(RapierGroups {
        member_of: vec!["Solid".into()],
        collides_with: vec![],
    });
    spawn(
        app,
        "zone",
        Vec3::new(0.0, 0.0, 10.0),
        BodyKind::Fixed,
        Collider {
            shape: ColliderShape::Cuboid {
                half_extents: Vec3::splat(1.0),
            },
            sensor: true,
            ..default()
        },
    );
    spawn(
        app,
        "floor",
        Vec3::new(0.0, -0.5, -10.0),
        BodyKind::Fixed,
        Collider {
            shape: ColliderShape::Cuboid {
                half_extents: Vec3::new(20.0, 0.5, 5.0),
            },
            ..default()
        },
    );
}

fn run(body: &str) {
    let src = format!("{PRELUDE}{body}");
    let results = world_tests(&src)
        .populate(extra)
        .populate(watch_the_zone)
        .run(None)
        .expect("the script loads");
    assert!(!results.is_empty(), "the script has tests");
    for r in &results {
        assert!(
            r.passed,
            "{}: {:?} (line {:?})",
            r.name, r.message, r.location
        );
    }
}

const PRELUDE: &str = r#"use rapier
use rapier::{Filter, Hit, Layer, Shape, Move, EnterSensor, ExitSensor}
use bevy::Transform
use math::Vec3
use ecs::Entity
use time::{wait, wait_frames}
use editor::@test
use entity

fn pos(e: Entity) -> Vec3 {
    if let Some(t) = e.get<Transform>() { return t.translation }
    return Vec3::new(0.0, 0.0, 0.0)
}

"#;

/// The sensor of the known scene gets the script's `Zone` behaviour, when the script has one.
fn watch_the_zone(app: &mut App) {
    let zone = {
        let w = app.world_mut();
        let mut q = w.query::<(Entity, &Name)>();
        q.iter(w)
            .find(|(_, n)| n.as_str() == "zone")
            .map(|(e, _)| e)
    };
    if let Some(z) = zone {
        let _ = app.world_mut().add_behaviour(z, "Zone", None);
    }
}

/// Things the movement tests need on top of the known scene: a probe flying through the sensor,
/// one resting inside it, a falling ball, and a character.
fn extra(app: &mut App) {
    let probe = spawn(
        app,
        "probe",
        Vec3::new(0.0, 0.0, 5.0),
        BodyKind::Dynamic,
        Collider {
            shape: ColliderShape::Ball { radius: 0.25 },
            ..default()
        },
    );
    app.world_mut().entity_mut(probe).insert((
        RapierBody {
            kind: BodyKind::Dynamic,
            gravity_scale: 0.0,
            ..default()
        },
        RapierVelocity {
            linear: Vec3::new(0.0, 0.0, 5.0),
            angular: Vec3::ZERO,
        },
    ));
    spawn(
        app,
        "sitter",
        Vec3::new(0.8, 0.0, 10.0),
        BodyKind::Kinematic,
        Collider {
            shape: ColliderShape::Ball { radius: 0.2 },
            ..default()
        },
    );
    spawn(
        app,
        "faller",
        Vec3::new(2.0, 5.0, -10.0),
        BodyKind::Dynamic,
        Collider {
            shape: ColliderShape::Ball { radius: 1.0 },
            ..default()
        },
    );
    let hero = spawn(
        app,
        "hero",
        Vec3::new(-8.0, 1.0, -10.0),
        BodyKind::Kinematic,
        Collider {
            shape: ColliderShape::Capsule {
                half_height: 0.5,
                radius: 0.4,
            },
            ..default()
        },
    );
    app.world_mut()
        .entity_mut(hero)
        .insert(KinematicCharacterController::default());
    spawn(
        app,
        "hero_wall",
        Vec3::new(0.0, 1.0, -10.0),
        BodyKind::Fixed,
        Collider {
            shape: ColliderShape::Cuboid {
                half_extents: Vec3::new(0.5, 2.0, 5.0),
            },
            ..default()
        },
    );
}

#[test]
fn raycast_finds_the_nearest_surface_with_the_right_numbers() {
    run(r#"
@test coro fn the_ray_hits_the_wall() {
    wait(0.2)
    let h = rapier::raycast(Vec3::new(0.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0), 50.0, Filter {})
    if let Some(hit) = h {
        assert(hit.entity == entity::named("wall"), "the wall is the nearest")
        assert(math::abs(hit.dist - 4.5) < 0.001, "the near face is at 4.5")
        assert(math::abs(hit.point.x - 4.5) < 0.001, "the point is on the face")
        assert(hit.normal.x < -0.99, "the normal faces the ray")
        assert(hit.front, "it hit the front")
        assert(hit.tag == 7, "the tag of the wall")
    } else {
        assert(false, "the ray should hit the wall")
    }
}

@test coro fn a_ray_that_stops_short_or_misses_is_none() {
    wait(0.2)
    let short = rapier::raycast(Vec3::new(0.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0), 3.0, Filter {})
    assert(short.is_none(), "too short")
    let up = rapier::raycast(Vec3::new(0.0, 0.5, 0.0), Vec3::new(0.0, 1.0, 0.0), 50.0, Filter {})
    assert(up.is_none(), "nothing above")
}

@test coro fn all_hits_come_nearest_first_and_the_limit_cuts() {
    wait(0.2)
    let all = rapier::raycast_all(Vec3::new(0.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0), 50.0, Filter {}, 10)
    assert(all.len() == 2, "the wall and the ball")
    assert(all[0].entity == entity::named("wall"), "the wall first")
    assert(all[1].entity == entity::named("ball"), "the ball second")
    assert(math::abs(all[1].dist - 9.0) < 0.001, "the ball's near side is at 9")
    let one = rapier::raycast_all(Vec3::new(0.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0), 50.0, Filter {}, 1)
    assert(one.len() == 1, "limit 1")
}

@test coro fn layers_exclude_and_sensors_filter_what_a_ray_sees() {
    wait(0.2)
    let o = Vec3::new(0.0, 0.0, 0.0)
    let x = Vec3::new(1.0, 0.0, 0.0)
    let solid = rapier::raycast(o, x, 50.0, Filter { groups: [Layer::Solid] })
    if let Some(h) = solid { assert(h.entity == entity::named("ball"), "only the Solid layer: the ball") } else { assert(false, "ball expected") }
    let optical = rapier::raycast(o, x, 50.0, Filter { groups: [Layer::Optical] })
    if let Some(h) = optical { assert(h.entity == entity::named("wall"), "Optical: the wall") } else { assert(false, "wall expected") }
    let skip = rapier::raycast(o, x, 50.0, Filter { exclude: Some(entity::named("wall")) })
    if let Some(h) = skip { assert(h.entity == entity::named("ball"), "the wall excluded: the ball") } else { assert(false, "ball expected") }
    let z = Vec3::new(0.0, 0.0, 1.0)
    let high = Vec3::new(0.0, 0.5, 0.0)
    let through = rapier::raycast(high, z, 50.0, Filter {})
    assert(through.is_none(), "a sensor does not stop a ray")
    let stopped = rapier::raycast(high, z, 50.0, Filter { sensors: true })
    if let Some(h) = stopped { assert(h.entity == entity::named("zone"), "unless asked") } else { assert(false, "zone expected") }
}

@test coro fn a_ray_from_inside_hits_the_far_side_or_at_zero_when_solid() {
    wait(0.2)
    let inside = Vec3::new(5.0, 0.0, 0.0)
    let x = Vec3::new(1.0, 0.0, 0.0)
    let out = rapier::raycast(inside, x, 50.0, Filter {})
    if let Some(h) = out {
        assert(math::abs(h.dist - 0.5) < 0.001, "the far face is 0.5 away")
        assert(not h.front, "it came from inside")
        assert(h.normal.x < -0.99, "the normal still faces the ray")
    } else { assert(false, "the far face") }
    let solid = rapier::raycast(inside, x, 50.0, Filter { solid: true })
    if let Some(h) = solid { assert(h.dist < 0.001, "a solid ray starting inside hits at 0") } else { assert(false, "solid hit") }
}

@test coro fn shapecast_and_overlap() {
    wait(0.2)
    let h = rapier::shapecast(Shape::Ball(0.5), Vec3::new(0.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0), 50.0, Filter {})
    if let Some(hit) = h {
        assert(hit.entity == entity::named("wall"), "the sphere meets the wall")
        assert(math::abs(hit.dist - 4.0) < 0.01, "its surface touches at 4.0")
    } else { assert(false, "the sphere should hit") }
    let near = rapier::overlap(Shape::Ball(1.5), Vec3::new(5.0, 0.0, 0.0), Filter {})
    assert(near.len() == 1, "only the wall is there")
    assert(near[0] == entity::named("wall"), "the wall")
    let none = rapier::overlap(Shape::Cuboid(Vec3::new(0.5, 0.5, 0.5)), Vec3::new(-5.0, 10.0, 0.0), Filter {})
    assert(none.len() == 0, "nothing up there")
}
"#);
}

#[test]
fn sensors_tell_who_comes_in_and_goes_out() {
    run(r#"
use ecs::{res, @behaviour, @on, @resource}

@resource struct Seen { entered: int = 0, exited: int = 0, last: int = 0 }

@behaviour struct Zone { }
impl Zone {
    @on(event) fn entered(var self, e: EnterSensor) {
        var s = res<mut Seen>()
        s.entered += 1
    }
    @on(event) fn exited(var self, e: ExitSensor) {
        var s = res<mut Seen>()
        s.exited += 1
    }
}

@test coro fn the_probe_flies_through_the_zone() {
    wait(0.1)
    let zone = entity::named("zone")
    wait(2.0)
    let s = res<Seen>()
    assert(s.entered >= 1, "an enter event arrived")
    assert(s.exited >= 1, "an exit event arrived")
    assert(s.entered == s.exited + rapier::sensed(zone).len(), "enter and exit balance with who is inside")
}

@test coro fn sensed_lists_what_is_inside_now() {
    wait(0.2)
    let inside = rapier::sensed(entity::named("zone"))
    assert(inside.len() == 1, "only the sitter is inside")
    assert(inside[0] == entity::named("sitter"), "the sitter")
}
"#);
}

#[test]
fn bodies_fall_get_pushed_and_the_world_can_be_set() {
    run(r#"
@test coro fn a_dynamic_ball_falls_and_rests_on_the_floor() {
    wait(3.0)
    let y = pos(entity::named("faller")).y
    assert(math::abs(y - 1.0) < 0.05, "it rests on the floor, its centre one radius up")
    assert(rapier::gravity().y < -9.0, "gravity is on by default")
}

@test coro fn an_impulse_changes_the_velocity_and_the_velocity_can_be_set() {
    wait(0.1)
    let p = entity::named("probe")
    rapier::set_velocity(p, Vec3::new(0.0, 0.0, 0.0))
    rapier::apply_impulse(p, Vec3::new(1.0, 0.0, 0.0))
    wait(0.1)
    assert(rapier::velocity(p).x > 0.5, "the push moved it")
    rapier::set_gravity(Vec3::new(0.0, 0.0, 0.0))
    assert(rapier::gravity().y == 0.0, "gravity can be turned off")
}
"#);
}

#[test]
fn the_character_slides_stops_at_walls_and_knows_the_ground() {
    run(r#"
@test coro fn the_hero_lands_and_is_grounded() {
    wait(0.2)
    let hero = entity::named("hero")
    var grounded = false
    for i in math::range(30) {
        let m = rapier::move_and_slide(hero, Vec3::new(0.0, -6.0, 0.0), 1.0 / 64.0)
        grounded = m.grounded
        wait_frames(1)
    }
    assert(grounded, "standing on the floor")
    let y = pos(hero).y
    assert(math::abs(y - 0.9) < 0.05, "the capsule rests on the floor: half height 0.5 + radius 0.4")
}

@test coro fn the_hero_walks_into_a_wall_and_stops() {
    wait(0.2)
    let hero = entity::named("hero")
    var last = rapier::move_and_slide(hero, Vec3::new(0.0, -3.0, 0.0), 1.0 / 64.0)
    for i in math::range(200) {
        last = rapier::move_and_slide(hero, Vec3::new(6.0, -3.0, 0.0), 1.0 / 64.0)
        wait_frames(1)
    }
    let x = pos(hero).x
    assert(x < -0.8 and x > -1.1, "it stops at the wall: -0.5 minus the radius and the offset")
    assert(last.grounded, "it still stands on the floor")
    if let Some(h) = last.hit { assert(h == entity::named("hero_wall"), "it ran into the wall") } else { assert(false, "a hit is reported") }
}
"#);
}

/// What one `rapier::raycast` costs: the host call (arguments, query, the `Hit` built) and the whole
/// of it from a script. H0's number to beat was 6 us per `optics::cast` on Bevy's `MeshRayCast`
/// with about 15 meshes. Run `cargo test --release -- --nocapture raycast_cost` to read it.
#[test]
fn raycast_cost() {
    prism_physics_rapier::api::enable_stats(true);
    let script = r#"
@test coro fn casts() {
    wait(0.2)
    var hits = 0
    for round in math::range(40) {
        for i in math::range(500) {
            let h = rapier::raycast(Vec3::new(0.0, 0.0, 0.0), Vec3::new(1.0, 0.0, 0.0), 50.0, Filter {})
            if let Some(x) = h { hits += 1 }
        }
        wait_frames(1)
    }
    assert(hits == 20000, "every cast hit the wall")
}
"#;
    let src = format!("{PRELUDE}{script}");
    let started = std::time::Instant::now();
    let results = world_tests(&src)
        .populate(extra)
        // about the size of H0's room: ~15 more colliders in the scene
        .populate(|app| {
            for i in 0..16 {
                let at = Vec3::new(-20.0 + 2.5 * i as f32, 0.0, 20.0 + (i % 3) as f32);
                spawn(
                    app,
                    &format!("crate{i}"),
                    at,
                    BodyKind::Fixed,
                    Collider::default(),
                );
            }
        })
        .run(None)
        .expect("the script loads");
    let total = started.elapsed();
    assert!(results.iter().all(|r| r.passed), "{results:?}");
    let (calls, ns) = prism_physics_rapier::api::take_stats();
    assert!(calls >= 20000, "{calls} casts were counted");
    let host_us = ns as f64 / calls as f64 / 1000.0;
    println!(
        "raycast_cost: {calls} casts, host call {host_us:.2} us each, whole test {:.1} ms ({:.2} us per cast with the script loop and the setup)",
        total.as_secs_f64() * 1000.0,
        total.as_secs_f64() * 1e6 / calls as f64,
    );
    assert!(host_us < 30.0, "a cast costs {host_us:.1} us");
}
