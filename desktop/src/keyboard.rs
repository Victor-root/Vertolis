//! Describes the keyboard layout of Windows, so that each key types in Android what it types here.

use std::collections::BTreeMap;

use serde::Serialize;
use windows::Win32::Foundation::HWND;
use windows::Win32::Globalization::LCIDToLocaleName;
use windows::Win32::Globalization::LOCALE_ALLOW_NEUTRAL_NAMES;
use windows::Win32::UI::Input::KeyboardAndMouse::GetKeyboardLayout;
use windows::Win32::UI::Input::KeyboardAndMouse::HKL;
use windows::Win32::UI::Input::KeyboardAndMouse::MAPVK_VSC_TO_VK_EX;
use windows::Win32::UI::Input::KeyboardAndMouse::MapVirtualKeyExW;
use windows::Win32::UI::Input::KeyboardAndMouse::ToUnicodeEx;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_CAPITAL;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_CONTROL;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_MENU;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_SHIFT;
use windows::Win32::UI::Input::KeyboardAndMouse::VK_SPACE;
use windows::Win32::UI::WindowsAndMessaging::GetWindowThreadProcessId;

/// The keys whose character depends on the layout. Their scan code is also their Linux code.
const KEYS: [std::ops::RangeInclusive<u32>; 6] = [
    0x02..=0x0d,
    0x10..=0x1b,
    0x1e..=0x29,
    0x2b..=0x35,
    0x39..=0x39,
    0x56..=0x56,
];
/// Shift adds 1 to the number of a combination, AltGr 2 and Caps Lock 4.
const COMBINATIONS: u32 = 8;
const SHIFT: u32 = 1;
const ALT_GR: u32 = 2;
const CAPS_LOCK: u32 = 4;
/// Starts the text of a key that only adds an accent to the next one.
const DEAD_MARK: char = '\0';
const MAX_ACCENTS: usize = 4;
const IS_DOWN: u8 = 0x80;
const IS_LOCKED: u8 = 0x01;

#[derive(Debug, PartialEq, Serialize)]
pub struct Keymap {
    pub language: String,
    /// What each key types in each combination.
    keys: BTreeMap<u32, Vec<String>>,
    /// What each accent makes of each character.
    accents: BTreeMap<String, BTreeMap<String, String>>,
}

#[derive(Clone, Copy)]
struct Stroke {
    key: u32,
    combination: u32,
}

/// The layout used in a window, as a number.
pub fn layout_of(window: HWND) -> isize {
    // SAFETY: trivially safe, a window that is gone gives the layout of this thread.
    unsafe { GetKeyboardLayout(GetWindowThreadProcessId(window, None)).0 as isize }
}

impl Keymap {
    pub fn of(layout: isize) -> Self {
        let layout = Layout(HKL(layout as *mut _));
        let mut keys = BTreeMap::new();
        let mut accents = BTreeMap::new();
        let mut characters = BTreeMap::new();
        for key in KEYS.into_iter().flatten() {
            let mut entries = Vec::new();
            for combination in 0..COMBINATIONS {
                let stroke = Stroke { key, combination };
                let text = layout.press(stroke);
                match text.strip_prefix(DEAD_MARK) {
                    Some(accent) => drop(accents.entry(accent.to_string()).or_insert(stroke)),
                    None if !text.is_empty() => drop(characters.entry(text.clone()).or_insert(stroke)),
                    None => {}
                }
                entries.push(text);
            }
            if entries.iter().any(|text| !text.is_empty()) {
                keys.insert(key, entries);
            }
        }
        let accents = accents
            .into_iter()
            .map(|(accent, dead)| {
                let letters = characters
                    .iter()
                    .filter_map(|(text, stroke)| Some((text.clone(), layout.combine(dead, *stroke)?)))
                    .collect();
                (accent, letters)
            })
            .collect();
        Self {
            language: layout.language(),
            keys,
            accents,
        }
    }
}

struct Layout(HKL);

impl Layout {
    fn language(&self) -> String {
        let mut name = [0; 85];
        let language = (self.0.0 as usize & 0xffff) as u32;
        // SAFETY: the buffer has the length that Windows documents as enough for any name.
        let length = unsafe { LCIDToLocaleName(language, Some(&mut name), LOCALE_ALLOW_NEUTRAL_NAMES) };
        String::from_utf16_lossy(&name[..(length as usize).saturating_sub(1)])
    }

    /// What a key types on its own. Leaves no accent pending.
    fn press(&self, stroke: Stroke) -> String {
        let (count, text) = self.translate(stroke);
        if count < 0 {
            self.forget_accent();
            return format!("{DEAD_MARK}{text}");
        }
        text
    }

    /// What a character becomes after an accent, unless both are typed one after the other.
    fn combine(&self, dead: Stroke, letter: Stroke) -> Option<String> {
        self.translate(dead);
        let (count, text) = self.translate(letter);
        self.forget_accent();
        (count == 1).then_some(text)
    }

    /// Returns the text and its length, which is negative for an accent that waits for its letter.
    fn translate(&self, Stroke { key, combination }: Stroke) -> (i32, String) {
        let mut state = [0; 256];
        let mut set = |condition: u32, keys: &[u16], value: u8| {
            if combination & condition != 0 {
                keys.iter().for_each(|key| state[usize::from(*key)] = value);
            }
        };
        set(SHIFT, &[VK_SHIFT.0], IS_DOWN);
        set(ALT_GR, &[VK_CONTROL.0, VK_MENU.0], IS_DOWN);
        set(CAPS_LOCK, &[VK_CAPITAL.0], IS_LOCKED);
        let mut text = [0; 8];
        // SAFETY: the state and the text are arrays of the size that Windows expects or is told.
        let count = unsafe {
            let virtual_key = MapVirtualKeyExW(key, MAPVK_VSC_TO_VK_EX, Some(self.0));
            ToUnicodeEx(virtual_key, key, &state, &mut text, 0, Some(self.0))
        };
        let length = if count < 0 { 1 } else { count as usize };
        let text = String::from_utf16_lossy(&text[..length]);
        // Ctrl alone makes control characters of some keys, which type nothing.
        let text = if text.chars().any(char::is_control) {
            String::new()
        } else {
            text
        };
        (count, text)
    }

    /// Windows remembers an accent until the next key.
    fn forget_accent(&self) {
        let state = [0; 256];
        for _ in 0..MAX_ACCENTS {
            let mut text = [0; 8];
            // SAFETY: as in `translate`.
            let count =
                unsafe { ToUnicodeEx(u32::from(VK_SPACE.0), 0x39, &state, &mut text, 0, Some(self.0)) };
            if count == 1 && text[0] == u16::from(b' ') {
                break;
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use windows::Win32::UI::Input::KeyboardAndMouse::KLF_NOTELLSHELL;
    use windows::Win32::UI::Input::KeyboardAndMouse::LoadKeyboardLayoutW;
    use windows::core::w;

    use super::*;

    /// A single test, because Windows remembers only one accent for all the threads of a program.
    #[test]
    fn french_keys_type_what_they_do_on_windows() {
        // SAFETY: the name is a static string.
        let layout = unsafe { LoadKeyboardLayoutW(w!("0000040C"), KLF_NOTELLSHELL) }.unwrap();
        let keymap = Keymap::of(layout.0 as isize);
        assert_eq!(keymap.language, "fr-FR");

        let typed = |key: u32, combination: u32| keymap.keys[&key][combination as usize].as_str();
        assert_eq!(typed(0x10, 0), "a");
        assert_eq!(typed(0x10, SHIFT), "A");
        assert_eq!(typed(0x03, 0), "é");
        assert_eq!(typed(0x03, SHIFT), "2");
        assert_eq!(typed(0x0b, ALT_GR), "@");
        assert_eq!(typed(0x12, ALT_GR), "€");
        assert_eq!(typed(0x1a, 0), "\0^");

        assert_eq!(keymap.accents["^"]["e"], "ê");
        assert_eq!(keymap.accents["¨"]["i"], "ï");
        assert_eq!(keymap.accents["^"][" "], "^");
        assert_eq!(keymap.accents["^"].get("p"), None);
    }
}
