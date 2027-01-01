//! `prism.hints`: a runtime package that teaches the keys of a game as the player meets things. The crate keeps the book (which rows
//! of keys there are, which topics were shown, which wait, which is on screen) and reads the keys' names out of the input map's own
//! spelling (`key:Tab`, `mouse:Left`, `keys:KeyW,ArrowUp/KeyS,ArrowDown/KeyA,ArrowLeft/KeyD,ArrowRight`). The Gobo library
//! `hints` (scripts/hints.gobo) is what a game uses: it saves what was met and draws the prompt, the card and the help.
use bevy::prelude::*;
use bevy_gobo::{GoboRuntime, HostCtx};

/// One line of keys: what to press and what it does.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    pub id: String,
    /// What is taught together: the prompt of a topic shows all its rows. A single row has its own id as topic.
    pub topic: String,
    /// The heading in the help screen.
    pub group: String,
    pub text: String,
    /// The bindings, in the spelling of the input map; a `"|"` item starts the next slot (one key to press of each).
    pub bindings: Vec<String>,
}

/// The name of a key, as it is printed on a cap.
pub fn key_name(name: &str) -> String {
    if let Some(letter) = name.strip_prefix("Key")
        && letter.chars().count() == 1
    {
        return letter.to_string();
    }
    if let Some(digit) = name.strip_prefix("Digit") {
        return digit.to_string();
    }
    match name {
        "ShiftLeft" | "ShiftRight" => "Shift",
        "ControlLeft" | "ControlRight" => "Ctrl",
        "AltLeft" | "AltRight" => "Alt",
        "SuperLeft" | "SuperRight" => "Cmd",
        "Escape" => "Esc",
        "BracketLeft" => "[",
        "BracketRight" => "]",
        "Backquote" => "`",
        "ArrowUp" => "Up",
        "ArrowDown" => "Down",
        "ArrowLeft" => "Left",
        "ArrowRight" => "Right",
        "Comma" => ",",
        "Period" => ".",
        "Minus" => "-",
        "Equal" => "=",
        "Slash" => "/",
        other => other,
    }
    .to_string()
}

fn pad_name(name: &str) -> String {
    match name {
        "South" => "A",
        "East" => "B",
        "West" => "X",
        "North" => "Y",
        "LeftTrigger" => "LB",
        "RightTrigger" => "RB",
        "LeftTrigger2" => "LT",
        "RightTrigger2" => "RT",
        "LeftThumb" => "L3",
        "RightThumb" => "R3",
        "DPadUp" => "D-pad up",
        "DPadDown" => "D-pad down",
        "DPadLeft" => "D-pad left",
        "DPadRight" => "D-pad right",
        other => other,
    }
    .to_string()
}

fn first(list: &str) -> &str {
    list.split(',').next().unwrap_or("")
}

/// The caps (one for each key to press) of one binding.
pub fn caps_of_spec(spec: &str) -> Vec<String> {
    let Some((kind, rest)) = spec.split_once(':') else {
        return vec![];
    };
    match kind {
        "key" => vec![key_name(rest)],
        "mouse" => vec![match rest {
            "Left" => "LMB".to_string(),
            "Right" => "RMB".to_string(),
            "Middle" => "MMB".to_string(),
            other => format!("Mouse {other}"),
        }],
        "wheel" => vec!["Wheel".to_string()],
        "pad" => vec![pad_name(rest)],
        // a button held with another: one cap, `LB+D-pad left`
        "padchord" => vec![rest.split('+').map(pad_name).collect::<Vec<_>>().join("+")],
        "stick" => vec![format!("{rest} stick")],
        "padaxis" => vec![rest.to_string()],
        "chord" => vec![rest.split('+').map(key_name).collect::<Vec<_>>().join("+")],
        "keys" => {
            // up/down/left/right, shown as the first key of each: `W A S D`, as one cap when each is a letter
            let lists: Vec<&str> = rest.split('/').collect();
            if lists.len() != 4 {
                return vec![];
            }
            let four: Vec<String> = [lists[0], lists[2], lists[1], lists[3]]
                .iter()
                .map(|l| key_name(first(l)))
                .collect();
            if four.iter().all(|k| k.chars().count() == 1) {
                vec![four.concat()]
            } else {
                four
            }
        }
        "keyaxis" => {
            let lists: Vec<&str> = rest.split('/').collect();
            if lists.len() != 2 {
                return vec![];
            }
            vec![key_name(first(lists[0])), key_name(first(lists[1]))]
        }
        // what is not a key: `say:Mouse` for a move of the mouse
        "say" => vec![rest.to_string()],
        _ => vec![],
    }
}

fn is_pad(spec: &str) -> bool {
    spec.starts_with("pad:") || spec.starts_with("padchord:") || spec.starts_with("padaxis:") || spec.starts_with("stick:")
}

impl Row {
    /// What to show for the row. The bindings come in slots told apart by a `"|"` item (`hints::join`): a row of `[ ]` has one slot for each
    /// key. Of each slot, the caps of the first binding of a keyboard or a mouse, or of the first of a gamepad when one is connected.
    pub fn caps(&self, pad: bool) -> Vec<String> {
        let mut out = vec![];
        for slot in self.bindings.split(|s| s == "|") {
            let pick = |want_pad: bool| {
                slot.iter()
                    .filter(|s| is_pad(s) == want_pad)
                    .map(|s| caps_of_spec(s))
                    .find(|c| !c.is_empty())
            };
            out.extend(pick(pad).or_else(|| pick(!pad)).unwrap_or_default());
        }
        out
    }

    /// Is the key that was just pressed (`key:KeyG`) one of this row's?
    pub fn is_pressed(&self, pressed: &str) -> bool {
        self.bindings.iter().any(|spec| {
            spec == pressed
                || (spec.starts_with("keys:")
                    && pressed.strip_prefix("key:").is_some_and(|key| {
                        spec[5..].split(['/', ',']).any(|part| part == key)
                    }))
                || (spec.starts_with("keyaxis:")
                    && pressed.strip_prefix("key:").is_some_and(|key| {
                        spec[8..].split(['/', ',']).any(|part| part == key)
                    }))
        })
    }
}

/// The book of keys: what there is to teach, what was shown, what waits, what is on screen.
#[derive(Resource, Debug)]
pub struct Hintbook {
    rows: Vec<Row>,
    met: Vec<String>,
    queue: Vec<String>,
    /// Topics whose key is also used for something else: pressing it does not count as the action (the game says `done`).
    manual: Vec<String>,
    /// The heading of each topic in the help screen.
    headings: Vec<(String, String)>,
    /// The group of the last `heading`: a row of a topic with no heading of its own joins it.
    last_group: String,
    /// The prompts that came up and the game has not been told about yet.
    started: Vec<String>,
    current: String,
    left: f32,
    gap: f32,
    hold: f32,
    dirty: bool,
    loaded: bool,
    /// What a game calls a key instead of its name here (`LMB` in the player's language).
    names: Vec<(String, String)>,
}

impl Default for Hintbook {
    fn default() -> Self {
        Hintbook {
            rows: vec![],
            met: vec![],
            queue: vec![],
            manual: vec![],
            headings: vec![],
            last_group: String::new(),
            started: vec![],
            current: String::new(),
            left: 0.0,
            gap: 0.0,
            hold: 9.0,
            dirty: false,
            loaded: false,
            names: vec![],
        }
    }
}

impl Hintbook {
    /// Calls the key `from` (`LMB`, `Space`) `to` on every cap and in every text.
    pub fn rename(&mut self, from: &str, to: &str) {
        self.names.retain(|(f, _)| f != from);
        self.names.push((from.to_string(), to.to_string()));
    }

    /// The caps with the names of the game.
    fn named(&self, mut caps: Vec<String>) -> Vec<String> {
        for cap in &mut caps {
            if let Some((_, to)) = self.names.iter().find(|(f, _)| f == cap) {
                *cap = to.clone();
            }
        }
        caps
    }

    /// Says what a key does; a row with the same id is replaced.
    pub fn define(&mut self, row: Row) {
        match self.rows.iter_mut().find(|r| r.id == row.id) {
            Some(old) => *old = row,
            None => self.rows.push(row),
        }
    }

    /// The heading of a topic in the help screen; later rows of topics with no heading of their own join the last one given.
    pub fn set_heading(&mut self, topic: &str, group: &str) {
        match self.headings.iter_mut().find(|(t, _)| t == topic) {
            Some(old) => old.1 = group.to_string(),
            None => self.headings.push((topic.to_string(), group.to_string())),
        }
        self.last_group = group.to_string();
    }

    /// Defines a row whose group is the heading of its topic (or the last heading given).
    pub fn define_in_topic(&mut self, id: String, topic: String, text: String, bindings: Vec<String>) {
        let group = self
            .headings
            .iter()
            .find(|(t, _)| *t == topic)
            .map(|(_, g)| g.clone())
            .unwrap_or_else(|| self.last_group.clone());
        self.define(Row { id, topic, group, text, bindings });
    }

    pub fn group_of(&self, id: &str) -> String {
        self.row(id).map(|r| r.group.clone()).unwrap_or_default()
    }

    pub fn row(&self, id: &str) -> Option<&Row> {
        self.rows.iter().find(|r| r.id == id)
    }

    pub fn rows_of(&self, topic: &str) -> Vec<&Row> {
        self.rows.iter().filter(|r| r.topic == topic).collect()
    }

    pub fn defined(&self, topic: &str) -> bool {
        self.rows.iter().any(|r| r.topic == topic)
    }

    pub fn is_met(&self, topic: &str) -> bool {
        self.met.iter().any(|t| t == topic)
    }

    /// The key of this topic is used for something else too (`G` talks and picks up): pressing it does not end its prompt early
    /// or count the topic as done before it was shown; the game says `done`.
    pub fn set_manual(&mut self, topic: &str) {
        if !self.manual.iter().any(|t| t == topic) {
            self.manual.push(topic.to_string());
        }
    }

    /// Takes the topics that the profile saved (a text of topics told with commas).
    pub fn load(&mut self, saved: &str) {
        self.met = saved
            .split(',')
            .filter(|t| !t.is_empty())
            .map(String::from)
            .collect();
        self.queue.clear();
        self.current.clear();
        self.left = 0.0;
        self.gap = 0.0;
        self.dirty = false;
        self.loaded = true;
    }

    /// The topics that were shown, as the text to save.
    pub fn saved(&self) -> String {
        self.met.join(",")
    }

    /// The next prompt that came up since the game last asked (empty when there is none): a game logs it, to see in what order the player was taught.
    pub fn take_started(&mut self) -> String {
        if self.started.is_empty() { String::new() } else { self.started.remove(0) }
    }

    /// Was something met since the last time this was asked? (Then the game saves.)
    pub fn take_changed(&mut self) -> bool {
        std::mem::take(&mut self.dirty)
    }

    fn remember(&mut self, topic: &str) {
        if !self.is_met(topic) {
            self.met.push(topic.to_string());
            self.dirty = true;
        }
    }

    /// Queues the prompt of a topic, once: it is met when it comes up.
    pub fn teach(&mut self, topic: &str) {
        if self.is_met(topic)
            || self.current == topic
            || self.queue.iter().any(|t| t == topic)
            || !self.defined(topic)
        {
            return;
        }
        self.queue.push(topic.to_string());
    }

    /// Like `teach`, but at once, before the ones that wait.
    pub fn teach_now(&mut self, topic: &str) {
        if self.is_met(topic) || self.current == topic || !self.defined(topic) {
            return;
        }
        self.queue.retain(|t| t != topic);
        self.current = topic.to_string();
        self.started.push(topic.to_string());
        self.left = self.hold;
        self.remember(topic);
    }

    /// The action of a topic was done: its prompt goes away, and it will not be taught.
    pub fn done(&mut self, topic: &str) {
        if self.current == topic {
            self.current.clear();
            self.left = 0.0;
            self.gap = 0.5;
        }
        self.queue.retain(|t| t != topic);
        if self.defined(topic) {
            self.remember(topic);
        }
    }

    /// One frame: counts the seconds of the prompt, takes it away when its key was pressed (`pressed` is what the input map says was
    /// pressed this frame, or empty) and brings the next.
    pub fn tick(&mut self, dt: f32, pressed: &str) {
        // a key that does its action before the prompt came up: the topic is met, and its prompt never shows
        if !pressed.is_empty() {
            let hit: Vec<String> = self
                .queue
                .iter()
                .filter(|t| {
                    !self.manual.contains(t)
                        && self.rows_of(t).iter().any(|r| r.is_pressed(pressed))
                })
                .cloned()
                .collect();
            for topic in hit {
                self.done(&topic);
            }
        }
        if !self.current.is_empty() {
            self.left -= dt;
            let key = !pressed.is_empty()
                && !self.manual.contains(&self.current)
                && self
                    .rows_of(&self.current)
                    .iter()
                    .any(|r| r.is_pressed(pressed));
            if self.left <= 0.0 || key {
                self.current.clear();
                self.gap = 0.6;
            }
        }
        if self.current.is_empty() {
            self.gap -= dt;
            if self.gap <= 0.0 && !self.queue.is_empty() {
                let next = self.queue.remove(0);
                self.left = if self.queue.is_empty() { self.hold } else { self.hold * 0.6 };
                self.remember(&next);
                self.started.push(next.clone());
                self.current = next;
            }
        }
    }

    /// Writes the keys of the map into a text: `press <talk>` becomes `press G`.
    pub fn expand(&self, text: &str, pad: bool) -> String {
        if !text.contains('<') {
            return text.to_string();
        }
        let mut out = text.to_string();
        for row in &self.rows {
            let token = format!("<{}>", row.id);
            if out.contains(&token) {
                out = out.replace(&token, &self.named(row.caps(pad)).join(" "));
            }
        }
        out
    }
}

/// The `hintbook` module: what the Gobo library `hints` is made of.
pub struct HintbookApi;
#[gobo::module(name = "hintbook", ctx = HostCtx)]
impl HintbookApi {
    /// The heading of a topic in the help screen (call it before its rows; a game calls it from `hints::one`).
    pub fn heading(ctx: &mut HostCtx, topic: String, group: String) {
        ctx.world().resource_mut::<Hintbook>().set_heading(&topic, &group);
    }
    /// Says what a key does (a row of keys) in a topic: the prompt of a topic shows all its rows. `bindings` are the input map's, as `input::bindings` gives them.
    pub fn define(ctx: &mut HostCtx, id: String, topic: String, text: String, bindings: Vec<String>) {
        ctx.world().resource_mut::<Hintbook>().define_in_topic(id, topic, text, bindings);
    }
    /// The key of this topic is used for something else too (`G` talks and picks up): pressing it does not end the prompt; the game says `done`.
    pub fn manual(ctx: &mut HostCtx, topic: String) {
        ctx.world().resource_mut::<Hintbook>().set_manual(&topic);
    }
    /// Takes what the profile saved (the topics met, told with commas); what waits and what shows is forgotten.
    pub fn load(ctx: &mut HostCtx, saved: String) {
        ctx.world().resource_mut::<Hintbook>().load(&saved);
    }
    /// Was `load` called since the game opened?
    pub fn loaded(ctx: &mut HostCtx) -> bool {
        ctx.world().resource::<Hintbook>().loaded
    }
    /// The topics met, told with commas: what to save.
    pub fn saved(ctx: &mut HostCtx) -> String {
        ctx.world().resource::<Hintbook>().saved()
    }
    /// True once after something was met (then the game saves).
    pub fn changed(ctx: &mut HostCtx) -> bool {
        ctx.world().resource_mut::<Hintbook>().take_changed()
    }
    /// Seconds a prompt stays when nothing is pressed.
    pub fn set_hold(ctx: &mut HostCtx, seconds: f64) {
        ctx.world().resource_mut::<Hintbook>().hold = seconds as f32;
    }
    pub fn is_met(ctx: &mut HostCtx, topic: String) -> bool {
        ctx.world().resource::<Hintbook>().is_met(&topic)
    }
    pub fn defined(ctx: &mut HostCtx, topic: String) -> bool {
        ctx.world().resource::<Hintbook>().defined(&topic)
    }
    /// Queues the prompt of a topic, once.
    pub fn teach(ctx: &mut HostCtx, topic: String) {
        ctx.world().resource_mut::<Hintbook>().teach(&topic);
    }
    /// Shows the prompt of a topic at once, before the ones that wait.
    pub fn teach_now(ctx: &mut HostCtx, topic: String) {
        ctx.world().resource_mut::<Hintbook>().teach_now(&topic);
    }
    /// The action of a topic was done.
    pub fn done(ctx: &mut HostCtx, topic: String) {
        ctx.world().resource_mut::<Hintbook>().done(&topic);
    }
    /// One frame: `pressed` is `input::last_pressed()`.
    pub fn tick(ctx: &mut HostCtx, dt: f64, pressed: String) {
        ctx.world().resource_mut::<Hintbook>().tick(dt as f32, &pressed);
    }
    /// The next prompt that came up since the last call, or empty.
    pub fn started(ctx: &mut HostCtx) -> String {
        ctx.world().resource_mut::<Hintbook>().take_started()
    }
    /// The topic on screen now, or empty.
    pub fn current(ctx: &mut HostCtx) -> String {
        ctx.world().resource::<Hintbook>().current.clone()
    }
    /// The ids of the rows of a topic.
    pub fn rows_of(ctx: &mut HostCtx, topic: String) -> Vec<String> {
        let book = ctx.world().resource::<Hintbook>();
        book.rows_of(&topic).iter().map(|r| r.id.clone()).collect()
    }
    /// Every row id, in the order they were defined.
    pub fn ids(ctx: &mut HostCtx) -> Vec<String> {
        let book = ctx.world().resource::<Hintbook>();
        book.rows.iter().map(|r| r.id.clone()).collect()
    }
    /// The topic of a row, its group and its text (empty when there is no such row).
    pub fn topic(ctx: &mut HostCtx, id: String) -> String {
        let book = ctx.world().resource::<Hintbook>();
        book.row(&id).map(|r| r.topic.clone()).unwrap_or_default()
    }
    pub fn group(ctx: &mut HostCtx, id: String) -> String {
        let book = ctx.world().resource::<Hintbook>();
        book.row(&id).map(|r| r.group.clone()).unwrap_or_default()
    }
    pub fn text(ctx: &mut HostCtx, id: String) -> String {
        let book = ctx.world().resource::<Hintbook>();
        book.row(&id).map(|r| r.text.clone()).unwrap_or_default()
    }
    /// The caps of a row, one for each key to press (`pad`: a gamepad is connected).
    pub fn caps(ctx: &mut HostCtx, id: String, pad: bool) -> Vec<String> {
        let book = ctx.world().resource::<Hintbook>();
        book.named(book.row(&id).map(|r| r.caps(pad)).unwrap_or_default())
    }
    /// The caps of some bindings (as `input::bindings` gives them), for a text that names a key without a row: `Space`, `LMB`.
    pub fn caps_for(ctx: &mut HostCtx, bindings: Vec<String>, pad: bool) -> Vec<String> {
        let caps = Row {
            id: String::new(),
            topic: String::new(),
            group: String::new(),
            text: String::new(),
            bindings,
        }
        .caps(pad);
        ctx.world().resource::<Hintbook>().named(caps)
    }
    /// Calls a key by another name on every cap and in every text (`LMB` in the language of the game).
    pub fn rename(ctx: &mut HostCtx, from: String, to: String) {
        ctx.world().resource_mut::<Hintbook>().rename(&from, &to);
    }
    /// Writes the keys of the map into a text: `press <talk>` becomes `press G`.
    pub fn expand(ctx: &mut HostCtx, text: String, pad: bool) -> String {
        ctx.world().resource::<Hintbook>().expand(&text, pad)
    }
}

/// The plugin the generated `prism_packages` crate adds (after `GoboPlugin`).
#[derive(Default)]
pub struct PrismPackagePlugin;

impl Plugin for PrismPackagePlugin {
    fn build(&self, app: &mut App) {
        let Some(mut scripts) = app.world_mut().get_resource_mut::<GoboRuntime>() else {
            error!("prism.hints: add `PrismPackagesPlugin` after `GoboPlugin`");
            return;
        };
        scripts.add_module(HintbookApi::module());
        app.init_resource::<Hintbook>();
    }
}

/// The text of `scripts/host.goboi`: the interface of `hintbook` for the language server.
pub fn interface() -> String {
    format!(
        "// The interface of prism.hints (made by `cargo test` in crate/): the hintbook module.\n{}",
        HintbookApi::module().goboi()
    )
}
