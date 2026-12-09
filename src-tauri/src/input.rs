use arboard::Clipboard;
use enigo::{Axis, Button, Coordinate, Direction, Enigo, Key, Keyboard, Mouse, Settings};
use std::sync::mpsc::{self, SyncSender};
use std::thread;

use crate::protocol::MonitorInfo;

#[derive(Debug, Clone)]
pub enum InputCommand {
    MouseMove {
        x_norm: f64,
        y_norm: f64,
        monitor: MonitorInfo,
    },
    MouseButton {
        button: String,
        down: bool,
        x_norm: f64,
        y_norm: f64,
        monitor: MonitorInfo,
    },
    MouseScroll {
        delta_x: i32,
        delta_y: i32,
    },
    KeyEvent {
        code: String,
        key: String,
        down: bool,
        ctrl: bool,
        alt: bool,
        shift: bool,
        meta: bool,
    },
    Combo {
        keys: Vec<String>,
    },
}

#[derive(Clone)]
pub struct InputController {
    tx: SyncSender<InputCommand>,
}

impl InputController {
    pub fn spawn() -> Self {
        let (tx, rx) = mpsc::sync_channel::<InputCommand>(512);
        thread::spawn(move || {
            let mut enigo = match Enigo::new(&Settings::default()) {
                Ok(e) => e,
                Err(err) => {
                    tracing::error!("Falha ao inicializar Enigo: {err:?}");
                    return;
                }
            };

            while let Ok(cmd) = rx.recv() {
                match cmd {
                    InputCommand::MouseMove {
                        x_norm,
                        y_norm,
                        monitor,
                    } => {
                        let (px, py) = norm_to_monitor_coords(x_norm, y_norm, &monitor);
                        let _ = enigo.move_mouse(px, py, Coordinate::Abs);
                    }
                    InputCommand::MouseButton {
                        button,
                        down,
                        x_norm,
                        y_norm,
                        monitor,
                    } => {
                        let (px, py) = norm_to_monitor_coords(x_norm, y_norm, &monitor);
                        let _ = enigo.move_mouse(px, py, Coordinate::Abs);
                        let btn = match button.as_str() {
                            "right" => Button::Right,
                            "middle" => Button::Middle,
                            _ => Button::Left,
                        };
                        let dir = if down {
                            Direction::Press
                        } else {
                            Direction::Release
                        };
                        let _ = enigo.button(btn, dir);
                    }
                    InputCommand::MouseScroll { delta_x, delta_y } => {
                        if delta_y != 0 {
                            let steps = (delta_y as f64 / 40.0).round() as i32;
                            let amount = if steps == 0 {
                                delta_y.signum()
                            } else {
                                steps.clamp(-12, 12)
                            };
                            let _ = enigo.scroll(amount, Axis::Vertical);
                        }
                        if delta_x != 0 {
                            let steps = (delta_x as f64 / 40.0).round() as i32;
                            let amount = if steps == 0 {
                                delta_x.signum()
                            } else {
                                steps.clamp(-12, 12)
                            };
                            let _ = enigo.scroll(amount, Axis::Horizontal);
                        }
                    }
                    InputCommand::KeyEvent {
                        code,
                        key,
                        down,
                        ctrl,
                        alt,
                        shift: _,
                        meta,
                    } => {
                        handle_key_event(&mut enigo, &code, &key, down, ctrl || alt || meta);
                    }
                    InputCommand::Combo { keys } => {
                        let mapped: Vec<Key> = keys
                            .iter()
                            .filter_map(|k| map_code_or_name_to_key(k))
                            .collect();
                        for k in &mapped {
                            let _ = enigo.key(*k, Direction::Press);
                        }
                        for k in mapped.iter().rev() {
                            let _ = enigo.key(*k, Direction::Release);
                        }
                    }
                }
            }
        });
        Self { tx }
    }

    pub fn send(&self, cmd: InputCommand) {
        let _ = self.tx.try_send(cmd);
    }
}

pub fn norm_to_monitor_coords(x_norm: f64, y_norm: f64, monitor: &MonitorInfo) -> (i32, i32) {
    let nx = x_norm.clamp(0.0, 1.0);
    let ny = y_norm.clamp(0.0, 1.0);
    let max_x = monitor.width.saturating_sub(1) as f64;
    let max_y = monitor.height.saturating_sub(1) as f64;
    let px = monitor.x + (nx * max_x).round() as i32;
    let py = monitor.y + (ny * max_y).round() as i32;
    (px, py)
}

fn handle_key_event(enigo: &mut Enigo, code: &str, key: &str, down: bool, has_shortcut_mod: bool) {
    let dir = if down {
        Direction::Press
    } else {
        Direction::Release
    };

    if let Some(mapped) = map_code_or_name_to_key(code) {
        let _ = enigo.key(mapped, dir);
        return;
    }

    if has_shortcut_mod {
        if let Some(mapped) = map_alphanum_key(code) {
            let _ = enigo.key(mapped, dir);
            return;
        }
    }

    // For normal printable characters (supports Portuguese accents like ç, ã, é, etc.)
    let mut chars = key.chars();
    if let (Some(ch), None) = (chars.next(), chars.next()) {
        if !ch.is_control() {
            if has_shortcut_mod {
                if let Some(mapped) = map_char_shortcut_key(ch) {
                    let _ = enigo.key(mapped, dir);
                    return;
                }
            }
            if down {
                let _ = enigo.key(Key::Unicode(ch), Direction::Click);
            }
            return;
        }
    }

    if let Some(mapped) = map_alphanum_key(code) {
        let _ = enigo.key(mapped, dir);
    }
}

pub fn map_code_or_name_to_key(code: &str) -> Option<Key> {
    match code {
        "Enter" | "NumpadEnter" => Some(Key::Return),
        "Escape" => Some(Key::Escape),
        "Backspace" => Some(Key::Backspace),
        "Tab" => Some(Key::Tab),
        "Space" => Some(Key::Space),
        "Delete" => Some(Key::Delete),
        "Home" => Some(Key::Home),
        "End" => Some(Key::End),
        "PageUp" => Some(Key::PageUp),
        "PageDown" => Some(Key::PageDown),
        "ArrowUp" => Some(Key::UpArrow),
        "ArrowDown" => Some(Key::DownArrow),
        "ArrowLeft" => Some(Key::LeftArrow),
        "ArrowRight" => Some(Key::RightArrow),
        "ShiftLeft" | "ShiftRight" | "Shift" => Some(Key::Shift),
        "ControlLeft" | "ControlRight" | "Ctrl" | "Control" => Some(Key::Control),
        "AltLeft" | "AltRight" | "Alt" => Some(Key::Alt),
        "MetaLeft" | "MetaRight" | "Meta" | "Win" => Some(Key::Meta),
        "CapsLock" => Some(Key::CapsLock),
        "F1" => Some(Key::F1),
        "F2" => Some(Key::F2),
        "F3" => Some(Key::F3),
        "F4" => Some(Key::F4),
        "F5" => Some(Key::F5),
        "F6" => Some(Key::F6),
        "F7" => Some(Key::F7),
        "F8" => Some(Key::F8),
        "F9" => Some(Key::F9),
        "F10" => Some(Key::F10),
        "F11" => Some(Key::F11),
        "F12" => Some(Key::F12),
        _ => None,
    }
}

#[cfg(target_os = "windows")]
fn map_alphanum_key(code: &str) -> Option<Key> {
    match code {
        "KeyA" => Some(Key::A),
        "KeyB" => Some(Key::B),
        "KeyC" => Some(Key::C),
        "KeyD" => Some(Key::D),
        "KeyE" => Some(Key::E),
        "KeyF" => Some(Key::F),
        "KeyG" => Some(Key::G),
        "KeyH" => Some(Key::H),
        "KeyI" => Some(Key::I),
        "KeyJ" => Some(Key::J),
        "KeyK" => Some(Key::K),
        "KeyL" => Some(Key::L),
        "KeyM" => Some(Key::M),
        "KeyN" => Some(Key::N),
        "KeyO" => Some(Key::O),
        "KeyP" => Some(Key::P),
        "KeyQ" => Some(Key::Q),
        "KeyR" => Some(Key::R),
        "KeyS" => Some(Key::S),
        "KeyT" => Some(Key::T),
        "KeyU" => Some(Key::U),
        "KeyV" => Some(Key::V),
        "KeyW" => Some(Key::W),
        "KeyX" => Some(Key::X),
        "KeyY" => Some(Key::Y),
        "KeyZ" => Some(Key::Z),
        "Digit0" => Some(Key::Num0),
        "Digit1" => Some(Key::Num1),
        "Digit2" => Some(Key::Num2),
        "Digit3" => Some(Key::Num3),
        "Digit4" => Some(Key::Num4),
        "Digit5" => Some(Key::Num5),
        "Digit6" => Some(Key::Num6),
        "Digit7" => Some(Key::Num7),
        "Digit8" => Some(Key::Num8),
        "Digit9" => Some(Key::Num9),
        _ => None,
    }
}

#[cfg(not(target_os = "windows"))]
fn map_alphanum_key(code: &str) -> Option<Key> {
    if let Some(rest) = code.strip_prefix("Key") {
        let ch = rest.chars().next()?.to_ascii_lowercase();
        return Some(Key::Unicode(ch));
    }
    if let Some(rest) = code.strip_prefix("Digit") {
        let ch = rest.chars().next()?;
        return Some(Key::Unicode(ch));
    }
    None
}

fn map_char_shortcut_key(ch: char) -> Option<Key> {
    let lower = ch.to_ascii_lowercase();
    if lower.is_ascii_alphabetic() {
        let code = format!("Key{}", lower.to_ascii_uppercase());
        return map_alphanum_key(&code);
    }
    if lower.is_ascii_digit() {
        let code = format!("Digit{lower}");
        return map_alphanum_key(&code);
    }
    None
}

pub fn read_clipboard_text() -> Result<String, String> {
    let mut cb = Clipboard::new().map_err(|e| format!("Erro ao abrir clipboard: {e}"))?;
    cb.get_text()
        .map_err(|e| format!("Clipboard sem texto ou indisponível: {e}"))
}

pub fn write_clipboard_text(text: &str) -> Result<(), String> {
    let mut cb = Clipboard::new().map_err(|e| format!("Erro ao abrir clipboard: {e}"))?;
    cb.set_text(text.to_string())
        .map_err(|e| format!("Erro ao gravar clipboard: {e}"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalized_coordinates_clamp_and_offset() {
        let m = MonitorInfo {
            index: 1,
            name: "Secondary".into(),
            width: 1920,
            height: 1080,
            x: 1920,
            y: 0,
            is_primary: false,
        };
        assert_eq!(norm_to_monitor_coords(0.0, 0.0, &m), (1920, 0));
        assert_eq!(norm_to_monitor_coords(1.0, 1.0, &m), (3839, 1079));
        assert_eq!(norm_to_monitor_coords(0.5, 0.5, &m), (2880, 540));
    }

    #[test]
    fn maps_common_keys() {
        assert_eq!(map_code_or_name_to_key("Enter"), Some(Key::Return));
        assert_eq!(map_code_or_name_to_key("ControlLeft"), Some(Key::Control));
        assert_eq!(map_code_or_name_to_key("F5"), Some(Key::F5));
    }
}
