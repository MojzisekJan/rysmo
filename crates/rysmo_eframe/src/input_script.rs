//! Native workflow replay shared in syntax with the Bevy host's input script.
//!
//! Set `RYSMO_INPUT_SCRIPT` to a text file. Commands are delivered as egui events,
//! so they exercise the same UI and editor input paths as physical input.
//! `pause N` waits at least N wall-clock milliseconds before replay continues.
//! `sample X Y LABEL` moves the pointer and logs the resulting editor frame.
//! `open PATH` and `save PATH` exercise native asynchronous document I/O without
//! opening an operating-system file picker.
//! `close` requests a normal native window close; `exit` waits for pending host
//! work, then bypasses the unsaved-changes guard for scripted shutdown.

use eframe::egui::{self, Event, Key, Modifiers, PointerButton, Pos2, Vec2};
use std::collections::VecDeque;
use std::time::{Duration, Instant};

pub struct Script {
    frames: VecDeque<Frame>,
    paused_until: Option<Instant>,
}

pub enum Action {
    Open(String),
    Save(String),
    Log(String),
    Screenshot(String),
    RequestClose,
    Exit,
}

pub struct Frame {
    pub events: Vec<Event>,
    pub modifiers: Modifiers,
    pub action: Option<Action>,
    pub active: bool,
    pub repaint_after: Option<Duration>,
}

impl Frame {
    /// Replace physical input before egui consumes it for this frame.
    pub fn inject(&self, input: &mut egui::RawInput) {
        input.events.clear();
        input.events.push(Event::ModifiersChanged(self.modifiers));
        input.events.extend(self.events.iter().cloned());
    }
}

impl Script {
    pub fn from_env() -> Result<Option<Self>, String> {
        let Some(path) = std::env::var_os("RYSMO_INPUT_SCRIPT") else { return Ok(None) };
        let text =
            std::fs::read_to_string(&path).map_err(|e| format!("cannot read {}: {e}", path.to_string_lossy()))?;
        let mut script = parse(&text)?;
        for _ in 0..30 {
            script.frames.push_front(Frame { active: true, ..Frame::default() });
        }
        Ok(Some(script))
    }

    pub fn next_frame(&mut self) -> Option<Frame> {
        if let Some(deadline) = self.paused_until {
            let remaining = deadline.saturating_duration_since(Instant::now());
            if !remaining.is_zero() {
                return Some(Frame { active: false, repaint_after: Some(remaining), ..Frame::default() });
            }
            self.paused_until = None;
        }
        let mut frame = self.frames.pop_front()?;
        if let Some(delay) = frame.repaint_after {
            self.paused_until = Some(Instant::now() + delay);
        }
        frame.active = frame.repaint_after.is_none() && !self.frames.is_empty();
        Some(frame)
    }
}

impl Default for Frame {
    fn default() -> Self {
        Self { events: Vec::new(), modifiers: Modifiers::NONE, action: None, active: false, repaint_after: None }
    }
}

fn parse(text: &str) -> Result<Script, String> {
    let mut frames = VecDeque::new();
    let mut pointer = Pos2::ZERO;
    let mut modifiers = Modifiers::NONE;
    let mut current_events = Vec::new();
    let mut held_buttons = Vec::new();
    let mut held_keys = Vec::new();

    for (line_index, line) in text.lines().enumerate() {
        let line = line.split('#').next().unwrap_or("").trim();
        if line.is_empty() {
            continue;
        }
        let (command, args) = line.split_once(' ').unwrap_or((line, ""));
        let args = args.trim();
        let error = |message: &str| format!("line {}: {message}", line_index + 1);
        let numbers = || -> Result<Vec<f32>, String> {
            args.split_whitespace().map(|s| s.parse().map_err(|_| error(&format!("invalid number {s}")))).collect()
        };
        let at = |values: &[f32], n: usize| values.get(n).copied().ok_or_else(|| error("missing value"));
        match command {
            "wait" => wait(&mut frames, numbers()?.first().copied().unwrap_or(0.).max(0.) as u32, modifiers),
            "pause" => {
                let millis = args.parse::<u64>().map_err(|_| error("pause needs milliseconds"))?;
                frames.push_back(Frame {
                    modifiers,
                    repaint_after: Some(Duration::from_millis(millis)),
                    ..Frame::default()
                });
            }
            "move" => {
                let v = numbers()?;
                pointer = Pos2::new(at(&v, 0)?, at(&v, 1)?);
                current_events.push(Event::PointerMoved(pointer));
                flush(&mut current_events, &mut frames, None, modifiers);
            }
            "sample" => {
                let mut parts = args.split_whitespace();
                let x = parts.next().and_then(|part| part.parse().ok()).ok_or_else(|| error("sample needs x"))?;
                let y = parts.next().and_then(|part| part.parse().ok()).ok_or_else(|| error("sample needs y"))?;
                pointer = Pos2::new(x, y);
                let label = parts.collect::<Vec<_>>().join(" ");
                if label.is_empty() {
                    return Err(error("sample needs a label"));
                }
                current_events.push(Event::PointerMoved(pointer));
                flush(&mut current_events, &mut frames, Some(Action::Log(label)), modifiers);
            }
            "press" | "release" => {
                let button = pointer_button(args).ok_or_else(|| error("unknown pointer button"))?;
                let pressed = command == "press";
                if pressed && !held_buttons.contains(&button) {
                    held_buttons.push(button);
                } else if !pressed {
                    held_buttons.retain(|held| *held != button);
                }
                current_events.push(Event::PointerButton { pos: pointer, button, pressed, modifiers });
                flush(&mut current_events, &mut frames, None, modifiers);
            }
            "click" | "dclick" => {
                let v = numbers()?;
                pointer = Pos2::new(at(&v, 0)?, at(&v, 1)?);
                current_events.push(Event::PointerMoved(pointer));
                flush(&mut current_events, &mut frames, None, modifiers);
                wait(&mut frames, 2, modifiers);
                for _ in 0..if command == "click" { 1 } else { 2 } {
                    for pressed in [true, false] {
                        current_events.push(Event::PointerButton {
                            pos: pointer,
                            button: PointerButton::Primary,
                            pressed,
                            modifiers,
                        });
                        flush(&mut current_events, &mut frames, None, modifiers);
                        wait(&mut frames, 1, modifiers);
                    }
                }
                wait(&mut frames, 2, modifiers);
            }
            "drag" => {
                let v = numbers()?;
                let start = Pos2::new(at(&v, 0)?, at(&v, 1)?);
                let end = Pos2::new(at(&v, 2)?, at(&v, 3)?);
                let count = v.get(4).copied().unwrap_or(8.).max(1.) as u32;
                pointer = start;
                current_events.push(Event::PointerMoved(pointer));
                flush(&mut current_events, &mut frames, None, modifiers);
                wait(&mut frames, 2, modifiers);
                current_events.push(Event::PointerButton {
                    pos: pointer,
                    button: PointerButton::Primary,
                    pressed: true,
                    modifiers,
                });
                flush(&mut current_events, &mut frames, None, modifiers);
                for i in 1..=count {
                    pointer = start.lerp(end, i as f32 / count as f32);
                    current_events.push(Event::PointerMoved(pointer));
                    flush(&mut current_events, &mut frames, None, modifiers);
                }
                current_events.push(Event::PointerButton {
                    pos: pointer,
                    button: PointerButton::Primary,
                    pressed: false,
                    modifiers,
                });
                flush(&mut current_events, &mut frames, None, modifiers);
                wait(&mut frames, 2, modifiers);
            }
            "wheel" => {
                let v = numbers()?;
                pointer = Pos2::new(at(&v, 0)?, at(&v, 1)?);
                current_events.extend([
                    Event::PointerMoved(pointer),
                    Event::MouseWheel {
                        unit: egui::MouseWheelUnit::Line,
                        delta: Vec2::new(0., at(&v, 2)?),
                        phase: egui::TouchPhase::Move,
                        source: egui::MouseWheelSource::Unknown,
                        modifiers,
                    },
                ]);
                flush(&mut current_events, &mut frames, None, modifiers);
            }
            "touch" => {
                let mut parts = args.split_whitespace();
                let id = parts.next().and_then(|v| v.parse::<u64>().ok()).ok_or_else(|| error("touch needs an id"))?;
                let phase = match parts.next() {
                    Some("start") => egui::TouchPhase::Start,
                    Some("move") => egui::TouchPhase::Move,
                    Some("end") => egui::TouchPhase::End,
                    _ => return Err(error("touch phase must be start, move or end")),
                };
                let x = parts.next().and_then(|v| v.parse::<f32>().ok()).ok_or_else(|| error("touch needs x"))?;
                let y = parts.next().and_then(|v| v.parse::<f32>().ok()).ok_or_else(|| error("touch needs y"))?;
                if parts.next().is_some() {
                    return Err(error("unexpected touch argument"));
                }
                let pos = Pos2::new(x, y);
                if phase == egui::TouchPhase::Start {
                    pointer = pos;
                }
                current_events.push(Event::Touch {
                    device_id: egui::TouchDeviceId(1),
                    id: egui::TouchId(id),
                    phase,
                    pos,
                    force: None,
                });
                flush(&mut current_events, &mut frames, None, modifiers);
                wait(&mut frames, 1, modifiers);
            }
            "swipe" => {
                let v = numbers()?;
                let id = at(&v, 0)?.max(0.) as u64;
                let start = Pos2::new(at(&v, 1)?, at(&v, 2)?);
                let end = Pos2::new(at(&v, 3)?, at(&v, 4)?);
                let count = v.get(5).copied().unwrap_or(8.).max(1.) as u32;
                for (phase, pos) in std::iter::once((egui::TouchPhase::Start, start))
                    .chain((1..=count).map(|i| (egui::TouchPhase::Move, start.lerp(end, i as f32 / count as f32))))
                    .chain(std::iter::once((egui::TouchPhase::End, end)))
                {
                    current_events.push(Event::Touch {
                        device_id: egui::TouchDeviceId(1),
                        id: egui::TouchId(id),
                        phase,
                        pos,
                        force: None,
                    });
                    flush(&mut current_events, &mut frames, None, modifiers);
                    wait(&mut frames, 1, modifiers);
                }
            }
            "key" | "hold" | "unhold" => {
                let key = key(args).ok_or_else(|| error("unknown key"))?;
                let pressed = command != "unhold";
                if command == "hold" && !held_keys.contains(&key) {
                    held_keys.push(key);
                } else if command == "unhold" {
                    held_keys.retain(|held| *held != key);
                }
                set_modifier(&mut modifiers, key, pressed);
                current_events.push(Event::Key { key, physical_key: Some(key), pressed, repeat: false, modifiers });
                // egui's native backends emit both the physical key event and
                // text input for Space. The shared editor uses the latter for
                // its Select-tool shortcut, so keep scripted input equivalent.
                if key == Key::Space && pressed {
                    current_events.push(Event::Text(" ".into()));
                }
                flush(&mut current_events, &mut frames, None, modifiers);
                if command == "key" {
                    wait(&mut frames, 1, modifiers);
                    set_modifier(&mut modifiers, key, false);
                    current_events.push(Event::Key {
                        key,
                        physical_key: Some(key),
                        pressed: false,
                        repeat: false,
                        modifiers,
                    });
                    flush(&mut current_events, &mut frames, None, modifiers);
                }
            }
            "type" => {
                current_events.push(Event::Text(args.to_owned()));
                flush(&mut current_events, &mut frames, None, modifiers);
            }
            "open" | "save" | "log" | "shot" => {
                let action = match command {
                    "open" => Action::Open(args.to_owned()),
                    "save" => Action::Save(args.to_owned()),
                    "log" => Action::Log(args.to_owned()),
                    _ => Action::Screenshot(args.to_owned()),
                };
                flush(&mut current_events, &mut frames, Some(action), modifiers);
                if command == "shot" {
                    wait(&mut frames, 10, modifiers);
                }
            }
            "close" => flush(&mut current_events, &mut frames, Some(Action::RequestClose), modifiers),
            "exit" => flush(&mut current_events, &mut frames, Some(Action::Exit), modifiers),
            _ => return Err(error(&format!("unknown command {command}"))),
        }
    }
    for button in held_buttons {
        current_events.push(Event::PointerButton { pos: pointer, button, pressed: false, modifiers });
    }
    for key in held_keys {
        set_modifier(&mut modifiers, key, false);
        current_events.push(Event::Key { key, physical_key: Some(key), pressed: false, repeat: false, modifiers });
    }
    if !current_events.is_empty() {
        flush(&mut current_events, &mut frames, None, modifiers);
    }
    Ok(Script { frames, paused_until: None })
}

fn pointer_button(name: &str) -> Option<PointerButton> {
    Some(match name {
        "left" => PointerButton::Primary,
        "right" => PointerButton::Secondary,
        "middle" => PointerButton::Middle,
        _ => return None,
    })
}

fn flush(events: &mut Vec<Event>, frames: &mut VecDeque<Frame>, action: Option<Action>, modifiers: Modifiers) {
    frames.push_back(Frame { events: std::mem::take(events), modifiers, action, active: true, repaint_after: None });
}

fn wait(frames: &mut VecDeque<Frame>, count: u32, modifiers: Modifiers) {
    for _ in 0..count {
        frames.push_back(Frame { modifiers, active: true, ..Frame::default() });
    }
}

fn key(name: &str) -> Option<Key> {
    Some(match name {
        "Enter" => Key::Enter,
        "Escape" => Key::Escape,
        "Tab" => Key::Tab,
        "Backspace" => Key::Backspace,
        "Delete" => Key::Delete,
        "Space" => Key::Space,
        "ShiftLeft" => Key::ShiftLeft,
        "ControlLeft" => Key::ControlLeft,
        "AltLeft" => Key::AltLeft,
        "SuperLeft" => Key::SuperLeft,
        "Comma" => Key::Comma,
        "Period" => Key::Period,
        "Minus" => Key::Minus,
        "Slash" => Key::Slash,
        "ArrowUp" => Key::ArrowUp,
        "ArrowDown" => Key::ArrowDown,
        "ArrowLeft" => Key::ArrowLeft,
        "ArrowRight" => Key::ArrowRight,
        "F1" => Key::F1,
        _ if name.starts_with("Key") && name.len() == 4 => match name.as_bytes()[3] {
            b'A'..=b'Z' => [
                Key::A,
                Key::B,
                Key::C,
                Key::D,
                Key::E,
                Key::F,
                Key::G,
                Key::H,
                Key::I,
                Key::J,
                Key::K,
                Key::L,
                Key::M,
                Key::N,
                Key::O,
                Key::P,
                Key::Q,
                Key::R,
                Key::S,
                Key::T,
                Key::U,
                Key::V,
                Key::W,
                Key::X,
                Key::Y,
                Key::Z,
            ][(name.as_bytes()[3] - b'A') as usize],
            _ => return None,
        },
        _ if name.starts_with("Digit") && name.len() == 6 => match name.as_bytes()[5] {
            b'0'..=b'9' => [
                Key::Num0,
                Key::Num1,
                Key::Num2,
                Key::Num3,
                Key::Num4,
                Key::Num5,
                Key::Num6,
                Key::Num7,
                Key::Num8,
                Key::Num9,
            ][(name.as_bytes()[5] - b'0') as usize],
            _ => return None,
        },
        _ => return None,
    })
}

fn set_modifier(modifiers: &mut Modifiers, key: Key, pressed: bool) {
    match key {
        Key::ShiftLeft | Key::ShiftRight => modifiers.shift = pressed,
        Key::ControlLeft | Key::ControlRight => modifiers.ctrl = pressed,
        Key::AltLeft | Key::AltRight => modifiers.alt = pressed,
        Key::SuperLeft | Key::SuperRight => modifiers.mac_cmd = pressed,
        _ => {}
    }
    modifiers.command = modifiers.ctrl || modifiers.mac_cmd;
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn supports_shared_script_commands_and_modifiers() {
        let mut script = parse("move 10 20\nclick 30 40\nhold ControlLeft\nkey KeyZ\nunhold ControlLeft\nsave out.rysmo\nshot out.png\nclose\nexit").unwrap();
        assert_eq!(script.next_frame().unwrap().events, [Event::PointerMoved(Pos2::new(10., 20.))]);
        assert!(script.next_frame().unwrap().active);
        let mut requested_close = false;
        while let Some(frame) = script.next_frame() {
            requested_close |= matches!(frame.action, Some(Action::RequestClose));
        }
        assert!(requested_close);
        let mut script = parse("hold ControlLeft\nkey KeyZ").unwrap();
        let _ = script.next_frame().unwrap();
        let key_frame = script.next_frame().unwrap();
        assert!(key_frame.modifiers.ctrl);
        assert!(
            matches!(key_frame.events.first(), Some(Event::Key { key: Key::Z, pressed: true, modifiers, .. }) if modifiers.ctrl)
        );
        let _ = script.next_frame().unwrap();
        let key_release = script.next_frame().unwrap();
        assert!(matches!(key_release.events.first(), Some(Event::Key { key: Key::Z, pressed: false, .. })));
        let modifier_release = script.next_frame().unwrap();
        assert!(
            matches!(modifier_release.events.first(), Some(Event::Key { key: Key::ControlLeft, pressed: false, modifiers, .. }) if !modifiers.ctrl)
        );
        assert!(script.next_frame().is_none());
    }

    #[test]
    fn open_and_save_commands_keep_the_supplied_path() {
        let mut script = parse("open /tmp/source.rysmo\nsave /tmp/copy.rysmo").unwrap();
        assert!(matches!(script.next_frame().unwrap().action, Some(Action::Open(path)) if path == "/tmp/source.rysmo"));
        assert!(matches!(script.next_frame().unwrap().action, Some(Action::Save(path)) if path == "/tmp/copy.rysmo"));
    }

    #[test]
    fn space_key_replay_includes_text_for_the_select_tool_shortcut() {
        let mut script = parse("key Space").unwrap();
        let frame = script.next_frame().unwrap();
        assert!(matches!(frame.events.as_slice(), [
            Event::Key { key: Key::Space, pressed: true, .. },
            Event::Text(text),
        ] if text == " "));
        assert!(script.next_frame().unwrap().events.is_empty());
        let release = script.next_frame().unwrap();
        assert!(matches!(release.events.as_slice(), [Event::Key { key: Key::Space, pressed: false, .. }]));
    }

    #[test]
    fn replays_touch_and_swipe_as_raw_touch_events() {
        let mut script =
            parse("touch 4 start 10 20\ntouch 4 move 15 25\ntouch 4 end 15 25\nswipe 8 0 0 80 40 2").unwrap();
        for expected in [egui::TouchPhase::Start, egui::TouchPhase::Move, egui::TouchPhase::End] {
            let frame = script.next_frame().unwrap();
            assert!(
                matches!(frame.events.first(), Some(Event::Touch { id: egui::TouchId(4), phase, .. }) if *phase == expected)
            );
            let _ = script.next_frame().unwrap();
        }
        let start = script.next_frame().unwrap();
        assert!(matches!(
            start.events.first(),
            Some(Event::Touch { id: egui::TouchId(8), phase: egui::TouchPhase::Start, .. })
        ));
    }

    #[test]
    fn rejects_malformed_commands_with_line_number() {
        let error = parse("wait 1\nclick nope 2").err().unwrap();
        assert!(error.starts_with("line 2:"));
    }

    #[test]
    fn pause_uses_wall_clock_and_does_not_request_an_immediate_repaint() {
        let mut script = parse("move 10 20\npause 16\nmove 30 40").unwrap();
        assert!(script.next_frame().unwrap().active);
        let pause = script.next_frame().unwrap();
        assert!(!pause.active);
        assert_eq!(pause.repaint_after, Some(Duration::from_millis(16)));
        let early_repaint = script.next_frame().unwrap();
        assert!(!early_repaint.active);
        assert!(early_repaint.events.is_empty());
        assert!(early_repaint.repaint_after.is_some_and(|remaining| !remaining.is_zero()));
        std::thread::sleep(Duration::from_millis(20));
        assert!(
            matches!(script.next_frame().unwrap().events.first(), Some(Event::PointerMoved(pos)) if *pos == Pos2::new(30., 40.))
        );
    }

    #[test]
    fn sample_logs_the_same_frame_as_its_pointer_event() {
        let mut script = parse("sample 10 20 pointer-001").unwrap();
        let frame = script.next_frame().unwrap();
        assert!(matches!(frame.events.first(), Some(Event::PointerMoved(pos)) if *pos == Pos2::new(10., 20.)));
        assert!(matches!(frame.action, Some(Action::Log(label)) if label == "pointer-001"));
    }

    #[test]
    fn injects_pointer_events_and_modifiers_into_raw_input() {
        let mut script = parse("move 42 17").unwrap();
        let frame = script.next_frame().unwrap();
        let mut input = egui::RawInput { events: vec![Event::Copy], ..Default::default() };

        frame.inject(&mut input);

        assert_eq!(input.events, [Event::ModifiersChanged(Modifiers::NONE), Event::PointerMoved(Pos2::new(42., 17.))]);
    }

    #[test]
    fn wheel_command_uses_shared_line_units_without_scaling() {
        let mut script = parse("wheel 640 420 4.5").unwrap();
        let frame = script.next_frame().unwrap();
        assert!(
            matches!(frame.events.get(1), Some(Event::MouseWheel { unit: egui::MouseWheelUnit::Line, delta, .. }) if delta.y == 4.5)
        );
    }
}
