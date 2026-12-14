use super::*;
use image::{AnimationDecoder, RgbaImage, imageops};
use std::{collections::BTreeMap, io::BufReader};
pub fn text(v: &Value) -> &str {
    v.as_str().unwrap_or_default()
}
pub fn yes(v: &Value) -> bool {
    v.as_bool().unwrap_or_default()
}
pub fn int(v: &Value) -> i32 {
    v.as_i64().unwrap_or_default() as i32
}
pub fn num(v: &Value) -> f64 {
    v.as_f64().unwrap_or_default()
}
pub fn defaults() -> Value {
    serde_json::from_str(include_str!("defaults.json")).unwrap()
}
fn merge(a: &mut Value, b: &Value) {
    if let (Some(dst), Some(src)) = (a.as_object_mut(), b.as_object()) {
        for (k, v) in src {
            merge(dst.entry(k).or_insert(Value::Null), v)
        }
    } else if !b.is_null() {
        *a = b.clone()
    }
}
pub fn config(path: &Path) -> Result<Value> {
    let mut cfg = defaults();
    if path.exists() {
        let raw: Value = serde_json::from_slice(&fs::read(path)?)?;
        ensure!(raw.is_object(), "Invalid settings");
        merge(&mut cfg, &raw);
    }
    let def = defaults();
    for key in ["detection", "hotkeys", "updates", "escape_streak", "game"] {
        ensure!(cfg[key].is_object(), "Invalid section {key}");
    }
    let active = text(&cfg["active_profile"]).to_owned();
    let profiles = cfg["profiles"]
        .as_array_mut()
        .context("Invalid profile list")?;
    for item in profiles.iter_mut() {
        let mut p = def["profiles"][0].clone();
        merge(&mut p, item);
        ensure!(p["overlay"].is_object(), "Invalid profile");
        *item = p;
    }
    if !profiles.iter().any(|p| p["name"] == active) {
        let mut p = def["profiles"][0].clone();
        p["name"] = json!(active);
        profiles.push(p);
    }
    let s = &mut cfg["escape_streak"];
    if text(&s["sync_player_id"]).is_empty() {
        s["sync_player_id"] = json!(uuid::Uuid::new_v4().simple().to_string());
    }
    if !text(&s["sync_player_tag"]).contains('#') {
        let n = u32::from_str_radix(text(&s["sync_player_id"]).get(..8).unwrap_or("0"), 16)
            .unwrap_or(0)
            % 10000;
        s["sync_player_tag"] = json!(format!("Player#{n:04}"));
    }
    Ok(cfg)
}
pub fn save(path: &Path, c: &Value) -> Result<()> {
    let tmp = path.with_extension("tmp");
    fs::write(&tmp, serde_json::to_vec_pretty(c)?)?;
    fs::rename(tmp, path)?;
    Ok(())
}
pub fn profile(c: &Value) -> usize {
    c["profiles"]
        .as_array()
        .unwrap()
        .iter()
        .position(|v| v["name"] == c["active_profile"])
        .unwrap_or(0)
}
pub fn overlay(c: &Value) -> &Value {
    &c["profiles"][profile(c)]["overlay"]
}
pub fn corner(s: &str) -> (i32, i32) {
    match s {
        "top_left" => (0, 0),
        "top_center" => (0, 1),
        "top_right" => (0, 3),
        "middle_left" => (1, 0),
        "bottom_left" => (3, 0),
        "bottom_center" => (3, 1),
        "bottom_right" => (3, 3),
        _ => {
            if let Some((r, col)) = s.strip_prefix("grid_").and_then(|v| v.split_once('_')) {
                if let (Ok(r @ 0..=3), Ok(col @ 0..=3)) = (r.parse::<i32>(), col.parse::<i32>()) {
                    if r == 0 || col == 0 || r == 3 || col == 3 {
                        return (r, col);
                    }
                }
            }
            (1, 3)
        }
    }
}
#[derive(Clone, Debug)]
pub struct Asset {
    pub path: PathBuf,
    pub aliases: Vec<String>,
}
pub type Library = BTreeMap<String, Vec<Asset>>;
// Keep individual names for OCR and manual selection. Only cycling uses the family.
pub fn variant_family(name: &str) -> (&str, u8) {
    let Some((base, suffix)) = name.rsplit_once(' ') else {
        return (name, 0);
    };
    let number = match suffix {
        "I" | "1" => 1,
        "II" | "2" => 2,
        "III" | "3" => 3,
        "IV" | "4" => 4,
        // Earlier Hens metadata misspelled the fourth Preschool layout.
        "IIIV" if base == "Preschool" => 4,
        "V" | "5" => 5,
        "VI" | "6" => 6,
        "VII" | "7" => 7,
        "VIII" | "8" => 8,
        "IX" | "9" => 9,
        "X" | "10" => 10,
        _ => return (name, 0),
    };
    (base, number)
}
pub fn same_map(a: &str, b: &str) -> bool {
    variant_family(a)
        .0
        .eq_ignore_ascii_case(variant_family(b).0)
}
pub fn variants<'a>(lib: &'a Library, name: &str) -> Vec<(&'a str, usize)> {
    let mut group: Vec<_> = lib
        .iter()
        .filter(|(key, _)| same_map(key, name))
        .flat_map(|(key, assets)| (0..assets.len()).map(move |i| (key.as_str(), i)))
        .collect();
    group.sort_by_key(|(key, _)| variant_family(key).1);
    group
}
pub fn library(path: &Path) -> Result<Library> {
    fn walk(dir: &Path, files: &mut Vec<PathBuf>) -> Result<()> {
        for f in fs::read_dir(dir)? {
            let f = f?;
            let ty = f.file_type()?;
            if ty.is_dir() {
                walk(&f.path(), files)?
            } else if ty.is_file()
                && matches!(
                    f.path()
                        .extension()
                        .unwrap_or_default()
                        .to_string_lossy()
                        .to_ascii_lowercase()
                        .as_str(),
                    "gif" | "png" | "webp" | "jpeg" | "jpg"
                )
            {
                files.push(f.path())
            }
        }
        Ok(())
    }
    let mut files = vec![];
    walk(path, &mut files)?;
    files.sort_by_cached_key(|f| f.to_string_lossy().to_lowercase());
    let mut lib = Library::new();
    for p in files {
        let base = p
            .file_stem()
            .unwrap()
            .to_string_lossy()
            .split(" - ")
            .next()
            .unwrap()
            .replace(['_', '-'], " ")
            .split_whitespace()
            .collect::<Vec<_>>()
            .join(" ");
        let meta: Value = fs::read(format!("{}.json", p.display()))
            .ok()
            .and_then(|s| serde_json::from_slice(&s).ok())
            .unwrap_or_default();
        let name = meta["name"]
            .as_str()
            .filter(|s| !s.is_empty() && !s.contains(['\r', '\n']))
            .unwrap_or(&base)
            .to_owned();
        let mut aliases = vec![name.clone(), base];
        aliases.extend(
            meta["aliases"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|a| a.as_str().map(str::to_owned)),
        );
        lib.entry(name)
            .or_default()
            .push(Asset { path: p, aliases });
    }
    Ok(lib)
}
pub struct Animation {
    pub frames: Vec<(RgbaImage, u32)>,
    pub index: usize,
    pub gif: bool,
}
impl Animation {
    pub fn load(p: &Path) -> Result<Self> {
        let ext = p
            .extension()
            .unwrap_or_default()
            .to_string_lossy()
            .to_ascii_lowercase();
        let f = BufReader::new(fs::File::open(p)?);
        let frames = match ext.as_str() {
            "gif" => Some(image::codecs::gif::GifDecoder::new(f)?.into_frames()),
            "webp" => {
                let d = image::codecs::webp::WebPDecoder::new(f)?;
                if d.has_animation() {
                    Some(d.into_frames())
                } else {
                    None
                }
            }
            _ => None,
        };
        let mut out = vec![];
        if let Some(frames) = frames {
            for f in frames {
                let f = f?;
                let (n, d) = f.delay().numer_denom_ms();
                out.push((
                    f.into_buffer(),
                    if n == 0 { 100 } else { (n / d.max(1)).max(20) },
                ));
            }
        } else {
            out.push((image::open(p)?.into_rgba8(), 100));
        }
        ensure!(!out.is_empty(), "No frames");
        Ok(Self {
            frames: out,
            index: 0,
            gif: ext == "gif",
        })
    }
}
pub fn render(img: &RgbaImage, o: &Value, size: u32) -> RgbaImage {
    let target = (size as f64 * num(&o["zoom"]).clamp(0.2, 3.0)) as u32;
    let (w, h) = img.dimensions();
    let ratio = (target as f64 / w.max(h) as f64).min(1.);
    let mut out = RgbaImage::new(size, size);
    let resized;
    let src = if ratio < 1. {
        resized = imageops::resize(
            img,
            ((ratio * w as f64).round() as u32).max(1),
            ((ratio * h as f64).round() as u32).max(1),
            imageops::FilterType::Lanczos3,
        );
        &resized
    } else {
        img
    };
    let offset = |n: u32| (size as i64 - n as i64).div_euclid(2);
    imageops::overlay(&mut out, src, offset(src.width()), offset(src.height()));
    let r = int(&o["corner_radius"]).clamp(0, size as i32 / 2);
    let border = int(&o["border_width"]).clamp(0, 40);
    if r > 0 || border > 0 {
        let color =
            hex::decode(text(&o["border_color"]).trim_start_matches('#')).unwrap_or_default();
        for (x, y, p) in out.enumerate_pixels_mut() {
            let a = x.min(size - 1 - x) as i32;
            let b = y.min(size - 1 - y) as i32;
            let dist = (r - a).max(0).pow(2) + (r - b).max(0).pow(2);
            if dist > r * r {
                p[3] = 0
            } else if border > 0
                && color.len() == 3
                && (a.min(b) < border || dist > (r - border).max(0).pow(2))
            {
                *p = image::Rgba([color[0], color[1], color[2], 230])
            }
        }
    }
    out
}
#[derive(Clone, Copy, Debug)]
pub struct Screen {
    pub x: i32,
    pub y: i32,
    pub w: i32,
    pub h: i32,
    pub scale: f64,
}
impl Screen {
    pub fn physical(self) -> [i32; 4] {
        [
            self.x,
            self.y,
            (self.w as f64 * self.scale).round() as i32,
            (self.h as f64 * self.scale).round() as i32,
        ]
    }
    pub fn region(self, d: &Value, auto: bool, screens: &[Screen]) -> [i32; 4] {
        let [x, y, w, h] = self.physical();
        if auto {
            let rw = ((w as f64 * num(&d["auto_region_width_ratio"])) as i32)
                .max(260)
                .min(w);
            let rh = ((h as f64 * num(&d["auto_region_height_ratio"])) as i32)
                .max(58)
                .min(h);
            return [
                x + w / 2 - rw / 2,
                y + ((h as f64 * num(&d["auto_region_top_ratio"])) as i32).clamp(0, h - rh),
                rw,
                rh,
            ];
        }
        let a = &d["ocr_region"];
        let (mut l, mut t, rw, rh) = (
            int(&a[0]),
            int(&a[1]),
            int(&a[2]).clamp(1, w),
            int(&a[3]).clamp(1, h),
        );
        for s in screens {
            let [sx, sy, sw, sh] = s.physical();
            if (sx..sx + sw).contains(&l.saturating_add(rw / 2))
                && (sy..sy + sh).contains(&t.saturating_add(rh / 2))
            {
                l = x
                    + (((l - sx) as f64 / (sw - rw).max(1) as f64) * (w - rw) as f64).round()
                        as i32;
                t = y
                    + (((t - sy) as f64 / (sh - rh).max(1) as f64) * (h - rh) as f64).round()
                        as i32;
                break;
            }
        }
        [l.clamp(x, x + w - rw), t.clamp(y, y + h - rh), rw, rh]
    }
}

pub fn import_map(src: &Path, dir: &Path) -> Result<PathBuf> {
    let dst = dir.join(src.file_name().context("Invalid image path")?);
    ensure!(
        matches!(
            src.extension()
                .unwrap_or_default()
                .to_string_lossy()
                .to_ascii_lowercase()
                .as_str(),
            "gif" | "png" | "webp" | "jpeg" | "jpg"
        ),
        "Unsupported map format"
    );
    image::open(src)?;
    let mut input = fs::File::open(src)?;
    let mut out =
        fs::File::create_new(&dst).context("Cannot add map. Check for duplicate filenames.")?;
    std::io::copy(&mut input, &mut out)?;
    let meta = PathBuf::from(format!("{}.json", src.display()));
    let target = PathBuf::from(format!("{}.json", dst.display()));
    if meta.is_file() && !target.exists() {
        fs::copy(meta, target)?;
    }
    Ok(dst)
}

// Trim transparent letterboxing on the HUD only. Animated frames use their
// shared canvas bounds to keep the window stationary throughout the loop.
pub fn hud_image<'a>(
    img: &'a image::RgbaImage,
    animation: Option<(&image::RgbaImage, &Value)>,
) -> std::borrow::Cow<'a, image::RgbaImage> {
    let (w, h) = img.dimensions();
    let (x, y, right, bottom) = if let Some((src, o)) = animation {
        if int(&o["border_width"]) > 0 {
            return std::borrow::Cow::Borrowed(img);
        }
        let target = (w as f64 * num(&o["zoom"]).clamp(0.2, 3.0)) as u32;
        let ratio = (target as f64 / src.width().max(src.height()) as f64).min(1.);
        let rw = ((src.width() as f64 * ratio).round() as u32).clamp(1, w);
        let rh = ((src.height() as f64 * ratio).round() as u32).clamp(1, h);
        let (x, y) = ((w - rw) / 2, (h - rh) / 2);
        (x, y, x + rw, y + rh)
    } else {
        let (mut x, mut y, mut right, mut bottom) = (w, h, 0, 0);
        for (i, j, p) in img.enumerate_pixels() {
            if p[3] != 0 {
                x = x.min(i);
                y = y.min(j);
                right = right.max(i + 1);
                bottom = bottom.max(j + 1)
            }
        }
        (x, y, right, bottom)
    };
    if right <= x || bottom <= y || (right - x == w && bottom - y == h) {
        return std::borrow::Cow::Borrowed(img);
    }
    std::borrow::Cow::Owned(imageops::crop_imm(img, x, y, right - x, bottom - y).to_image())
}
