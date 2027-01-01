//! Cross-platform input handling built on `gizlet-device-input`:
//! - Gizlet OS (`evdev` feature): mtime-gated `/dev/input` rescan (zero 2s hitch!)
//! - macOS / Windows (`raylib` feature): gamepad + keyboard + desktop F-key shortcuts + mouse light direction
//! - WASM (`wasm32-unknown-emscripten`): `/sdk/input/1.js` `guest().poll()`

use gizlet_device_input::{self as device, Button as GButton, Frame, InputConfig, BUTTONS};
use rag_core::libretro::{
    RETRO_DEVICE_ID_JOYPAD_A, RETRO_DEVICE_ID_JOYPAD_B, RETRO_DEVICE_ID_JOYPAD_DOWN,
    RETRO_DEVICE_ID_JOYPAD_L, RETRO_DEVICE_ID_JOYPAD_LEFT, RETRO_DEVICE_ID_JOYPAD_R,
    RETRO_DEVICE_ID_JOYPAD_RIGHT, RETRO_DEVICE_ID_JOYPAD_SELECT, RETRO_DEVICE_ID_JOYPAD_START,
    RETRO_DEVICE_ID_JOYPAD_UP, RETRO_DEVICE_ID_JOYPAD_X, RETRO_DEVICE_ID_JOYPAD_Y,
};
use raylib_sys as ffi;
use rayui::geom::Dir;
#[cfg(not(feature = "gizlet-os"))]
use rayui::platform::input::{Pointer, TextInput};
use rayui::platform::input::{Action, Input as UiInput};

const STEER: f32 = 0.55;

#[derive(Clone, Copy, Debug, Default)]
pub struct HotkeyEvents {
    pub toggle_overlay: bool,
    pub open_rewind: bool,
    pub start_replay: bool,
    pub toggle_bullet: bool,
    pub cycle_display: bool,
    pub cycle_view: i8,
    pub quick_save: bool,
    pub quick_load: bool,
    pub take_screenshot: bool,
    pub r2_held: bool,
    pub r2_pressed: bool,
}

pub struct RagControls {
    input: device::Input,
    cur: [bool; BUTTONS],
    prev: [bool; BUTTONS],
    taps: [bool; BUTTONS],
    held_dir: [f32; 4],
    repeat_dir: [bool; 4],
    pub left_stick: (f32, f32),
    pub right_stick: (f32, f32),
    pub swap_ab: bool,
    #[cfg(not(feature = "gizlet-os"))]
    mouse_down: bool,
    #[cfg(all(target_os = "linux", feature = "gizlet-os"))]
    evdev_mtime: Option<std::time::SystemTime>,
    #[cfg(all(target_os = "linux", feature = "gizlet-os"))]
    evdev_checked: f64,
    #[cfg(all(target_os = "linux", feature = "gizlet-os"))]
    evdev_scan_time: f64,
}

impl RagControls {
    pub fn new() -> Self {
        let swap = std::env::var("GIZLET_SWAP_AB").is_ok_and(|v| v == "1");
        let mut config = InputConfig::load_mapping();
        config.swap_ab(swap);
        let swap_ab = swap && !config.from_file;
        Self {
            input: device::Input::new(config),
            cur: [false; BUTTONS],
            prev: [false; BUTTONS],
            taps: [false; BUTTONS],
            held_dir: [0.0; 4],
            repeat_dir: [false; 4],
            left_stick: (0.0, 0.0),
            right_stick: (0.0, 0.0),
            swap_ab,
            #[cfg(not(feature = "gizlet-os"))]
            mouse_down: false,
            #[cfg(all(target_os = "linux", feature = "gizlet-os"))]
            evdev_mtime: None,
            #[cfg(all(target_os = "linux", feature = "gizlet-os"))]
            evdev_checked: -10.0,
            #[cfg(all(target_os = "linux", feature = "gizlet-os"))]
            evdev_scan_time: 0.0,
        }
    }

    pub fn poll(&mut self, dt: f32, now: f64) -> HotkeyEvents {
        #[cfg(all(target_os = "linux", feature = "gizlet-os"))]
        let read_time = {
            if now - self.evdev_checked >= 2.0 {
                self.evdev_checked = now;
                let mtime = std::fs::metadata("/dev/input").and_then(|m| m.modified()).ok();
                if self.evdev_mtime.is_none() {
                    self.evdev_mtime = mtime;
                } else if mtime != self.evdev_mtime {
                    self.evdev_mtime = mtime;
                    self.evdev_scan_time += 3.0;
                }
            }
            self.evdev_scan_time
        };
        #[cfg(not(all(target_os = "linux", feature = "gizlet-os")))]
        let read_time = now;

        let frame = self.input.read(read_time);
        self.apply_frame(&frame, dt);
        self.poll_hotkeys()
    }

    fn apply_frame(&mut self, frame: &Frame, dt: f32) {
        let mut buttons = frame.mapped.buttons;
        self.left_stick = frame.mapped.sticks[0];
        self.right_stick = frame.mapped.sticks[1];
        let steer = STEER.max(self.input.config.deadzone[0]);
        let raw = frame.mapped.raw[0];
        if raw.1 < -steer { buttons[GButton::Up as usize] = true; }
        if raw.1 > steer { buttons[GButton::Down as usize] = true; }
        if raw.0 < -steer { buttons[GButton::Left as usize] = true; }
        if raw.0 > steer { buttons[GButton::Right as usize] = true; }

        self.prev = self.cur;
        self.cur = buttons;
        self.taps = frame.presses;

        let dirs = [GButton::Up, GButton::Down, GButton::Left, GButton::Right];
        for (i, d) in dirs.iter().enumerate() {
            let down = self.cur[*d as usize];
            if !down {
                self.held_dir[i] = 0.0;
                self.repeat_dir[i] = false;
            } else {
                const FIRST: f32 = 0.34;
                const EVERY: f32 = 0.095;
                let prev_h = self.held_dir[i];
                let next_h = prev_h + dt;
                self.repeat_dir[i] = prev_h >= FIRST
                    && ((prev_h - FIRST) / EVERY).floor() != ((next_h - FIRST) / EVERY).floor();
                self.held_dir[i] = next_h;
            }
        }
    }

    fn poll_hotkeys(&mut self) -> HotkeyEvents {
        let mut hk = HotkeyEvents::default();

        // Simple zero-combo handheld RAG controls (identical across NES / GB / GBC / GBA):
        // - L2: toggle the native rayui menu (rewind, replay, filters, saves, quit all inside)
        // - R2: hold/press for Fast Forward / Bullet Time / Rewind (configured in System tab)
        // - Right Stick: tilt to orbit 3D diorama & shadows; click (R3) to cycle 3D views
        // All other buttons (D-pad, A/B/X/Y, L1/R1, Select, Start) stay 100% pure game inputs.
        hk.toggle_overlay = self.pressed(GButton::L2);
        hk.r2_held = self.down(GButton::R2);
        hk.r2_pressed = self.pressed(GButton::R2);
        if self.pressed(GButton::R3) {
            hk.cycle_view = 1;
        }

        // Desktop / browser keyboard convenience shortcuts (F1-F12 / Escape) when window is ready.
        #[cfg(not(feature = "gizlet-os"))]
        unsafe {
            if ffi::IsWindowReady() {
                if ffi::IsKeyPressed(ffi::KeyboardKey::KEY_F1 as i32)
                    || ffi::IsKeyPressed(ffi::KeyboardKey::KEY_ESCAPE as i32)
                {
                    hk.toggle_overlay = true;
                }
                if ffi::IsKeyPressed(ffi::KeyboardKey::KEY_F2 as i32) {
                    hk.open_rewind = true;
                }
                if ffi::IsKeyPressed(ffi::KeyboardKey::KEY_F3 as i32) {
                    hk.start_replay = true;
                }
                if ffi::IsKeyPressed(ffi::KeyboardKey::KEY_F4 as i32) {
                    hk.toggle_bullet = true;
                }
                if ffi::IsKeyPressed(ffi::KeyboardKey::KEY_F5 as i32) {
                    hk.quick_save = true;
                }
                if ffi::IsKeyPressed(ffi::KeyboardKey::KEY_F7 as i32) {
                    hk.quick_load = true;
                }
                if ffi::IsKeyPressed(ffi::KeyboardKey::KEY_F8 as i32) {
                    hk.cycle_display = true;
                }
                if ffi::IsKeyPressed(ffi::KeyboardKey::KEY_F9 as i32) {
                    hk.cycle_view = 1;
                }
                if ffi::IsKeyPressed(ffi::KeyboardKey::KEY_F12 as i32) {
                    hk.take_screenshot = true;
                }
                if ffi::IsKeyDown(ffi::KeyboardKey::KEY_TAB as i32) {
                    hk.r2_held = true;
                }
            }
        }

        hk
    }

    pub fn down(&self, b: GButton) -> bool {
        self.cur[b as usize]
    }

    pub fn pressed(&self, b: GButton) -> bool {
        (self.cur[b as usize] && !self.prev[b as usize]) || self.taps[b as usize]
    }

    pub fn nav(&self, b: GButton) -> bool {
        let dir_idx = match b {
            GButton::Up => Some(0),
            GButton::Down => Some(1),
            GButton::Left => Some(2),
            GButton::Right => Some(3),
            _ => None,
        };
        self.pressed(b) || dir_idx.is_some_and(|i| self.repeat_dir[i])
    }

    /// Encode current Gizlet controls into a standard 16-bit Libretro Joypad bitmask.
    pub fn to_libretro_bits(&self) -> u16 {
        let mut bits = 0u16;
        let pairs = [
            (GButton::B, RETRO_DEVICE_ID_JOYPAD_B),
            (GButton::Y, RETRO_DEVICE_ID_JOYPAD_Y),
            (GButton::Select, RETRO_DEVICE_ID_JOYPAD_SELECT),
            (GButton::Start, RETRO_DEVICE_ID_JOYPAD_START),
            (GButton::Up, RETRO_DEVICE_ID_JOYPAD_UP),
            (GButton::Down, RETRO_DEVICE_ID_JOYPAD_DOWN),
            (GButton::Left, RETRO_DEVICE_ID_JOYPAD_LEFT),
            (GButton::Right, RETRO_DEVICE_ID_JOYPAD_RIGHT),
            (GButton::A, RETRO_DEVICE_ID_JOYPAD_A),
            (GButton::X, RETRO_DEVICE_ID_JOYPAD_X),
            (GButton::L1, RETRO_DEVICE_ID_JOYPAD_L),
            (GButton::R1, RETRO_DEVICE_ID_JOYPAD_R),
        ];
        for (gb, rid) in pairs {
            if self.down(gb) {
                bits |= 1u16 << rid;
            }
        }
        bits
    }

    /// Directional movement vector for HD-2D virtual camera parallax.
    pub fn parallax_move(&self) -> (f32, f32) {
        if self.left_stick.0.abs() > 0.1 || self.left_stick.1.abs() > 0.1 {
            return self.left_stick;
        }
        let mut x = 0.0f32;
        let mut y = 0.0f32;
        if self.down(GButton::Left) { x -= 1.0; }
        if self.down(GButton::Right) { x += 1.0; }
        if self.down(GButton::Up) { y -= 1.0; }
        if self.down(GButton::Down) { y += 1.0; }
        (x, y)
    }

    /// Right-stick (or desktop mouse offset from viewport center) light direction for HD-2D shadow.
    pub fn light_vector(&self, viewport: ffi::Rectangle) -> Option<(f32, f32)> {
        if self.right_stick.0.hypot(self.right_stick.1) > 0.2 {
            return Some(self.right_stick);
        }
        #[cfg(not(feature = "gizlet-os"))]
        unsafe {
            if ffi::IsWindowReady() && viewport.width > 1.0 && viewport.height > 1.0 {
                let mp = ffi::GetMousePosition();
                if mp.x >= viewport.x
                    && mp.x <= viewport.x + viewport.width
                    && mp.y >= viewport.y
                    && mp.y <= viewport.y + viewport.height
                    && (mp.x != 0.0 || mp.y != 0.0)
                {
                    let nx = ((mp.x - viewport.x) / viewport.width) * 2.0 - 1.0;
                    let ny = ((mp.y - viewport.y) / viewport.height) * 2.0 - 1.0;
                    return Some((nx, ny));
                }
            }
        }
        let _ = viewport;
        None
    }

    pub fn rumble(&mut self, strong: f32, weak: f32, duration_ms: u32) {
        self.input.rumble(strong, weak, duration_ms);
    }

    /// Convert current controls + mouse into a `rayui::platform::input::Input` frame for the L2 overlay.
    ///
    /// When `keyboard_open` is true, forwards `Select` / `L2`·`R2` (`Action::Trigger`) for IME
    /// switching and candidate paging, plus desktop physical keyboard text input.
    pub fn to_rayui_input(&mut self, painter_scale: f32, keyboard_open: bool) -> UiInput {
        let mut ui = UiInput::default();
        if self.nav(GButton::Up) { ui.actions.push(Action::Move(Dir::Up)); }
        if self.nav(GButton::Down) { ui.actions.push(Action::Move(Dir::Down)); }
        if self.nav(GButton::Left) { ui.actions.push(Action::Move(Dir::Left)); }
        if self.nav(GButton::Right) { ui.actions.push(Action::Move(Dir::Right)); }
        if self.pressed(GButton::A) { ui.actions.push(Action::Activate); }
        if self.pressed(GButton::B) { ui.actions.push(Action::Back); }
        if self.pressed(GButton::X) { ui.actions.push(Action::Secondary); }
        if self.pressed(GButton::Y) { ui.actions.push(Action::Tertiary); }
        if self.pressed(GButton::L1) { ui.actions.push(Action::Page(-1)); }
        if self.pressed(GButton::R1) { ui.actions.push(Action::Page(1)); }
        if self.pressed(GButton::Start) { ui.actions.push(Action::Menu); }
        if keyboard_open {
            if self.pressed(GButton::Select) {
                ui.actions.push(Action::Select);
            }
            if self.pressed(GButton::L2) {
                ui.actions.push(Action::Trigger(-1));
            }
            if self.pressed(GButton::R2) {
                ui.actions.push(Action::Trigger(1));
            }
        }

        #[cfg(not(feature = "gizlet-os"))]
        unsafe {
            if ffi::IsWindowReady() && painter_scale > 0.0 {
                if keyboard_open {
                    loop {
                        let ch = ffi::GetCharPressed();
                        if ch <= 0 {
                            break;
                        }
                        if let Some(c) = char::from_u32(ch as u32) {
                            if !c.is_control() {
                                ui.text.push(TextInput::Char(c));
                            }
                        }
                    }
                    if ffi::IsKeyPressed(ffi::KeyboardKey::KEY_BACKSPACE as i32)
                        || ffi::IsKeyPressedRepeat(ffi::KeyboardKey::KEY_BACKSPACE as i32)
                    {
                        ui.text.push(TextInput::Backspace);
                    }
                    if ffi::IsKeyPressed(ffi::KeyboardKey::KEY_ENTER as i32)
                        || ffi::IsKeyPressed(ffi::KeyboardKey::KEY_KP_ENTER as i32)
                    {
                        ui.text.push(TextInput::Submit);
                    }
                    if ffi::IsKeyPressed(ffi::KeyboardKey::KEY_ESCAPE as i32) {
                        ui.text.push(TextInput::Cancel);
                    }
                } else {
                    // Drain unused char queue so stale keystrokes never leak when opening a field.
                    while ffi::GetCharPressed() > 0 {}
                }

                let mp = ffi::GetMousePosition();
                let lx = mp.x / painter_scale;
                let ly = mp.y / painter_scale;
                ui.hover = Some((lx, ly));
                let down = ffi::IsMouseButtonDown(ffi::MouseButton::MOUSE_BUTTON_LEFT as i32);
                if down && !self.mouse_down {
                    ui.pointer.push(Pointer::Down { id: 0, x: lx, y: ly });
                } else if !down && self.mouse_down {
                    ui.pointer.push(Pointer::Up { id: 0, x: lx, y: ly });
                } else if down {
                    ui.pointer.push(Pointer::Move { id: 0, x: lx, y: ly });
                }
                self.mouse_down = down;
                let wheel = ffi::GetMouseWheelMoveV();
                if wheel.x.abs() > 0.01 || wheel.y.abs() > 0.01 {
                    ui.pointer.push(Pointer::Wheel {
                        x: lx,
                        y: ly,
                        dx: wheel.x * 48.0,
                        dy: -wheel.y * 48.0,
                    });
                }
            }
        }
        let _ = painter_scale;
        ui
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn handheld_controls_use_only_l2_r2_and_r3_without_select_combos() {
        let mut ctrl = RagControls::new();

        // L2 opens menu; R2 triggers shortcut; R3 cycles 3D view preset.
        ctrl.cur[GButton::L2 as usize] = true;
        let hk = ctrl.poll_hotkeys();
        assert!(hk.toggle_overlay);
        assert!(!hk.open_rewind);

        ctrl.cur = [false; BUTTONS];
        ctrl.cur[GButton::R2 as usize] = true;
        let hk = ctrl.poll_hotkeys();
        assert!(hk.r2_held);
        assert!(hk.r2_pressed);
        assert!(!hk.start_replay);

        ctrl.cur = [false; BUTTONS];
        ctrl.cur[GButton::R3 as usize] = true;
        let hk = ctrl.poll_hotkeys();
        assert_eq!(hk.cycle_view, 1);
        assert!(!hk.cycle_display);

        // No Select+ combos hijack game inputs or trigger hidden shortcuts.
        ctrl.cur = [false; BUTTONS];
        ctrl.cur[GButton::Select as usize] = true;
        ctrl.cur[GButton::L1 as usize] = true;
        ctrl.cur[GButton::R1 as usize] = true;
        ctrl.cur[GButton::Start as usize] = true;
        let hk = ctrl.poll_hotkeys();
        assert_eq!(hk.cycle_view, 0);
        assert!(!hk.cycle_display);
        assert!(!hk.open_rewind);
        assert!(!hk.start_replay);

        // Even while holding Select, L2 / R2 / R3 stay direct single-purpose controls.
        ctrl.cur = [false; BUTTONS];
        ctrl.cur[GButton::Select as usize] = true;
        ctrl.cur[GButton::L2 as usize] = true;
        ctrl.cur[GButton::R2 as usize] = true;
        ctrl.cur[GButton::R3 as usize] = true;
        let hk = ctrl.poll_hotkeys();
        assert!(hk.toggle_overlay);
        assert!(hk.r2_held);
        assert_eq!(hk.cycle_view, 1);
        assert!(!hk.open_rewind);
        assert!(!hk.start_replay);
        assert!(!hk.cycle_display);
    }
}
