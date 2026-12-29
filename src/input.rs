use std::time::{Duration, Instant};

use windows::Win32::System::LibraryLoader::{GetProcAddress, LoadLibraryW};
use windows::Win32::UI::Input::XboxController::{
    XINPUT_GAMEPAD_A, XINPUT_GAMEPAD_B, XINPUT_GAMEPAD_DPAD_DOWN, XINPUT_GAMEPAD_DPAD_LEFT,
    XINPUT_GAMEPAD_DPAD_RIGHT, XINPUT_GAMEPAD_DPAD_UP, XINPUT_GAMEPAD_LEFT_SHOULDER,
    XINPUT_GAMEPAD_RIGHT_SHOULDER, XINPUT_GAMEPAD_START, XINPUT_GAMEPAD_X, XINPUT_GAMEPAD_Y,
    XINPUT_STATE,
};
use windows::core::{PCWSTR, s, w};

type XInputGetStateFn = unsafe extern "system" fn(u32, *mut XINPUT_STATE) -> u32;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InputMode {
    Gamepad,
    KeyboardMouse,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum UiAction {
    Confirm,
    Back,
    AltPrimary,
    Timeline,
    Up,
    Down,
    Left,
    Right,
    PageUp,
    PageDown,
}

struct RepeatAxis {
    held: bool,
    last_fire: Instant,
    initial_done: bool,
}

impl RepeatAxis {
    fn new() -> Self {
        Self {
            held: false,
            last_fire: Instant::now(),
            initial_done: false,
        }
    }

    fn update(&mut self, active: bool, now: Instant) -> bool {
        if !active {
            self.held = false;
            self.initial_done = false;
            return false;
        }
        if !self.held {
            self.held = true;
            self.initial_done = false;
            self.last_fire = now;
            return true;
        }
        let delay = if self.initial_done {
            Duration::from_millis(85)
        } else {
            Duration::from_millis(310)
        };
        if now.duration_since(self.last_fire) >= delay {
            self.initial_done = true;
            self.last_fire = now;
            return true;
        }
        false
    }
}

pub struct GamepadPoller {
    get_state: Option<XInputGetStateFn>,
    prev_buttons: [u16; 4],
    up: RepeatAxis,
    down: RepeatAxis,
    left: RepeatAxis,
    right: RepeatAxis,
    pub any_connected: bool,
}

impl GamepadPoller {
    pub fn new() -> Self {
        Self {
            get_state: Self::load_xinput(),
            prev_buttons: [0; 4],
            up: RepeatAxis::new(),
            down: RepeatAxis::new(),
            left: RepeatAxis::new(),
            right: RepeatAxis::new(),
            any_connected: false,
        }
    }

    fn load_xinput() -> Option<XInputGetStateFn> {
        let dlls: [PCWSTR; 3] = [w!("xinput1_4.dll"), w!("xinput1_3.dll"), w!("xinput9_1_0.dll")];
        for dll in dlls {
            unsafe {
                if let Ok(module) = LoadLibraryW(dll) {
                    if let Some(proc) = GetProcAddress(module, s!("XInputGetState")) {
                        return Some(std::mem::transmute::<_, XInputGetStateFn>(proc));
                    }
                }
            }
        }
        None
    }

    pub fn poll(&mut self) -> Vec<UiAction> {
        let mut actions = Vec::new();
        let Some(get_state) = self.get_state else {
            return actions;
        };

        let now = Instant::now();
        let mut any_up = false;
        let mut any_down = false;
        let mut any_left = false;
        let mut any_right = false;
        let mut connected = false;

        const DEADZONE: i16 = 11_000;

        for idx in 0..4u32 {
            let mut state = XINPUT_STATE::default();
            let err = unsafe { get_state(idx, &mut state) };
            if err != 0 {
                self.prev_buttons[idx as usize] = 0;
                continue;
            }
            connected = true;
            let cur = state.Gamepad.wButtons.0;
            let prev = self.prev_buttons[idx as usize];
            let pressed = cur & !prev;
            self.prev_buttons[idx as usize] = cur;

            if (pressed & (XINPUT_GAMEPAD_A.0 | XINPUT_GAMEPAD_START.0)) != 0 {
                actions.push(UiAction::Confirm);
            }
            if (pressed & XINPUT_GAMEPAD_B.0) != 0 {
                actions.push(UiAction::Back);
            }
            if (pressed & XINPUT_GAMEPAD_X.0) != 0 {
                actions.push(UiAction::AltPrimary);
            }
            if (pressed & XINPUT_GAMEPAD_Y.0) != 0 {
                actions.push(UiAction::Timeline);
            }
            if (pressed & XINPUT_GAMEPAD_LEFT_SHOULDER.0) != 0 {
                actions.push(UiAction::PageUp);
            }
            if (pressed & XINPUT_GAMEPAD_RIGHT_SHOULDER.0) != 0 {
                actions.push(UiAction::PageDown);
            }

            if (cur & XINPUT_GAMEPAD_DPAD_UP.0) != 0 || state.Gamepad.sThumbLY > DEADZONE {
                any_up = true;
            }
            if (cur & XINPUT_GAMEPAD_DPAD_DOWN.0) != 0 || state.Gamepad.sThumbLY < -DEADZONE {
                any_down = true;
            }
            if (cur & XINPUT_GAMEPAD_DPAD_LEFT.0) != 0 || state.Gamepad.sThumbLX < -DEADZONE {
                any_left = true;
            }
            if (cur & XINPUT_GAMEPAD_DPAD_RIGHT.0) != 0 || state.Gamepad.sThumbLX > DEADZONE {
                any_right = true;
            }
        }

        self.any_connected = connected;
        if self.up.update(any_up, now) {
            actions.push(UiAction::Up);
        }
        if self.down.update(any_down, now) {
            actions.push(UiAction::Down);
        }
        if self.left.update(any_left, now) {
            actions.push(UiAction::Left);
        }
        if self.right.update(any_right, now) {
            actions.push(UiAction::Right);
        }

        actions
    }
}
