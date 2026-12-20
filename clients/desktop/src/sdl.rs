#![allow(dead_code)]
//! Safe Rust interface to `sdl_shim.c` (window, 2D texture present, input, audio device).
use std::ffi::CString;
use std::os::raw::{c_char, c_int, c_void};

pub const MIX_SAMPLE_RATE: i32 = 44_100;

pub const SC_A: i32 = 4;
pub const SC_C: i32 = 6;
pub const SC_D: i32 = 7;
pub const SC_E: i32 = 8;
pub const SC_F: i32 = 9;
pub const SC_G: i32 = 10;
pub const SC_H: i32 = 11;
pub const SC_L: i32 = 15;
pub const SC_M: i32 = 16;
pub const SC_O: i32 = 18;
pub const SC_P: i32 = 19;
pub const SC_Q: i32 = 20;
pub const SC_R: i32 = 21;
pub const SC_S: i32 = 22;
pub const SC_W: i32 = 26;
pub const SC_1: i32 = 30;
pub const SC_2: i32 = 31;
pub const SC_3: i32 = 32;
pub const SC_4: i32 = 33;
pub const SC_5: i32 = 34;
pub const SC_6: i32 = 35;
pub const SC_7: i32 = 36;
pub const SC_8: i32 = 37;
pub const SC_RETURN: i32 = 40;
pub const SC_ESCAPE: i32 = 41;
pub const SC_BACKSPACE: i32 = 42;
pub const SC_DELETE: i32 = 76;
pub const SC_TAB: i32 = 43;
pub const SC_SPACE: i32 = 44;
pub const SC_LEFTBRACKET: i32 = 47;
pub const SC_RIGHTBRACKET: i32 = 48;
pub const SC_GRAVE: i32 = 53;
pub const SC_F1: i32 = 58;
pub const SC_F2: i32 = 59;
pub const SC_F3: i32 = 60;
pub const SC_F4: i32 = 61;
pub const SC_F5: i32 = 62;
pub const SC_F6: i32 = 63;
pub const SC_F7: i32 = 64;
pub const SC_F8: i32 = 65;
pub const SC_F9: i32 = 66;
pub const SC_F10: i32 = 67;
pub const SC_F12: i32 = 69;
pub const SC_RIGHT: i32 = 79;
pub const SC_LEFT: i32 = 80;
pub const SC_DOWN: i32 = 81;
pub const SC_UP: i32 = 82;
pub const SC_LCTRL: i32 = 224;
pub const SC_LSHIFT: i32 = 225;
pub const SC_LALT: i32 = 226;
pub const SC_RCTRL: i32 = 228;
pub const SC_RSHIFT: i32 = 229;
pub const SC_RALT: i32 = 230;

#[repr(C)]
#[derive(Clone, Copy)]
struct RawSdlEvent {
    kind: u32,
    x: i32,
    y: i32,
    dx: i32,
    dy: i32,
    scancode: i32,
    keycode: i32,
    r#mod: u16,
    button: u8,
    repeat: u8,
    text: [u8; 32],
}

#[derive(Clone, Debug)]
pub enum Event {
    Quit,
    KeyDown { scancode: i32, keycode: i32, repeat: bool },
    KeyUp { scancode: i32, keycode: i32 },
    MouseMotion { x: i32, y: i32, dx: i32, dy: i32 },
    MouseDown { button: u8, x: i32, y: i32 },
    MouseUp { button: u8, x: i32, y: i32 },
    MouseWheel { dy: i32 },
    TextInput(String),
    FocusLost,
    FocusGained,
}

pub fn open_url(url: &str) -> bool {
    let Ok(url) = CString::new(url) else { return false };
    // SDL borrows this NUL-terminated URL only for the duration of the call.
    unsafe { SDL_OpenURL(url.as_ptr()) == 0 }
}

pub type AudioCallback = extern "C" fn(*mut c_void, *mut i16, c_int);

// Cargo attaches build-script link libraries to the package's library when a
// cdylib is present. The desktop binary also owns these direct FFI calls.
#[cfg_attr(not(target_arch = "wasm32"), link(name = "sdl_shim", kind = "static"))]
#[cfg_attr(not(target_arch = "wasm32"), link(name = "SDL2"))]
unsafe extern "C" {
    fn mc_sdl_init(title: *const c_char, win_w: c_int, win_h: c_int, fullscreen: c_int, vsync: c_int, software: c_int) -> c_int;
    fn SDL_OpenURL(url: *const c_char) -> c_int;
    fn SDL_GetError() -> *const c_char;
    fn mc_sdl_display_info() -> *const c_char;
    fn mc_sdl_open_audio(freq: c_int, cb: AudioCallback, userdata: *mut c_void) -> c_int;
    pub fn mc_sdl_close_audio();
    fn mc_sdl_present(rgba: *const u32, w: c_int, h: c_int);
    fn mc_sdl_set_relative_mouse(enabled: c_int);
    fn mc_sdl_show_cursor(visible: c_int);
    fn mc_sdl_set_title(title: *const c_char);
    fn mc_sdl_poll_event(out: *mut RawSdlEvent) -> c_int;
    fn mc_sdl_gamepad_rumble(low: u16, high: u16, duration: u32) -> c_int;
    fn mc_sdl_joystick_state(out: *mut crate::joystick::RawJoystickState) -> c_int;
    fn mc_sdl_ticks() -> u32;
    fn mc_sdl_delay(ms: u32);
    fn mc_sdl_quit();
}

pub struct SdlHost;

impl SdlHost {
    pub fn gamepad_rumble(&self, low: u16, high: u16, duration: u32) {
        unsafe { mc_sdl_gamepad_rumble(low, high, duration); }
    }

    pub fn joystick_state(&self) -> Option<crate::joystick::RawJoystickState> {
        let mut state = crate::joystick::RawJoystickState::default();
        (unsafe { mc_sdl_joystick_state(&mut state) } != 0).then_some(state)
    }

    pub fn init(title: &str, win_w: i32, win_h: i32) -> Result<Self, String> {
        Self::init_display(title, win_w, win_h, false, true)
    }

    pub fn init_display(title: &str, win_w: i32, win_h: i32, fullscreen: bool, vsync: bool) -> Result<Self, String> {
        let c_title = CString::new(title).unwrap_or_else(|_| CString::new("Magic Carpet II").unwrap());
        let software = std::env::args_os().any(|arg| arg == "--cpu-only");
        let rc = unsafe { mc_sdl_init(c_title.as_ptr(), win_w, win_h, fullscreen.into(), vsync.into(), software.into()) };
        if rc != 0 {
            let operation = match rc { -1 => "SDL_Init", -2 => "SDL_CreateWindow", _ => "SDL_CreateRenderer" };
            return Err(Self::last_error(operation));
        }
        Ok(Self)
    }

    fn last_error(operation: &str) -> String {
        // SDL_GetError always returns a NUL-terminated thread-local string.
        let message = unsafe { std::ffi::CStr::from_ptr(SDL_GetError()) }.to_string_lossy();
        format!("{operation}: {message}")
    }

    pub fn display_info(&self) -> String {
        unsafe { std::ffi::CStr::from_ptr(mc_sdl_display_info()) }.to_string_lossy().into_owned()
    }

    pub fn open_audio(&self, cb: AudioCallback, userdata: *mut c_void) -> Result<(), String> {
        let rc = unsafe { mc_sdl_open_audio(MIX_SAMPLE_RATE, cb, userdata) };
        if rc != 0 {
            return Err(Self::last_error("SDL_OpenAudioDevice"));
        }
        Ok(())
    }

    pub fn present(&self, rgba: &[u32], w: usize, h: usize) {
        if rgba.len() >= w * h && w > 0 && h > 0 {
            unsafe { mc_sdl_present(rgba.as_ptr(), w as c_int, h as c_int) };
        }
    }

    pub fn set_relative_mouse(&self, enabled: bool) {
        unsafe { mc_sdl_set_relative_mouse(i32::from(enabled)) };
    }

    pub fn show_cursor(&self, visible: bool) {
        unsafe { mc_sdl_show_cursor(i32::from(visible)) };
    }

    pub fn set_title(&self, title: &str) {
        if let Ok(c_title) = CString::new(title) {
            unsafe { mc_sdl_set_title(c_title.as_ptr()) };
        }
    }

    pub fn poll_event(&self) -> Option<Event> {
        let mut raw = RawSdlEvent {
            kind: 0,
            x: 0,
            y: 0,
            dx: 0,
            dy: 0,
            scancode: 0,
            keycode: 0,
            r#mod: 0,
            button: 0,
            repeat: 0,
            text: [0; 32],
        };
        if unsafe { mc_sdl_poll_event(&mut raw) } == 0 {
            return None;
        }
        Some(match raw.kind {
            1 => Event::Quit,
            2 => Event::KeyDown {
                scancode: raw.scancode,
                keycode: raw.keycode,
                repeat: raw.repeat != 0,
            },
            3 => Event::KeyUp {
                scancode: raw.scancode,
                keycode: raw.keycode,
            },
            4 => Event::MouseMotion {
                x: raw.x,
                y: raw.y,
                dx: raw.dx,
                dy: raw.dy,
            },
            5 => Event::MouseDown {
                button: raw.button,
                x: raw.x,
                y: raw.y,
            },
            6 => Event::MouseUp {
                button: raw.button,
                x: raw.x,
                y: raw.y,
            },
            7 => Event::MouseWheel { dy: raw.dy },
            8 => {
                let end = raw.text.iter().position(|&b| b == 0).unwrap_or(raw.text.len());
                Event::TextInput(String::from_utf8_lossy(&raw.text[..end]).into_owned())
            }
            9 => Event::FocusLost,
            10 => Event::FocusGained,
            _ => return self.poll_event(),
        })
    }

    pub fn ticks(&self) -> u32 {
        unsafe { mc_sdl_ticks() }
    }

    pub fn delay(&self, ms: u32) {
        unsafe { mc_sdl_delay(ms) };
    }
}

impl Drop for SdlHost {
    fn drop(&mut self) {
        unsafe { mc_sdl_quit() };
    }
}
