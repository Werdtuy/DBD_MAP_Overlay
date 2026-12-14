use super::*;
use std::{mem::zeroed, ptr::null_mut as nil};
use windows_sys::Win32::{Foundation::*, Graphics::Gdi::*, UI::WindowsAndMessaging::*}; // GDI owns the pixels until the bitmap is deselected and deleted.
struct Surface {
    dc: HDC,
    bmp: HBITMAP,
    old: HGDIOBJ,
    data: *mut u8,
    len: usize,
}
impl Surface {
    fn new(w: i32, h: i32) -> Option<Self> {
        unsafe {
            let mut info: BITMAPINFO = zeroed();
            info.bmiHeader = BITMAPINFOHEADER {
                biSize: 40,
                biWidth: w,
                biHeight: -h,
                biPlanes: 1,
                biBitCount: 32,
                ..zeroed()
            };
            let dc = CreateCompatibleDC(nil());
            if dc.is_null() {
                return None;
            }
            let mut bits = nil();
            let bmp = CreateDIBSection(dc, &info, DIB_RGB_COLORS, &mut bits, nil(), 0);
            if bmp.is_null() {
                DeleteDC(dc);
                return None;
            }
            let old = SelectObject(dc, bmp);
            Some(Self {
                dc,
                bmp,
                old,
                data: bits.cast(),
                len: (w * h * 4) as usize,
            })
        }
    }
    fn pixels(&mut self) -> &mut [u8] {
        unsafe { std::slice::from_raw_parts_mut(self.data, self.len) }
    }
}
impl Drop for Surface {
    fn drop(&mut self) {
        unsafe {
            SelectObject(self.dc, self.old);
            DeleteObject(self.bmp);
            DeleteDC(self.dc);
        }
    }
}
use std::{
    io::Write,
    os::windows::process::CommandExt,
    process::{Command, Stdio},
};
use windows_sys::Win32::System::Threading::*;

pub fn device_name(s: Screen) -> Option<String> {
    unsafe {
        let mon = MonitorFromPoint(
            POINT {
                x: s.x + 1,
                y: s.y + 1,
            },
            MONITOR_DEFAULTTONULL,
        );
        let mut info: MONITORINFOEXW = zeroed();
        info.monitorInfo.cbSize = std::mem::size_of::<MONITORINFOEXW>() as u32;
        if GetMonitorInfoW(mon, &mut info.monitorInfo) == 0 {
            return None;
        }
        Some(
            String::from_utf16_lossy(&info.szDevice)
                .trim_end_matches('\0')
                .to_owned(),
        )
    }
}
pub fn focused(game: &Value) -> bool {
    if !yes(&game["require_focus"]) {
        return true;
    }
    unsafe {
        let mut title = [0u16; 512];
        let n = GetWindowTextW(GetForegroundWindow(), title.as_mut_ptr(), 512);
        let title = String::from_utf16_lossy(&title[..n.max(0) as usize]).to_lowercase();
        if game["window_title_keywords"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .any(|s| !s.is_empty() && title.contains(&s.to_lowercase()))
        {
            return true;
        }
        let mut pid = 0;
        GetWindowThreadProcessId(GetForegroundWindow(), &mut pid);
        let handle = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
        if handle.is_null() {
            return false;
        }
        let mut buf = [0u16; 1024];
        let mut len = 1024;
        let ok = QueryFullProcessImageNameW(handle, 0, buf.as_mut_ptr(), &mut len);
        CloseHandle(handle);
        if ok == 0 {
            return false;
        }
        let path = String::from_utf16_lossy(&buf[..len as usize]).to_lowercase();
        let name = path
            .rsplit(char::from(92))
            .next()
            .unwrap_or("")
            .trim_end_matches(".exe");
        matches!(
            name,
            "deadbydaylight" | "deadbydaylight-win64-shipping" | "deadbydaylight-egs-shipping"
        ) || game["process_names"]
            .as_array()
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
            .any(|v| v.to_lowercase().trim_end_matches(".exe") == name)
    }
}
pub fn ocr(data: &[u8], exe: &str) -> std::result::Result<String, String> {
    let mut proc = Command::new(exe)
        .args(["stdin", "stdout", "--psm", "6"])
        .creation_flags(0x08000000)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .map_err(|e| e.to_string())?;
    let written = proc.stdin.take().unwrap().write_all(data);
    let out = proc.wait_with_output().map_err(|e| e.to_string())?;
    written.map_err(|e| e.to_string())?;
    if !out.status.success() {
        return Err(String::from_utf8_lossy(&out.stderr).into_owned());
    }
    Ok(String::from_utf8_lossy(&out.stdout).into_owned())
}

pub fn find() -> (String, String) {
    let mut dirs = vec![];
    for key in ["ProgramFiles", "ProgramFiles(x86)", "LOCALAPPDATA"] {
        if let Some(d) = std::env::var_os(key) {
            let p = PathBuf::from(d);
            dirs.push(p.join("Tesseract-OCR"));
            dirs.push(p.join("Programs/Tesseract-OCR"));
        }
    }
    dirs.extend(
        std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
            .filter(|d| d.is_absolute()),
    );
    let mut log = String::new();
    for d in dirs {
        let p = d.join("tesseract.exe");
        log.push_str(&format!("{}\n", p.display()));
        if p.is_file() {
            return (p.display().to_string(), format!("Found Tesseract\n{log}"));
        }
    }
    (
        String::new(),
        format!("Tesseract missing. Choose Browse to locate tesseract.exe.\n{log}"),
    )
}
fn clean(s: &str) -> String {
    use unicode_normalization::UnicodeNormalization;
    s.replace('|', "I")
        .nfkd()
        .filter(|c| c.is_alphanumeric() || c.is_whitespace())
        .collect::<String>()
        .to_lowercase()
        .split_whitespace()
        .map(|s| match s {
            "lrys" => "lerys",
            "mem" => "memorial",
            _ => s,
        })
        .collect::<Vec<_>>()
        .join(" ")
}
pub fn identify(lib: &Library, raw: &str, threshold: f64) -> (String, f64) {
    let t = clean(raw);
    let mut hits = vec![];
    for (name, assets) in lib {
        let key = clean(name);
        let mut score: f64 = 0.;
        for a in assets.iter().flat_map(|a| &a.aliases) {
            let alias = clean(a);
            if alias.is_empty() {
                continue;
            }
            let exact = t == alias;
            let partial = format!(" {t} ").contains(&format!(" {alias} "));
            let value = if partial {
                if alias == key {
                    if exact { 1. } else { 0.99 }
                } else if alias.contains(&key) {
                    0.985
                } else {
                    0.82
                }
            } else {
                let shared = alias
                    .split_whitespace()
                    .any(|w| w.len() >= 3 && t.split_whitespace().any(|v| v == w));
                if !shared {
                    continue;
                }
                let cap = if key
                    .split_whitespace()
                    .any(|w| t.split_whitespace().any(|v| v == w))
                {
                    1.
                } else {
                    0.7
                };
                strsim::normalized_levenshtein(&t, &alias).min(cap)
            };
            score = score.max(value);
        }
        hits.push((score, name));
    }
    hits.sort_by(|a, b| b.0.total_cmp(&a.0));
    let Some(&(score, name)) = hits.first() else {
        return (String::new(), 0.);
    };
    let ambiguous = hits.get(1).is_some_and(|v| v.0 == score);
    (
        if score >= threshold && !ambiguous {
            name.clone()
        } else {
            String::new()
        },
        score,
    )
}
pub fn capture([x, y, w, h]: [i32; 4]) -> Result<image::GrayImage> {
    ensure!(
        w > 0 && h > 0 && w as i64 * h as i64 <= 40000000,
        "Invalid scan box"
    );
    unsafe {
        let mut buf = Surface::new(w, h).context("Capture allocation failed")?;
        let screen = GetDC(nil());
        ensure!(!screen.is_null(), "Desktop unavailable");
        let ok = BitBlt(buf.dc, 0, 0, w, h, screen, x, y, SRCCOPY);
        ReleaseDC(nil(), screen);
        GdiFlush();
        ensure!(ok != 0, "Screen capture failed");
        let data = buf
            .pixels()
            .chunks_exact(4)
            .map(|p| ((p[0] as u32 * 29 + p[1] as u32 * 150 + p[2] as u32 * 77) >> 8) as u8)
            .collect();
        image::GrayImage::from_raw(w as _, h as _, data).context("Invalid capture")
    }
}
pub type Templates = std::collections::HashMap<PathBuf, (std::time::SystemTime, image::GrayImage)>;
pub fn run(
    region: [i32; 4],
    d: &Value,
    lib: &Library,
    engine: Option<&engine::Engine>,
    cache: &mut Templates,
) -> Result<Value> {
    let img = capture(region)?;
    let exe = text(&d["tesseract_cmd"]);
    let res = if let Some(api) = engine {
        api.recognize(&img).map_err(|e| e.to_string())
    } else if Path::new(exe).is_file()
        && Path::new(exe)
            .file_name()
            .is_some_and(|n| n.eq_ignore_ascii_case("tesseract.exe"))
    {
        let mut bytes = format!("P5\n{} {}\n255\n", img.width(), img.height()).into_bytes();
        bytes.extend_from_slice(img.as_raw());
        ocr(&bytes, exe)
    } else {
        Err("Tesseract missing. Use Find or Browse on the OCR page.".into())
    };
    let raw = res.as_deref().unwrap_or("").trim();
    let (mut name, mut score) = identify(lib, raw, num(&d["confidence_threshold"]));
    let mut source = "OCR";
    if name.is_empty() && yes(&d["fallback_template_matching"]) {
        use image::imageops::{FilterType, resize};
        let probe = resize(&img, 96, 96, FilterType::Triangle);
        let mut best = num(&d["template_threshold"]);
        for (n, assets) in lib {
            for asset in assets {
                let Ok(modified) = asset.path.metadata().and_then(|m| m.modified()) else {
                    continue;
                };
                if cache.get(&asset.path).is_none_or(|v| v.0 != modified) {
                    let Ok(img) = image::open(&asset.path) else {
                        continue;
                    };
                    cache.insert(
                        asset.path.clone(),
                        (
                            modified,
                            resize(&img.to_luma8(), 96, 96, FilterType::Triangle),
                        ),
                    );
                }
                if let Some((_, sample)) = cache.get(&asset.path) {
                    let diff: u64 = probe
                        .iter()
                        .zip(sample.iter())
                        .map(|(a, b)| a.abs_diff(*b) as u64)
                        .sum();
                    let s = 1. - diff as f64 / (96. * 96. * 255.);
                    if s > best {
                        best = s;
                        score = s;
                        name = n.clone();
                        source = "Template";
                    }
                }
            }
        }
    }
    if name.is_empty() {
        if let Err(e) = res {
            anyhow::bail!("{e}")
        }
    }
    Ok(json!({"name":name,"score":score,"source":source,"raw":raw}))
}
