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
use rayui::platform::input::Pointer;
use rayui::platform::input::{Action, Input as UiInput};

const STEER: f32 = 0.55;
const EXIT_HOLD_SECS: f32 = 3.0;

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
    /// Progress `0.0..=1.0` of Select+Start 3-second hold-to-exit.
    pub exit_hold_progress: f32,
    pub exit_triggered: bool,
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
    exit_hold_secs: f32,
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
            exit_hold_secs: 0.0,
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
        self.poll_hotkeys(dt)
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

    fn poll_hotkeys(&mut self, dt: f32) -> HotkeyEvents {
        let mut hk = HotkeyEvents::default();

        // Select+L2 instantly opens the Visual Rewind Timeline; plain L2 toggles the native rayui menu
        // (Fn stays reserved for Gizlet OS system menu).
        if self.down(GButton::Select) && self.pressed(GButton::L2) {
            hk.open_rewind = true;
        } else {
            hk.toggle_overlay = self.pressed(GButton::L2);
        }
        // Select+R2 triggers instant 15s Highlight Replay without opening the menu.
        if self.down(GButton::Select) && self.pressed(GButton::R2) {
            hk.start_replay = true;
        } else if !self.down(GButton::Select) {
            hk.r2_held = self.down(GButton::R2);
            hk.r2_pressed = self.pressed(GButton::R2);
        }
        // Unified across all platforms (NES / GB / GBC / GBA) so L1/R1 stay 100% free for games:
        // - R3 (Right Stick click): cycle HD-2D 3D camera view presets (Select+L1 fallback)
        // - Select+R3 (or Select+R1 fallback): quick-cycle visual filters / display modes
        if self.down(GButton::Select) && (self.pressed(GButton::R3) || self.pressed(GButton::R1)) {
            hk.cycle_display = true;
        } else if self.pressed(GButton::R3)
            || (self.down(GButton::Select) && self.pressed(GButton::L1))
        {
            hk.cycle_view = 1;
        }

        // Select+Start 3-second hold-to-exit (prevents accidental quits on handhelds).
        if self.down(GButton::Select) && self.down(GButton::Start) {
            self.exit_hold_secs = (self.exit_hold_secs + dt).min(EXIT_HOLD_SECS);
            hk.exit_hold_progress = self.exit_hold_secs / EXIT_HOLD_SECS;
            if self.exit_hold_secs >= EXIT_HOLD_SECS {
                hk.exit_triggered = true;
            }
        } else {
            self.exit_hold_secs = 0.0;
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
    pub fn to_rayui_input(&mut self, painter_scale: f32) -> UiInput {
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

        #[cfg(not(feature = "gizlet-os"))]
        unsafe {
            if ffi::IsWindowReady() && painter_scale > 0.0 {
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
    fn r3_cycles_view_and_select_r3_cycles_display_without_l1_r1_hijack() {
        let mut ctrl = RagControls::new();
        // Plain R3 cycles 3D view preset.
        ctrl.cur[GButton::R3 as usize] = true;
        let hk = ctrl.poll_hotkeys(0.016);
        assert_eq!(hk.cycle_view, 1);
        assert!(!hk.cycle_display);

        // Select+R3 cycles display filter without triggering view switch.
        ctrl.cur = [false; BUTTONS];
        ctrl.cur[GButton::Select as usize] = true;
        ctrl.cur[GButton::R3 as usize] = true;
        let hk = ctrl.poll_hotkeys(0.016);
        assert!(hk.cycle_display);
        assert_eq!(hk.cycle_view, 0);

        // Plain L1 / R1 stay free for game buttons across all platforms.
        ctrl.cur = [false; BUTTONS];
        ctrl.cur[GButton::L1 as usize] = true;
        ctrl.cur[GButton::R1 as usize] = true;
        let hk = ctrl.poll_hotkeys(0.016);
        assert_eq!(hk.cycle_view, 0);
        assert!(!hk.cycle_display);
    }
}
