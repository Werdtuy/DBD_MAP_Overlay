use super::*;
use std::{
    mem::{size_of, zeroed},
    os::windows::process::CommandExt,
    process::Command,
    ptr::null_mut,
};
use windows_sys::Win32::{
    Foundation::*,
    System::{Diagnostics::ToolHelp::*, Threading::*},
    UI::Input::KeyboardAndMouse::*,
};
pub fn game() -> bool {
    unsafe {
        let h = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0);
        if h == INVALID_HANDLE_VALUE {
            return false;
        }
        let mut p: PROCESSENTRY32W = zeroed();
        p.dwSize = size_of::<PROCESSENTRY32W>() as _;
        let mut ok = Process32FirstW(h, &mut p);
        let mut found = false;
        while ok != 0 {
            let end = p.szExeFile.iter().position(|v| *v == 0).unwrap_or(260);
            let n = String::from_utf16_lossy(&p.szExeFile[..end]).to_lowercase();
            if matches!(
                n.as_str(),
                "deadbydaylight.exe"
                    | "deadbydaylight-win64-shipping.exe"
                    | "deadbydaylight-egs-shipping.exe"
            ) {
                found = true;
                break;
            }
            ok = Process32NextW(h, &mut p);
        }
        CloseHandle(h);
        found
    }
}
pub struct Lock(HANDLE);
impl Drop for Lock {
    fn drop(&mut self) {
        unsafe {
            CloseHandle(self.0);
        }
    }
}
pub fn lock(id: &str) -> Option<Lock> {
    unsafe {
        let key: Vec<u16> = format!("Local\\DBDCompanionRust{id}")
            .encode_utf16()
            .chain([0])
            .collect();
        let h = CreateMutexW(null_mut(), 0, key.as_ptr());
        if h.is_null() {
            return None;
        }
        let exists = GetLastError() == ERROR_ALREADY_EXISTS;
        let guard = Lock(h);
        (!exists).then_some(guard)
    }
}
pub fn reg(args: &[&str]) -> Result<String> {
    let out = Command::new(r"C:\Windows\System32\reg.exe")
        .args(args)
        .creation_flags(0x08000000)
        .output()?;
    ensure!(out.status.success(), "Registry operation failed");
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}
const KEY: &str = r"HKCU\Software\Microsoft\Windows\CurrentVersion\Run";
const NAME: &str = if cfg!(feature = "migration") {
    "DBD Companion Overlay Watcher"
} else {
    "DBD Companion Overlay Rust Watcher"
};
fn app_path() -> Result<std::path::PathBuf> {
    Ok(if cfg!(feature = "migration") {
        std::env::current_dir()?.join("DBDCompanionOverlay.exe")
    } else {
        std::env::current_exe()?
    })
}
pub fn registered() -> bool {
    reg(&["query", KEY, "/v", NAME]).is_ok()
}
pub fn watch(enable: bool) -> Result<()> {
    let exe = app_path()?;
    if enable {
        reg(&[
            "add",
            KEY,
            "/v",
            NAME,
            "/t",
            "REG_SZ",
            "/d",
            &format!("\"{}\" --watch-dbd", exe.display()),
            "/f",
        ])?;
        Command::new(exe).arg("--watch-dbd").spawn()?;
    } else if registered() {
        reg(&["delete", KEY, "/v", NAME, "/f"])?;
    }
    Ok(())
}
pub fn watcher() -> Result<()> {
    let Some(_lock) = lock("Watcher") else {
        return Ok(());
    };
    let mut launched = false;
    while registered() {
        if game() {
            if !launched {
                Command::new(app_path()?)
                    .args(["--minimized", "--close-when-dbd-exits"])
                    .spawn()?;
                launched = true;
            }
        } else {
            launched = false;
        }
        std::thread::sleep(Duration::from_secs(4));
    }
    Ok(())
}
fn vk(s: &str) -> Result<i32> {
    let code = match s {
        "ctrl" | "control" => VK_CONTROL,
        "shift" => VK_SHIFT,
        "alt" => VK_MENU,
        "win" | "windows" => VK_LWIN,
        "space" => VK_SPACE,
        "enter" => VK_RETURN,
        "tab" => VK_TAB,
        "insert" => VK_INSERT,
        "delete" => VK_DELETE,
        "home" => VK_HOME,
        "end" => VK_END,
        "page up" | "pageup" => VK_PRIOR,
        "page down" | "pagedown" => VK_NEXT,
        "up" => VK_UP,
        "down" => VK_DOWN,
        "left" => VK_LEFT,
        "right" => VK_RIGHT,
        "esc" | "escape" => VK_ESCAPE,
        "backspace" => VK_BACK,
        "caps lock" => VK_CAPITAL,
        "pause" => VK_PAUSE,
        s if s.len() == 1 => {
            let k = unsafe { VkKeyScanW(s.as_bytes()[0] as u16) };
            ensure!(k >= 0, "Unknown key {s}");
            k as u16 & 255
        }
        s if s.starts_with('f') => {
            let n = s[1..].parse::<u16>()?;
            ensure!((1..=24).contains(&n), "Invalid function key");
            VK_F1 + n - 1
        }
        _ => anyhow::bail!("Unknown key {s}"),
    };
    Ok(code as i32)
}
#[derive(Default)]
pub struct Bindings(Vec<(&'static str, Vec<i32>, bool)>);
impl Bindings {
    pub fn parse(keys: &Value) -> Result<Self> {
        let mut out = Self::default();
        for id in KEYS {
            let s = text(&keys[id]).trim().to_lowercase();
            if s.is_empty() {
                continue;
            }
            let mut codes = s
                .split('+')
                .map(|s| vk(s.trim()))
                .collect::<Result<Vec<_>>>()?;
            codes.sort_unstable();
            codes.dedup();
            ensure!(
                !out.0.iter().any(|(_, k, _)| *k == codes),
                "Duplicate shortcut {s}"
            );
            out.0.push((id, codes, false));
        }
        Ok(out)
    }
    pub fn variant_key(&self) -> (i32, i32) {
        let Some((_, keys, _)) = self.0.iter().find(|(id, _, _)| *id == "cycle_variant") else {
            return (0, 0);
        };
        let (mut key, mut mods) = (0, 0);
        for &code in keys {
            match code as u16 {
                VK_CONTROL => mods |= 1,
                VK_SHIFT => mods |= 2,
                VK_MENU => mods |= 4,
                VK_LWIN => mods |= 8,
                _ if key == 0 => key = code,
                _ => return (0, 0),
            }
        }
        (key, mods)
    }
    pub fn poll(&mut self, game: &Value) -> Option<&'static str> {
        let mut result = None;
        let pressed = |v: i32| unsafe { GetAsyncKeyState(v) < 0 };
        for (id, keys, prev) in &mut self.0 {
            let down = keys.iter().all(|v| pressed(*v))
                && [VK_CONTROL, VK_SHIFT, VK_MENU, VK_LWIN]
                    .iter()
                    .all(|&m| keys.contains(&(m as i32)) || !pressed(m as i32));
            if down && !*prev && (*id == "force_update_map" || scan::focused(game)) {
                result = Some(*id)
            }
            *prev = down;
        }
        result
    }
}
