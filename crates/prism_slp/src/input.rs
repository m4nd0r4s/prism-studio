//! `prism.input` (S13): the events the Studio forwards to the game while the Game view has
//! captured input. Names are Bevy's own (`KeyCode::KeyA` is `"KeyA"`, `MouseButton::Left` is
//! `"Left"`), so the game turns them back by reflection and this crate needs no Bevy. Positions
//! are in the game window's **logical** pixels, top left origin.

use serde_json::{Value, json};

/// One forwarded event.
#[derive(Clone, Debug, PartialEq)]
pub enum InputEvent {
    /// A key. `code` is the physical `KeyCode`'s name, `logical` the named logical key (`"Enter"`,
    /// empty for a character key), `text` the characters it produced.
    Key {
        code: String,
        logical: String,
        text: Option<String>,
        down: bool,
        repeat: bool,
    },
    /// A mouse button (`"Left"`, `"Right"`, `"Middle"`, `"Back"`, `"Forward"`, `"Other(7)"`).
    Button { button: String, down: bool },
    /// The cursor is at `(x, y)`; `dx`, `dy` is the movement since the last event.
    Move { x: f32, y: f32, dx: f32, dy: f32 },
    /// The wheel; `lines` false is pixels.
    Wheel { x: f32, y: f32, lines: bool },
    /// The cursor left the view.
    Leave,
    /// Capture ended: let go of everything this stream pressed.
    ReleaseAll,
}

impl InputEvent {
    pub fn to_json(&self) -> Value {
        match self {
            InputEvent::Key {
                code,
                logical,
                text,
                down,
                repeat,
            } => {
                json!({"t": "key", "code": code, "logical": logical, "text": text, "down": down, "repeat": repeat})
            }
            InputEvent::Button { button, down } => {
                json!({"t": "button", "button": button, "down": down})
            }
            InputEvent::Move { x, y, dx, dy } => {
                json!({"t": "move", "x": x, "y": y, "dx": dx, "dy": dy})
            }
            InputEvent::Wheel { x, y, lines } => {
                json!({"t": "wheel", "x": x, "y": y, "lines": lines})
            }
            InputEvent::Leave => json!({"t": "leave"}),
            InputEvent::ReleaseAll => json!({"t": "release"}),
        }
    }

    pub fn from_json(v: &Value) -> Option<InputEvent> {
        let s = |k: &str| v.get(k).and_then(Value::as_str).map(str::to_string);
        let f = |k: &str| v.get(k).and_then(Value::as_f64).unwrap_or(0.0) as f32;
        let b = |k: &str| v.get(k).and_then(Value::as_bool).unwrap_or(false);
        Some(match v.get("t")?.as_str()? {
            "key" => InputEvent::Key {
                code: s("code")?,
                logical: s("logical").unwrap_or_default(),
                text: s("text"),
                down: b("down"),
                repeat: b("repeat"),
            },
            "button" => InputEvent::Button {
                button: s("button")?,
                down: b("down"),
            },
            "move" => InputEvent::Move {
                x: f("x"),
                y: f("y"),
                dx: f("dx"),
                dy: f("dy"),
            },
            "wheel" => InputEvent::Wheel {
                x: f("x"),
                y: f("y"),
                lines: b("lines"),
            },
            "leave" => InputEvent::Leave,
            "release" => InputEvent::ReleaseAll,
            _ => return None,
        })
    }
}

/// The params of one `prism.input` call.
pub fn batch_to_json(seq: u64, events: &[InputEvent]) -> Value {
    json!({"seq": seq, "events": events.iter().map(InputEvent::to_json).collect::<Vec<_>>()})
}

/// The other way: the batch's sequence number and the events it understood.
pub fn batch_from_json(v: &Value) -> (u64, Vec<InputEvent>) {
    let seq = v.get("seq").and_then(Value::as_u64).unwrap_or(0);
    let events = v
        .get("events")
        .and_then(Value::as_array)
        .map(|a| a.iter().filter_map(InputEvent::from_json).collect())
        .unwrap_or_default();
    (seq, events)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_batch_survives_json() {
        let events = vec![
            InputEvent::Key {
                code: "KeyA".into(),
                logical: String::new(),
                text: Some("a".into()),
                down: true,
                repeat: false,
            },
            InputEvent::Button {
                button: "Left".into(),
                down: false,
            },
            InputEvent::Move {
                x: 10.5,
                y: 4.0,
                dx: 1.0,
                dy: -2.0,
            },
            InputEvent::Wheel {
                x: 0.0,
                y: -3.0,
                lines: true,
            },
            InputEvent::Leave,
            InputEvent::ReleaseAll,
        ];
        let (seq, back) = batch_from_json(&batch_to_json(9, &events));
        assert_eq!((seq, back), (9, events));
        assert!(InputEvent::from_json(&json!({"t": "bogus"})).is_none());
    }
}
