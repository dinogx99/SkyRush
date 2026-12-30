//! Names of keys.

use windows::Win32::UI::Input::KeyboardAndMouse::*;

/// The keys held and the one that is pressed.
pub fn chord(said: &str) -> Result<(Vec<u16>, u16), String> {
    let parts: Vec<&str> = said.split('+').map(str::trim).filter(|p| !p.is_empty()).collect();
    let (last, held) = parts.split_last().ok_or("no key")?;
    let held = held.iter().map(|k| key(k).ok_or(format!("no such key: {k}"))).collect::<Result<Vec<_>, _>>()?;
    Ok((held, key(last).ok_or(format!("no such key: {last}"))?))
}

fn key(name: &str) -> Option<u16> {
    let v = match name {
        "ctrl" | "control" => VK_CONTROL,
        "shift" => VK_SHIFT,
        "alt" => VK_MENU,
        "win" | "windows" | "super" => VK_LWIN,
        "enter" | "return" => VK_RETURN,
        "tab" => VK_TAB,
        "esc" | "escape" => VK_ESCAPE,
        "space" => VK_SPACE,
        "backspace" => VK_BACK,
        "delete" | "del" => VK_DELETE,
        "insert" => VK_INSERT,
        "home" => VK_HOME,
        "end" => VK_END,
        "pageup" | "pgup" => VK_PRIOR,
        "pagedown" | "pgdn" => VK_NEXT,
        "up" => VK_UP,
        "down" => VK_DOWN,
        "left" => VK_LEFT,
        "right" => VK_RIGHT,
        "printscreen" => VK_SNAPSHOT,
        "plus" => VK_OEM_PLUS,
        "minus" => VK_OEM_MINUS,
        n => {
            let mut c = n.chars();
            if let (Some(a), None) = (c.next(), c.next()) {
                return a.is_ascii_alphanumeric().then(|| a.to_ascii_uppercase() as u16);
            }
            let f: u16 = n.strip_prefix('f')?.parse().ok()?;
            return (1..=24).contains(&f).then(|| VK_F1.0 + f - 1);
        }
    };
    Some(v.0)
}

/// Keys that Windows wants marked as the grey ones.
pub fn extended(vk: u16) -> bool {
    [VK_DELETE, VK_INSERT, VK_HOME, VK_END, VK_PRIOR, VK_NEXT, VK_UP, VK_DOWN, VK_LEFT, VK_RIGHT, VK_LWIN].iter().any(|k| k.0 == vk) || (0xAD..=0xB3).contains(&vk)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn chords() {
        assert_eq!(chord("ctrl+shift+t"), Ok((vec![VK_CONTROL.0, VK_SHIFT.0], b'T' as u16)));
        assert_eq!(chord("f5"), Ok((vec![], VK_F5.0)));
        assert!(chord("ctrl+banana").is_err() && chord("").is_err());
    }
}
