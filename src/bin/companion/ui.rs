use std::ffi::{CStr, CString, c_char};
#[link(name = "dbdqt")]
unsafe extern "C" {
    fn qt(op: *const c_char, id: *const c_char, arg: *const c_char) -> *const c_char;
    fn pixels(id: *const c_char, p: *const u8, w: i32, h: i32);
}
fn c(s: &str) -> CString {
    CString::new(s.replace('\0', "")).unwrap()
}
pub fn q(cmd: &str, id: &str, v: impl ToString) -> String {
    // Call only on the GUI thread. The bridge owns the response until the next call.
    unsafe {
        CStr::from_ptr(qt(
            c(cmd).as_ptr(),
            c(id).as_ptr(),
            c(&v.to_string()).as_ptr(),
        ))
        .to_string_lossy()
        .into_owned()
    }
}
pub fn show(id: &str, v: bool) {
    q("show", id, v as i32);
}
pub fn set(id: &str, v: impl ToString) {
    q("set", id, v);
}
pub fn draw(id: &str, img: &image::RgbaImage) {
    unsafe {
        pixels(
            c(id).as_ptr(),
            img.as_ptr(),
            img.width() as _,
            img.height() as _,
        )
    }
}
pub fn get(id: &str) -> String {
    q("get", id, "")
}
pub const NAV: [&str; 6] = [
    "general",
    "players",
    "overlay",
    "hotkeys",
    "appearance",
    "about",
];
pub const KEYS: [&str; 5] = [
    "toggle_overlay",
    "reload_maps",
    "cycle_variant",
    "force_select",
    "force_update_map",
];
pub const SLIDERS: [(&str, &str, i32, i32, i32); 6] = [
    ("opacity", "Opacity", 20, 100, 100),
    ("size", "Size", 120, 720, 1),
    ("zoom", "Zoom", 40, 240, 100),
    ("corner_radius", "Corner radius", 0, 80, 1),
    ("animation_speed", "Animation speed", 25, 300, 100),
    ("confidence_threshold", "OCR confidence", 40, 98, 100),
];
pub fn nav(i: usize) {
    set("stack", i);
    for (idx, id) in NAV.iter().enumerate() {
        set(id, (i == idx) as i32);
    }
}
pub fn build() {
    q(
        "add - root role:root gap:0",
        "root",
        include_str!("style.qss").replace("QTextEdit", "QPlainTextEdit"),
    );
    for line in include_str!("widgets.txt")
        .lines()
        .map(str::trim)
        .filter(|s| !s.is_empty() && !s.starts_with('#'))
    {
        let (spec, text) = line.split_once('|').unwrap_or((line, ""));
        let (id, props) = spec.split_once(' ').unwrap();
        if id == "@slider" {
            let (_, title, min, max, _) = SLIDERS.iter().find(|s| s.0 == text).unwrap();
            let row = format!("row_{text}");
            q(&format!("add {props} h"), &row, "");
            q(&format!("add {row} label role:field stretch:1"), "", title);
            q(
                &format!("add {row} label role:value center"),
                &format!("val_{text}"),
                "",
            );
            q(&format!("add {props} slider {min} {max}"), text, "");
        } else {
            q(
                &format!("add {props}"),
                if id == "-" { "" } else { id },
                text,
            );
        }
    }
    q(
        "style",
        "hud_streak",
        "color:#e3f1f7;font:700 14px 'Segoe UI';",
    );
    q("style", "readout", "color:white;font-weight:800;");
    q(
        "style",
        "boxlabel",
        "border:3px solid #f5ae66;background:rgba(245,174,102,30);color:white;font-weight:bold;",
    );
    for id in [
        "advanced",
        "sidebar",
        "readout",
        "hud_streak",
        "streak_preview",
    ] {
        show(id, false);
    }
    nav(0);
}

pub fn map_panel(waiting: bool) {
    q(
        "style",
        "panel",
        if waiting {
            "QFrame#overlayPanel {background:transparent;border:none;}"
        } else {
            "QFrame#overlayPanel {background:rgba(0,0,0,205);border:1px solid rgba(245,174,102,110);border-radius:5px;}"
        },
    );
}

pub fn game_status(running: bool) {
    let dot = image::RgbaImage::from_fn(22, 22, |x, y| {
        let d = (x as f32 - 10.5).hypot(y as f32 - 10.5);
        let core = (4.8 - d).clamp(0., 1.);
        if running {
            let halo = 0.42 * ((11. - d) / 7.).clamp(0., 1.).powi(2);
            image::Rgba([87, 241, 146, (255. * core.max(halo)) as u8])
        } else {
            image::Rgba([158, 158, 162, (255. * core) as u8])
        }
    });
    draw("game_dot", &dot);
    let tip = if running {
        "Dead by Daylight is running"
    } else {
        "Dead by Daylight is not running"
    };
    q("tip", "game_badge", tip);
}
