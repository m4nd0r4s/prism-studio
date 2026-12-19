//! The reader: what a seal says, in plain English (the game shows it under the drawing and in the grimoire).
use crate::lang::*;

fn form_noun(form: Form) -> &'static str {
    match form {
        Form::Point => "point",
        Form::Line => "line",
        Form::Fan => "fan",
        Form::Ring => "ring",
        Form::Disc => "disc on the ground",
        Form::Sphere => "sphere",
        Form::Wall => "wall",
        Form::Mantle => "mantle clinging to the body",
        Form::Figure => "figure that walks by itself",
    }
}

fn spark_text(spark: Spark) -> &'static str {
    match spark {
        Spark::Now => "",
        Spark::Step => "someone steps on it",
        Spark::Touch => "something touches it",
        Spark::Hurt => "its bearer is hurt",
        Spark::Word => "the word is spoken",
        Spark::Death => "its bearer dies",
        Spark::Sight => "someone is sighted",
    }
}

fn path_text(path: Path) -> &'static str {
    match path {
        Path::Still => "stays still",
        Path::Straight => "flies straight",
        Path::To => "goes to the target",
        Path::Seek => "hunts its target",
        Path::Orbit => "circles its anchor",
        Path::Follow => "follows its anchor",
        Path::Return => "goes and comes back",
        Path::Bounce => "bounces",
        Path::Wander => "wanders",
    }
}

fn force_text(force: Force) -> &'static str {
    match force {
        Force::Spread => "spreads out",
        Force::Focus => "closes in",
        Force::Spin => "spins",
        Force::Raise => "rises",
        Force::Settle => "settles on the ground",
    }
}

fn anchor_text(anchor: Anchor) -> &'static str {
    match anchor {
        Anchor::Hand => "born in the hand",
        Anchor::Myself => "born on me",
        Anchor::Gaze => "born where I look",
        Anchor::Ground => "born on the ground",
        Anchor::Nearest => "born on the nearest",
        Anchor::Marked => "born on the marked one",
        Anchor::Named => "born on the named one",
        Anchor::Object => "born on the object",
    }
}

fn filter_text(filter: Filter) -> &'static str {
    match filter {
        Filter::All => "acts on EVERYONE (you too)",
        Filter::Enemies => "acts on enemies",
        Filter::Allies => "acts on allies",
        Filter::Living => "acts on the living",
        Filter::Dead => "acts on the dead",
        Filter::Things => "acts on things",
        Filter::Others => "acts on everyone but you",
    }
}

fn verb_text(verb: Verb) -> &'static str {
    match verb {
        Verb::Give => "gives",
        Verb::Take => "takes away",
        Verb::Swap => "passes on",
        Verb::Guard => "guards against",
        Verb::See => "shows",
    }
}

/// The seal in one sentence per candle: `a wide sphere of ash that gives Ember; ...`.
pub fn read(seal: &Seal) -> String {
    let s = seal.resolved();
    let mut t = String::new();
    if s.spark != Spark::Now {
        t += &format!("[lights when {}] ", spark_text(s.spark));
    }
    match s.number {
        Number::Two => t += "Two × ",
        Number::Three => t += "Three × ",
        _ => {}
    }
    t += "a ";
    match s.size {
        Size::Small => t += "small ",
        Size::Wide => t += "wide ",
        Size::Vast => t += "vast ",
        Size::Normal => {}
    }
    t += form_noun(s.form);
    if let Some(m) = s.matter {
        t += &format!(" of {}", m.id());
    }
    t += &format!(" that {} {}", verb_text(s.verb), s.hour.name());
    match s.grade {
        Grade::Mild => t += " (mild)",
        Grade::Strong => t += " (strong)",
        Grade::Normal => {}
    }
    t += &format!("; {}", path_text(s.path()));
    match s.speed {
        Speed::Slow => t += " slowly",
        Speed::Fast => t += " fast",
        Speed::Normal => {}
    }
    if !s.force.is_empty() {
        t += &format!("; {}", s.force.iter().map(|f| force_text(*f)).collect::<Vec<_>>().join(" and "));
    }
    t += &format!(
        "; {}",
        if s.knot {
            "stays lit until broken or the light runs out".to_string()
        } else if s.wick == Wick::Flash {
            "in a flash".to_string()
        } else {
            format!("lasts {} s", s.wick.seconds())
        }
    );
    match s.rhythm {
        Rhythm::Drops => t += " (in pulses)",
        Rhythm::Growing => t += " (growing)",
        Rhythm::Fading => t += " (fading)",
        Rhythm::Burst => t += " (and bursts at the end)",
        Rhythm::Steady => {}
    }
    t += &format!("; {}; {}.", anchor_text(s.anchor), filter_text(s.filter));
    match s.number {
        Number::Split => t += " Splits on hit.",
        Number::Leap => t += " Leaps to two more targets.",
        _ => {}
    }
    for l in &s.links {
        let when = match l.kind {
            LinkKind::End => "AT THE END",
            LinkKind::Hit => "ON HIT",
            LinkKind::Drop => "EACH PULSE",
        };
        t += &format!(" ⟶ {when}: {}", read(&l.seal));
    }
    t
}

/// The effect of the first seal for a Circle, one line each: what it does to a target that has gathered all of its saturation.
pub fn effect(seal: &Seal, circle: i32) -> String {
    let p = power(seal, circle);
    let s = seal.resolved();
    let level = Level::of(p.per_target);
    let state = match level {
        Level::None => format!("not yet felt (gathers {} of {})", p.per_target, LIGHT_AT),
        _ => format!("{} — {}", if level == Level::Strong { "strong" } else { "light" }, s.hour.state(level)),
    };
    let damage = p.per_target * s.hour.damage_weight();
    let hurt = if s.hour.damage_weight() == 0.0 {
        "this Hour does not hurt".to_string()
    } else if damage < 0.0 {
        format!("heals {:.1} per target", -damage)
    } else {
        format!("{damage:.1} damage per target")
    };
    format!("{state}; {hurt}; {}", if p.seconds > 0.0 { format!("{} s", p.seconds) } else { "a flash".to_string() })
}
