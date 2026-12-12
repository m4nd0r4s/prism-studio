//! The two "changes since the last call" methods of PM1, as pure functions both ends share.
//!
//! **`prism.world.watch { cursor, limit }`** (the Hierarchy). The game keeps a [`WorldMirror`]: the
//! rows it answered last time. A call carrying the cursor of that answer gets only the difference
//! (`spawn`, `update`, `despawn`); any other cursor (the first call, a lost answer, a second
//! watcher) gets the full list. The Studio applies the answer with [`apply_world`]. It is a poll at
//! 10 Hz that costs a diff, not a stream: the rows are the same ones an SSE topic would carry.
//!
//! **`prism.world.entity.watch { id, components, known }`** (Details). `components` are the short
//! names of the sections that are open (absent: all); `known` maps a component to the hash of the
//! value the Studio holds. The answer lists every component (name, path, hash) and carries a
//! `value` only for an open one whose hash moved ([`entity_delta`], applied by [`apply_entity`]),
//! so a quiet entity costs a few bytes.

use std::collections::{BTreeMap, HashMap, HashSet};
use std::hash::{DefaultHasher, Hash, Hasher};

use serde_json::{Value, json};

use crate::{ComponentValue, EntityRow, EntityValues, WorldSnapshot};

/// The game's memory of what it last told the Studio.
#[derive(Default)]
pub struct WorldMirror {
    seq: u64,
    rows: BTreeMap<u64, EntityRow>,
}

impl WorldMirror {
    /// Answers a `prism.world.watch` with the current `rows` (capped) and the world's `total`.
    pub fn advance(
        &mut self,
        cursor: Option<u64>,
        rows: Vec<EntityRow>,
        total: u64,
        ts_ms: u64,
    ) -> Value {
        let full = cursor != Some(self.seq) || self.seq == 0;
        self.seq += 1;
        let now: BTreeMap<u64, EntityRow> = rows.into_iter().map(|r| (r.id, r)).collect();
        let answer = if full {
            json!({
                "seq": self.seq, "full": true, "total": total, "ts_ms": ts_ms,
                "rows": now.values().map(EntityRow::to_json).collect::<Vec<_>>(),
            })
        } else {
            let spawn: Vec<Value> = now
                .values()
                .filter(|r| !self.rows.contains_key(&r.id))
                .map(EntityRow::to_json)
                .collect();
            let update: Vec<Value> = now
                .values()
                .filter(|r| self.rows.get(&r.id).is_some_and(|old| old != *r))
                .map(EntityRow::to_json)
                .collect();
            let despawn: Vec<u64> = self
                .rows
                .keys()
                .filter(|id| !now.contains_key(id))
                .copied()
                .collect();
            json!({
                "seq": self.seq, "full": false, "total": total, "ts_ms": ts_ms,
                "spawn": spawn, "update": update, "despawn": despawn,
            })
        };
        self.rows = now;
        answer
    }
}

/// What applying a `prism.world.watch` answer changed.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct WorldDelta {
    /// The cursor to send next.
    pub seq: u64,
    /// The answer was the full list (the old rows were replaced).
    pub full: bool,
    pub spawned: Vec<u64>,
    pub despawned: Vec<u64>,
    pub updated: Vec<u64>,
}

impl WorldDelta {
    pub fn any(&self) -> bool {
        self.full
            || !(self.spawned.is_empty() && self.despawned.is_empty() && self.updated.is_empty())
    }
}

/// Applies a `prism.world.watch` answer to the Studio's snapshot (`rows` stay sorted by id).
pub fn apply_world(snap: &mut WorldSnapshot, v: &Value) -> Option<WorldDelta> {
    let seq = v.get("seq")?.as_u64()?;
    snap.total = v.get("total").and_then(Value::as_u64).unwrap_or(snap.total);
    snap.ts_ms = v.get("ts_ms").and_then(Value::as_u64).unwrap_or(snap.ts_ms);
    let rows = |key: &str| -> Vec<EntityRow> {
        v.get(key)
            .and_then(Value::as_array)
            .map(|a| a.iter().filter_map(EntityRow::from_json).collect())
            .unwrap_or_default()
    };
    let mut d = WorldDelta {
        seq,
        ..WorldDelta::default()
    };
    if v.get("full").and_then(Value::as_bool).unwrap_or(false) {
        let mut all = rows("rows");
        all.sort_by_key(|r| r.id);
        let old: HashSet<u64> = snap.rows.iter().map(|r| r.id).collect();
        d.full = true;
        d.spawned = all
            .iter()
            .map(|r| r.id)
            .filter(|id| !old.contains(id))
            .collect();
        snap.rows = all;
        return Some(d);
    }
    for r in rows("spawn") {
        d.spawned.push(r.id);
        put(snap, r);
    }
    for r in rows("update") {
        d.updated.push(r.id);
        put(snap, r);
    }
    if let Some(a) = v.get("despawn").and_then(Value::as_array) {
        for id in a.iter().filter_map(Value::as_u64) {
            if let Ok(i) = snap.rows.binary_search_by_key(&id, |r| r.id) {
                snap.rows.remove(i);
                d.despawned.push(id);
            }
        }
    }
    Some(d)
}

fn put(snap: &mut WorldSnapshot, r: EntityRow) {
    match snap.rows.binary_search_by_key(&r.id, |x| x.id) {
        Ok(i) => snap.rows[i] = r,
        Err(i) => snap.rows.insert(i, r),
    }
}

/// The hash of a value as the two ends compare them.
pub fn hash_value(v: &Option<Value>) -> u64 {
    let mut h = DefaultHasher::new();
    match v {
        Some(v) => v.to_string().hash(&mut h),
        None => 0u8.hash(&mut h),
    }
    h.finish()
}

/// The game's answer to `prism.world.entity.watch` for `values` (all of its components).
pub fn entity_delta(
    values: &EntityValues,
    wanted: Option<&HashSet<String>>,
    known: &HashMap<String, u64>,
) -> Value {
    let comps: Vec<Value> = values
        .components
        .iter()
        .map(|c| {
            let hash = hash_value(&c.value);
            let mut o = json!({
                "name": c.name, "path": c.path, "hash": hash.to_string(),
                "reflected": c.value.is_some(),
            });
            let open = wanted.is_none_or(|w| w.contains(&c.name));
            if open && c.value.is_some() && known.get(&c.name) != Some(&hash) {
                o["value"] = c.value.clone().unwrap_or(Value::Null);
            }
            o
        })
        .collect();
    json!({"id": values.id, "name": values.name, "components": comps})
}

/// The Studio's copy of one entity: its values and the hash of each held value.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct WatchedEntity {
    pub values: Option<EntityValues>,
    pub hashes: HashMap<String, u64>,
}

/// Applies an entity answer; returns the components whose value moved.
pub fn apply_entity(held: &mut WatchedEntity, v: &Value) -> Option<Vec<String>> {
    let id = v.get("id")?.as_u64()?;
    if held.values.as_ref().is_none_or(|e| e.id != id) {
        held.values = Some(EntityValues {
            id,
            name: None,
            components: Vec::new(),
        });
        held.hashes.clear();
    }
    let cur = held.values.as_mut()?;
    cur.name = v.get("name").and_then(Value::as_str).map(str::to_string);
    let mut moved = Vec::new();
    let mut next = Vec::new();
    for c in v.get("components")?.as_array()? {
        let name = c.get("name")?.as_str()?.to_string();
        let path = c
            .get("path")
            .and_then(Value::as_str)
            .unwrap_or("")
            .to_string();
        let old = cur.components.iter().find(|o| o.name == name);
        let value = match c.get("value") {
            Some(val) => {
                let hash = c
                    .get("hash")
                    .and_then(Value::as_str)
                    .and_then(|h| h.parse().ok())
                    .unwrap_or_else(|| hash_value(&Some(val.clone())));
                held.hashes.insert(name.clone(), hash);
                if old.and_then(|o| o.value.as_ref()) != Some(val) {
                    moved.push(name.clone());
                }
                Some(val.clone())
            }
            None if c.get("reflected").and_then(Value::as_bool) == Some(false) => None,
            None => old.and_then(|o| o.value.clone()),
        };
        next.push(ComponentValue { name, path, value });
    }
    cur.components = next;
    Some(moved)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::Origin;

    fn row(id: u64, name: &str, parent: Option<u64>) -> EntityRow {
        EntityRow {
            id,
            name: Some(name.into()),
            parent,
            components: vec!["Name".into()],
            origin: (id < 10).then(|| Origin {
                scene: Some("a.scene.ron".into()),
                id: name.to_lowercase(),
            }),
        }
    }

    #[test]
    fn the_hierarchy_gets_a_full_list_then_only_differences() {
        let mut game = WorldMirror::default();
        let mut mine = WorldSnapshot::default();
        let a = vec![row(1, "World", None), row(2, "Player", Some(1))];
        let first = game.advance(None, a.clone(), 2, 5);
        let d = apply_world(&mut mine, &first).unwrap();
        assert!(d.full && d.spawned == [1, 2]);
        assert_eq!(mine.rows, a);
        // a spawn, a rename and a despawn in one step
        let b = vec![row(1, "Arena", None), row(30, "Bullet 1", Some(1))];
        let next = game.advance(Some(d.seq), b.clone(), 2, 6);
        assert_eq!(next["full"], false);
        let d = apply_world(&mut mine, &next).unwrap();
        assert_eq!(
            (d.spawned.clone(), d.updated.clone(), d.despawned.clone()),
            (vec![30], vec![1], vec![2])
        );
        assert_eq!(mine.rows, b);
        assert!(
            mine.rows[1].origin.is_none(),
            "a runtime entity has no origin"
        );
        // nothing changed: nothing is sent, nothing is applied
        let same = game.advance(Some(d.seq), b, 2, 7);
        assert!(!apply_world(&mut mine, &same).unwrap().any());
        // a lost answer (a stale cursor) is repaired with the full list
        let lost = game.advance(Some(1), vec![row(1, "World", None)], 1, 8);
        assert_eq!(lost["full"], true);
        apply_world(&mut mine, &lost).unwrap();
        assert_eq!(mine.rows.len(), 1);
    }

    fn values(x: f64) -> EntityValues {
        EntityValues {
            id: 2,
            name: Some("Player".into()),
            components: vec![
                ComponentValue {
                    name: "Transform".into(),
                    path: "bevy::Transform".into(),
                    value: Some(json!({"translation": [x, 0.0, 0.0]})),
                },
                ComponentValue {
                    name: "Health".into(),
                    path: "game::Health".into(),
                    value: Some(json!({"current": 80.0})),
                },
                ComponentValue {
                    name: "Opaque".into(),
                    path: "game::Opaque".into(),
                    value: None,
                },
            ],
        }
    }

    #[test]
    fn details_gets_a_value_only_when_an_open_section_changed() {
        let mut held = WatchedEntity::default();
        let all = entity_delta(&values(1.0), None, &held.hashes);
        let moved = apply_entity(&mut held, &all).unwrap();
        assert_eq!(moved, ["Transform", "Health"]);
        assert_eq!(held.values.as_ref().unwrap().components.len(), 3);
        // nothing moved: no value on the wire
        let quiet = entity_delta(&values(1.0), None, &held.hashes);
        assert!(
            quiet["components"]
                .as_array()
                .unwrap()
                .iter()
                .all(|c| c.get("value").is_none())
        );
        assert!(apply_entity(&mut held, &quiet).unwrap().is_empty());
        // Transform moved, Health's section is closed
        let open: HashSet<String> = ["Transform".to_string()].into();
        let step = entity_delta(&values(2.0), Some(&open), &held.hashes);
        assert_eq!(apply_entity(&mut held, &step).unwrap(), ["Transform"]);
        let t = &held.values.as_ref().unwrap().components[0];
        assert_eq!(t.value.as_ref().unwrap()["translation"][0], 2.0);
        // a closed section keeps the value it had
        let health = &held.values.as_ref().unwrap().components[1];
        assert_eq!(health.value.as_ref().unwrap()["current"], 80.0);
    }
}
