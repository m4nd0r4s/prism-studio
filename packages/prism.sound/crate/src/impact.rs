//! Impacts by matter: a blow is a tool on a target, and what it sounds like comes from what each is made of, not from a file for every pair.
//!
//! Every matter of `prism.materials` belongs to a **sound class** (`SoundClass`, a file `data/sound/class/<id>.class.data.ron`: metal, wood, bone, leather, cloth, flesh, fat, stone,
//! earth, slime, shell, chitin, fungus, wax, liquid). A class names three banks: what a tool of that class sounds like when it strikes (`strike`), what a target of that class
//! answers (`body`), and the ring that lingers when something rings (`ring`). The eight properties of the two matters reach the banks as the numbers they read:
//!
//! | Number | From | What a bank does with it (its curves, in the data) |
//! |---|---|---|
//! | `force` | the caller | louder, lower, the heavy layers wake up |
//! | `hard` | hardness | the brightness: a soft thing is a low-pass, a hard one is open |
//! | `dense` | density (log scale) | the pitch: the denser, the lower |
//! | `elastic` | elasticity | how much it rings and how long |
//! | `tough` | toughness | the crack layer: a brittle thing breaks, a tough one does not |
//! | `rough` | corrosion | the grit and the scrape (rust, rot) |
//! | `pure` | purity | how clean the tone is: an impure one is duller |
//! | `against` | the hardness of the other party | a tool is sharper on a hard target |
//! | `window`, `affinity` | work window, affinity | the forge: how soon it is soft |
//!
//! The caller may add numbers of its own (`heat` and `soft` in the forge, `rough` of a rusty blade) and they win over what the matters give.
//! A pair with its own `ImpactRule` file (the rare special case) plays that rule instead.
use crate::bank::{Play, SoundBanks};
use bevy::prelude::*;
use bevy_gobo::Place;
use prism_materials::{Props, Table};
use serde::Deserialize;

/// The sound class of a family of matters: the banks that give a blow its voice.
#[derive(Reflect, Deserialize, Clone, Debug, Default, PartialEq)]
#[reflect(Default)]
#[serde(default)]
pub struct SoundClass {
    /// `metal`, `wood`, `flesh`...
    pub id: String,
    /// The matters (ids of `prism.materials`) of this class.
    pub matters: Vec<String>,
    /// A matter the list does not name falls to the class of its category (`metal`, `wood`, `bone`).
    pub categories: Vec<String>,
    /// A matter whose properties stand in for the class when the blow is given as the class (`fist` is flesh, so `flesh`).
    pub typical: String,
    /// The bank of what a tool of this class sounds like hitting something (empty: it has no voice as a tool, the target speaks alone).
    pub strike: String,
    /// The bank of what a target of this class answers.
    pub body: String,
    /// The bank of the ring that stays (empty: this class does not ring).
    pub ring: String,
    /// The bank of a tool dragged over a thing of this class (a plane, a pen, a pestle: the blow marked `rub`).
    pub rub: String,
    /// The ring score (elasticity, hardness and purity, from 0 to 1; a hot thing does not ring) from which it plays.
    pub ring_from: f32,
    /// `(mark, bank)`: a bank that plays on top of the body when the blow has that mark (`weak`, `crit`, `heavy`).
    pub marks: Vec<(String, String)>,
    pub note: String,
}

pub fn read_class(text: &str) -> Result<SoundClass, String> {
    let class: SoundClass = crate::data::read(text, "SoundClass")?;
    if class.id.is_empty() {
        Err("a sound class needs an id".into())
    } else if class.body.is_empty() && class.strike.is_empty() {
        Err(format!("`{}` has neither a strike nor a body bank", class.id))
    } else if !(0.0..=1.0).contains(&class.ring_from) {
        Err(format!("`{}`: ring_from goes from 0 to 1", class.id))
    } else {
        Ok(class)
    }
}

/// A blow asked for: the tool and the target by matter (or class), how hard, where it is marked, and the numbers the caller adds.
#[derive(Clone, Debug, Default)]
pub struct Blow {
    /// A matter id or a class id; empty or `any`: nothing strikes (the target speaks alone).
    pub tool: String,
    pub target: String,
    pub force: f32,
    /// `weak`, `crit`, `heavy`, or empty.
    pub mark: String,
    pub extra: Vec<(String, f32)>,
    /// From where the blow is judged when it is not as the mix says for its channel (a bench places its blows for the ears already: `SoundView::Ears`).
    pub view: Option<crate::SoundView>,
}

impl Blow {
    pub fn new(tool: &str, target: &str, force: f32) -> Blow {
        Blow { tool: tool.into(), target: target.into(), force, ..Blow::default() }
    }
    pub fn mark(mut self, mark: &str) -> Blow {
        self.mark = mark.into();
        self
    }
    pub fn heard_from(mut self, view: crate::SoundView) -> Blow {
        self.view = Some(view);
        self
    }
    pub fn with(mut self, name: &str, value: f32) -> Blow {
        self.extra.retain(|(n, _)| n != name);
        self.extra.push((name.into(), value));
        self
    }
}

/// One bank of a blow and the numbers it is given: what the plan says before anything is played.
#[derive(Clone, Debug, PartialEq)]
pub struct Layered {
    /// `strike`, `body`, `ring`, `mark` or `rule`.
    pub role: &'static str,
    pub bank: String,
    pub params: Vec<(String, f32)>,
}

impl Layered {
    pub fn param(&self, name: &str) -> Option<f32> {
        self.params.iter().find(|(n, _)| n == name).map(|(_, v)| *v)
    }
}

/// The eight properties as the numbers the banks read (0 to 1; density on a log scale from 0.1 to 10 g/cm3).
pub fn numbers(p: &Props) -> Vec<(String, f32)> {
    let unit = |v: f32| (v / 10.0).clamp(0.0, 1.0);
    let dense = ((p.density.max(0.1).ln() - 0.1f32.ln()) / (10.0f32.ln() - 0.1f32.ln())).clamp(0.0, 1.0);
    vec![
        ("hard".into(), unit(p.hardness)),
        ("dense".into(), dense),
        ("elastic".into(), unit(p.elasticity)),
        ("tough".into(), unit(p.toughness)),
        ("rough".into(), unit(p.corrosion)),
        ("pure".into(), unit(p.purity)),
        ("window".into(), unit(p.window)),
        ("affinity".into(), unit(p.affinity)),
    ]
}

/// How much a thing of these properties rings when struck, 0 to 1 (a soft, hot or impure thing does not).
pub fn ring_score(p: &Props, soft: f32) -> f32 {
    let unit = |v: f32| (v / 10.0).clamp(0.0, 1.0);
    unit(p.elasticity) * (0.4 + 0.6 * unit(p.hardness)) * (0.5 + 0.5 * unit(p.purity)) * (1.0 - soft.clamp(0.0, 1.0))
}

fn get(list: &[(String, f32)], name: &str) -> Option<f32> {
    list.iter().find(|(n, _)| n == name).map(|(_, v)| *v)
}

impl SoundBanks {
    /// The class of a matter (or the class named as it is), and the properties that stand for it.
    pub fn class_of(&self, table: &Table, name: &str) -> Option<(&SoundClass, Props, String)> {
        if name.is_empty() || name == "any" {
            return None;
        }
        let matter = table.id_of(name).map(str::to_string);
        // a name the class lists but the table does not know (a creature's `fungal`): the class's typical matter speaks for it
        if matter.is_none()
            && let Some(class) = self.classes.values().find(|c| c.matters.iter().any(|m| m == name))
        {
            let typical = if class.typical.is_empty() { name } else { class.typical.as_str() };
            return Some((class, table.props(typical), typical.to_string()));
        }
        if let Some(id) = &matter {
            if let Some(class) = self.classes.values().find(|c| c.matters.iter().any(|m| m == id)) {
                return Some((class, table.props(id), id.clone()));
            }
            if let Some(m) = table.get(id)
                && let Some(class) = self.classes.values().find(|c| c.categories.iter().any(|k| *k == m.category))
            {
                return Some((class, m.props, id.clone()));
            }
        }
        // the name of a class: its typical matter speaks for it
        let class = self.classes.get(name)?;
        let typical = if class.typical.is_empty() { class.matters.first().cloned().unwrap_or_default() } else { class.typical.clone() };
        Some((class, table.props(&typical), typical))
    }

    /// What a blow plays: the banks with their numbers, in the order they start. Nothing when neither side is known.
    pub fn plan_blow(&self, table: &Table, blow: &Blow) -> Vec<Layered> {
        // a pair with a rule of its own
        if let Some(rule) = self.impacts.iter().find(|r| r.tool == blow.tool && r.target == blow.target) {
            let params = vec![("force".to_string(), blow.force)];
            let mut out = vec![Layered { role: "rule", bank: rule.bank.clone(), params: params.clone() }];
            out.extend(rule.marks.iter().filter(|(m, _)| *m == blow.mark).map(|(_, b)| Layered { role: "mark", bank: b.clone(), params: params.clone() }));
            return out;
        }
        let tool = self.class_of(table, &blow.tool);
        let target = self.class_of(table, &blow.target);
        if tool.is_none() && target.is_none() {
            return Vec::new();
        }
        let soft = get(&blow.extra, "soft").unwrap_or(0.0);
        let mut out = Vec::new();
        // a blunt, cold blow unless the caller says otherwise (the banks choose their variations by `edge` and `soft`)
        let blow = &{
            let mut b = blow.clone();
            for name in ["edge", "soft"] {
                if get(&b.extra, name).is_none() {
                    b.extra.push((name.to_string(), 0.0));
                }
            }
            b
        };
        // the numbers a party gives its banks: its own eight, the force, and what the other side adds
        let side = |own: Option<&Props>, other: Option<&Props>| -> Vec<(String, f32)> {
            let mut p = vec![("force".to_string(), blow.force.clamp(0.0, 1.5))];
            if let Some(own) = own {
                p.extend(numbers(own));
            }
            if let Some(other) = other {
                p.push(("against".into(), (other.hardness / 10.0).clamp(0.0, 1.0)));
            }
            for (n, v) in &blow.extra {
                p.retain(|(k, _)| k != n);
                p.push((n.clone(), *v));
            }
            p
        };
        let (tool_props, target_props) = (tool.as_ref().map(|t| t.1), target.as_ref().map(|t| t.1));
        // a tool dragged over something: the scrape of the target (or of the tool when the target has none)
        if blow.mark == "rub" {
            for (class, props, _) in [target.as_ref(), tool.as_ref()].into_iter().flatten() {
                if !class.rub.is_empty() {
                    let own_is_target = target.as_ref().is_some_and(|t| t.0.id == class.id);
                    let other = if own_is_target { tool_props.as_ref() } else { target_props.as_ref() };
                    out.push(Layered { role: "rub", bank: class.rub.clone(), params: side(Some(props), other) });
                    break;
                }
            }
            return out;
        }
        if let Some((class, props, _)) = &tool
            && !class.strike.is_empty()
        {
            out.push(Layered { role: "strike", bank: class.strike.clone(), params: side(Some(props), target_props.as_ref()) });
        }
        if let Some((class, props, _)) = &target {
            if !class.body.is_empty() {
                out.push(Layered { role: "body", bank: class.body.clone(), params: side(Some(props), tool_props.as_ref()) });
            }
            // the ring: whichever side rings more, if it rings enough
            // a soft thing on the other side damps it: a sword rings on a sword and not in flesh
            let damped = |p: &Props, other: Option<&Props>| ring_score(p, soft) * other.map_or(1.0, |o| 0.25 + 0.75 * (o.hardness / 10.0).clamp(0.0, 1.0));
            let ringer = [(tool.as_ref(), target_props.as_ref()), (target.as_ref(), tool_props.as_ref())]
                .into_iter()
                .filter_map(|(side, other)| side.map(|s| (s, other)))
                .filter(|((c, _, _), _)| !c.ring.is_empty())
                .map(|((c, p, _), other)| (c, p, get(&blow.extra, "ring").unwrap_or_else(|| damped(p, other))))
                .filter(|(c, _, s)| *s >= c.ring_from && blow.force > 0.1)
                .max_by(|a, b| a.2.total_cmp(&b.2));
            if let Some((c, p, score)) = ringer {
                let mut params = side(Some(p), if c.id == class.id { tool_props.as_ref() } else { target_props.as_ref() });
                params.retain(|(n, _)| n != "ring");
                params.push(("ring".into(), score));
                out.push(Layered { role: "ring", bank: c.ring.clone(), params });
            }
            for (m, bank) in &class.marks {
                if *m == blow.mark {
                    out.push(Layered { role: "mark", bank: bank.clone(), params: side(Some(props), tool_props.as_ref()) });
                }
            }
        } else if let Some((class, props, _)) = &tool {
            // a tool on something with no class: its own ring still plays
            let score = get(&blow.extra, "ring").unwrap_or_else(|| ring_score(props, soft));
            if !class.ring.is_empty() && score >= class.ring_from && blow.force > 0.1 {
                let mut params = side(Some(props), None);
                params.retain(|(n, _)| n != "ring");
                params.push(("ring".into(), score));
                out.push(Layered { role: "ring", bank: class.ring.clone(), params });
            }
        }
        out
    }

    /// The problems of the classes: a bank that is not there, a matter in two classes.
    pub fn class_problems(&self) -> Vec<String> {
        let mut p = Vec::new();
        for c in self.classes.values() {
            for (what, bank) in [("strike", &c.strike), ("body", &c.body), ("ring", &c.ring), ("rub", &c.rub)] {
                if !bank.is_empty() && !self.banks.contains_key(bank) {
                    p.push(format!("class `{}`: the {what} bank `{bank}` does not exist", c.id));
                }
            }
            for (m, bank) in &c.marks {
                if !self.banks.contains_key(bank) {
                    p.push(format!("class `{}`: the bank `{bank}` of the mark `{m}` does not exist", c.id));
                }
            }
            for other in self.classes.values().filter(|o| o.id > c.id) {
                for m in c.matters.iter().filter(|m| other.matters.contains(m)) {
                    p.push(format!("the matter `{m}` is in the classes `{}` and `{}`", c.id, other.id));
                }
            }
        }
        p
    }
}

/// A blow from code that has the whole world, with numbers of its own (`heat`, `soft`, `rough`). Gives the voice number of the first bank played (0: nothing).
pub fn blow_in_world(world: &mut World, blow: &Blow, place: Place) -> u64 {
    let table = world.get_resource::<Table>().cloned().unwrap_or_default();
    let plan = world.resource::<SoundBanks>().plan_blow(&table, blow);
    if plan.is_empty() {
        warn!("sound: no sound for {} on {}", blow.tool, blow.target);
        return 0;
    }
    let mut first = 0;
    for layer in plan {
        let mut play = Play::new().place(place);
        if let Some(view) = blow.view {
            play = play.view(view);
        }
        for (n, v) in &layer.params {
            play = play.with(n, *v);
        }
        let voice = crate::play_in_world(world, &layer.bank, &play);
        if first == 0 {
            first = voice;
        }
    }
    first
}

/// The same for a system that has the registry and the engine (`Sounds`).
impl crate::Sounds<'_> {
    pub fn blow(&mut self, table: &Table, blow: &Blow, place: Place) -> u64 {
        let plan = self.banks.plan_blow(table, blow);
        let mut first = 0;
        for layer in plan {
            let mut play = Play::new().place(place);
            if let Some(view) = blow.view {
                play = play.view(view);
            }
            for (n, v) in &layer.params {
                play = play.with(n, *v);
            }
            let voice = self.banks.play(&mut self.audio, &layer.bank, &play);
            if first == 0 {
                first = voice;
            }
        }
        first
    }
}
