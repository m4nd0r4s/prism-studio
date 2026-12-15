//! Rapier's collision events as Gobo entity events.
//!
//! * a sensor entered or left: `EnterSensor { other }` / `ExitSensor { other }` to the sensor's
//!   entity (`other` is what came in);
//! * two solid colliders started or stopped touching: `CollisionStarted { other }` /
//!   `CollisionEnded { other }` to each of the two.
//!
//! A behaviour receives them with `@on(event)`:
//! `@on(event) fn entered(var self, e: EnterSensor) { .. e.other .. }`.
use crate::components::Collider;
use bevy::prelude::*;
use bevy_gobo::GoboRuntime;
use bevy_rapier3d::prelude as br;
use gobo::core::schema::Value;

fn send(rt: &mut GoboRuntime, name: &str, target: Entity, other: Entity) {
    let v = Value::Struct(vec![("other".into(), Value::Int(other.to_bits() as i64))]);
    // no script loaded yet (or none that declares the event): nothing to tell
    let _ = rt.send_event(name, target, &v);
}

/// Reads this step's collision events and hands them to the scripts.
pub fn forward_collisions(
    mut reader: MessageReader<br::CollisionEvent>,
    colliders: Query<&Collider>,
    mut rt: ResMut<GoboRuntime>,
) {
    for ev in reader.read() {
        let (a, b, flags, started) = match *ev {
            br::CollisionEvent::Started(a, b, f) => (a, b, f, true),
            br::CollisionEvent::Stopped(a, b, f) => (a, b, f, false),
        };
        if flags.contains(bevy_rapier3d::rapier::prelude::CollisionEventFlags::SENSOR) {
            let a_sensor = colliders.get(a).is_ok_and(|c| c.sensor);
            let (sensor, other) = if a_sensor { (a, b) } else { (b, a) };
            let name = if started { "EnterSensor" } else { "ExitSensor" };
            send(&mut rt, name, sensor, other);
        } else {
            let name = if started {
                "CollisionStarted"
            } else {
                "CollisionEnded"
            };
            send(&mut rt, name, a, b);
            send(&mut rt, name, b, a);
        }
    }
}
