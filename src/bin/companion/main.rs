#![windows_subsystem = "windows"]
use anyhow::{Context, Result, ensure};
use serde_json::{Value, json};
use std::{
    fs,
    io::Write,
    path::{Path, PathBuf},
    sync::mpsc::{self, Receiver, Sender},
    time::{Duration, Instant},
};
mod cleanup;
mod engine;
mod model;
mod scan;
mod services;
#[cfg(test)]
mod tests;
mod ui;
mod update;
mod windows;
use model::*;
use ui::*;
const SETTINGS: &str = "config/settings.json";
type Job = (String, Result<Value>);
struct App {
    cfg: Value,
    dir: PathBuf,
    lib: std::sync::Arc<Library>,
    worker: Sender<engine::Task>,
    selected: String,
    variant: usize,
    anim: Option<Animation>,
    hud_size: (i32, i32),
    frame_cache: std::collections::HashMap<usize, (image::RgbaImage, Option<image::RgbaImage>)>,
    screens: Vec<Screen>,
    bindings: windows::Bindings,
    tx: Sender<Job>,
    rx: Receiver<Job>,
    sidebar: bool,
    advanced: bool,
    ocr_busy: bool,
    pending_ocr: Option<String>,
    sync_busy: bool,
    hens_busy: bool,
    dirty: bool,
    online: bool,
    queued_push: bool,
    next_frame: Option<Instant>,
    discard_sync: bool,
    box_until: Option<Instant>,
    readout: Option<Instant>,
    smoke: bool,
    epoch: u64,
    restart: bool,
}
fn log(msg: impl AsRef<str>) {
    let line = format!(
        "{}  {}",
        chrono::Local::now().format("%H:%M:%S"),
        msg.as_ref()
    );
    q("append", "logs", &line);
    if let Ok(mut f) = fs::OpenOptions::new()
        .create(true)
        .append(true)
        .open("logs/overlay.log")
    {
        let _ = writeln!(f, "{line}");
    }
}
fn readout(k: &str, n: f64) {
    set(
        &format!("val_{k}"),
        match k {
            "opacity" | "confidence_threshold" => format!("{}%", (n * 100.).round()),
            "size" | "corner_radius" => format!("{n} px"),
            _ => format!("{n}×"),
        },
    );
}
impl App {
    fn init(cfg: Value, smoke: bool, online: bool) -> Result<Self> {
        let dir = PathBuf::from(text(&cfg["maps_dir"]));
        ensure!(!dir.as_os_str().is_empty(), "Invalid map folder");
        fs::create_dir_all(&dir)?;
        fs::create_dir_all("logs")?;
        let mut screens = vec![];
        let mut names = vec![];
        for row in q("screens", "", "").lines() {
            let a: Vec<_> = row.split('|').collect();
            let s = Screen {
                x: a[1].parse()?,
                y: a[2].parse()?,
                w: a[3].parse()?,
                h: a[4].parse()?,
                scale: a[5].parse()?,
            };
            let [_, _, w, h] = s.physical();
            names.push(format!(
                "{} ({w}x{h})",
                scan::device_name(s).unwrap_or_else(|| a[0].to_string())
            ));
            screens.push(s);
        }
        ensure!(!screens.is_empty(), "No display available");
        let mut index: Vec<_> = (0..screens.len()).collect();
        index.sort_by_key(|&i| {
            names[i]
                .split(' ')
                .next()
                .unwrap_or("")
                .rsplit("DISPLAY")
                .next()
                .and_then(|s| s.parse::<u32>().ok())
                .unwrap_or(999)
        });
        screens = index.iter().map(|&i| screens[i]).collect();
        q(
            "items",
            "monitor_index",
            index
                .iter()
                .enumerate()
                .map(|(i, &j)| {
                    format!(
                        "Display {}  ·  {}",
                        i + 1,
                        names[j]
                            .split_once('(')
                            .map(|(_, size)| size.trim_end_matches(')').replace('x', " × "))
                            .unwrap_or_default()
                    )
                })
                .collect::<Vec<_>>()
                .join("\n"),
        );
        let (tx, rx) = mpsc::channel();

        let mut a = Self {
            cfg,
            dir,
            lib: Default::default(),
            worker: engine::worker(tx.clone()),
            selected: String::new(),
            variant: 0,
            anim: None,
            hud_size: (0, 0),
            frame_cache: Default::default(),
            screens,
            bindings: Default::default(),
            tx,
            rx,
            sidebar: false,
            advanced: false,
            ocr_busy: false,
            pending_ocr: None,
            sync_busy: false,
            hens_busy: false,
            dirty: false,
            online,
            queued_push: false,
            next_frame: None,
            discard_sync: false,
            box_until: None,
            readout: None,
            smoke,
            epoch: 0,
            restart: false,
        };
        q("style", "line", "background:#433731");
        a.find(false);
        for k in KEYS {
            set(&format!("key_{k}"), text(&a.cfg["hotkeys"][k]));
        }
        a.apply_keys()?;
        a.controls();
        a.streak();
        set("code", text(&a.cfg["escape_streak"]["sync_lobby_code"]));
        a.reload()?;
        if !smoke && yes(&a.cfg["map_library_visible"]) {
            a.action("library", "")?;
        }
        if !online {
            set(
                "syncstatus",
                "Local session. Online sync starts only when you connect.",
            );
        }
        set("watch", (!smoke && windows::registered()) as i32);
        log(format!("Ready. Loaded {} maps", a.lib.len()));
        Ok(a)
    }
    fn find(&mut self, force: bool) {
        let d = &mut self.cfg["detection"];
        if force || !Path::new(text(&d["tesseract_cmd"])).is_file() {
            let (exe, report) = scan::find();
            set("search", report);
            if !exe.is_empty() {
                d["tesseract_cmd"] = json!(exe);
                self.dirty = true;
            }
        } else {
            set(
                "search",
                format!("Found Tesseract:\n{}", text(&d["tesseract_cmd"])),
            );
        }
        set("tesseract_cmd", text(&d["tesseract_cmd"]));
    }
    fn apply_keys(&mut self) -> Result<()> {
        let mut k = self.cfg["hotkeys"].clone();
        for id in KEYS {
            k[id] = json!(get(&format!("key_{id}")).trim())
        }
        match windows::Bindings::parse(&k) {
            Ok(keys) => self.bindings = keys,
            Err(e) => {
                set("keystatus", e.to_string());
                log(e.to_string());
                return Ok(());
            }
        }
        let (vk, mods) = self.bindings.variant_key();
        q("bind_variant", &vk.to_string(), mods);
        for (label, key) in [
            ("toggle_label", "toggle_overlay"),
            ("scan_key", "force_update_map"),
            ("variant_key", "cycle_variant"),
        ] {
            let v = text(&k[key]);
            show(label, !v.is_empty());
            set(label, v.replace('+', " + ").to_uppercase());
        }
        set(
            "force_update_map",
            format!(
                "Force Update Map ({})",
                text(&k["force_update_map"]).to_uppercase()
            ),
        );
        self.cfg["hotkeys"] = k;
        set("keystatus", "Shortcuts applied.");
        Ok(())
    }
    fn screen(&self) -> Screen {
        self.screens[(int(&overlay(&self.cfg)["monitor_index"]).max(0) as usize)
            .min(self.screens.len() - 1)]
    }
    fn region(&self, force: bool) -> [i32; 4] {
        let d = &self.cfg["detection"];
        self.screen()
            .region(d, force || yes(&d["auto_ocr_region"]), &self.screens)
    }
    fn coords(&self) {
        let auto = yes(&self.cfg["detection"]["auto_ocr_region"]);
        for (i, v) in self.region(false).iter().enumerate() {
            let id = format!("r{i}");
            set(&id, v);
            q("enabled", &id, (!auto) as i32);
        }
    }
    fn controls(&self) {
        q(
            "forest_rate",
            "stage",
            yes(&self.cfg["detection"]["performance_mode"]) as i32,
        );
        let o = overlay(&self.cfg);
        let d = &self.cfg["detection"];
        for k in ["enabled", "rotate_with_minimap"] {
            set(k, yes(&o[k]) as i32);
        }
        for k in [
            "performance_mode",
            "fallback_template_matching",
            "auto_ocr_region",
        ] {
            set(k, yes(&d[k]) as i32);
        }
        set("auto", yes(&d["enabled"]) as i32);
        set(
            "monitor_index",
            (int(&o["monitor_index"]).max(0) as usize).min(self.screens.len() - 1),
        );
        let (r, c) = corner(text(&o["corner"]));
        set("corner", format!("grid_{r}_{c}"));
        for (k, _title, _, _, scale) in SLIDERS {
            let value = num(if k == "confidence_threshold" {
                &d[k]
            } else {
                &o[k]
            });
            set(k, (value * scale as f64).round());
            readout(k, value);
        }
        q(
            "items",
            "profile",
            self.cfg["profiles"]
                .as_array()
                .unwrap()
                .iter()
                .map(|p| text(&p["name"]))
                .collect::<Vec<_>>()
                .join("\n"),
        );
        set("profile", profile(&self.cfg));
        self.coords();
    }
    fn streak(&self) {
        let s = &self.cfg["escape_streak"];
        let enabled = yes(&s["enabled"]);
        set("show_streak", enabled as i32);
        set("streak", int(&s["streak"]));
        set("lobby_code", text(&s["lobby_code"]));
        set(
            "sync_enabled",
            (self.online && yes(&s["sync_enabled"])) as i32,
        );
        let v = format!("ESCAPE STREAK  {}", int(&s["streak"]).max(0));
        set(
            "preview_title",
            format!("Escape streak    {}", int(&s["streak"])),
        );
        set("hud_streak", &v);
        show("hud_streak", enabled);
        show("streak_preview", enabled);
    }
    fn reload(&mut self) -> Result<()> {
        self.lib = library(&self.dir)?.into();
        q(
            "items",
            "maps",
            self.lib.keys().cloned().collect::<Vec<_>>().join("\n"),
        );
        q("filter", "maps", get("filter"));
        // Library refreshes (including the startup sync) are not map detections.
        if self.lib.contains_key(&self.selected) {
            match self.select(&self.selected.clone(), false) {
                Ok(()) => return Ok(()),
                Err(e) => log(format!("{e:#}")),
            }
        }
        if !self.selected.is_empty() {
            self.epoch += 1;
        }
        self.selected.clear();
        self.variant = 0;
        self.anim = None;
        map_panel(true);
        self.readout = None;
        show("readout", false);
        set("maps", -1);
        set("current", "");
        set("realm", "");
        q("tip", "cycle_variant", "Select a map first");
        self.frame();
        self.layout();
        Ok(())
    }
    fn select(&mut self, n: &str, cycle: bool) -> Result<()> {
        let group = variants(&self.lib, n);
        let assets = self.lib.get(n).context("Map unavailable")?;
        if cycle && group.len() == 1 {
            log(format!("{n} has no other variants"));
            return Ok(());
        }
        let current = if self.selected == n {
            self.variant % assets.len()
        } else {
            0
        };
        let pos = group
            .iter()
            .position(|&entry| entry == (n, current))
            .context("Variant not found")?;
        let position = (pos + usize::from(cycle)) % group.len();
        let total = group.len();
        let (n, idx) = group[position];
        let assets = &self.lib[n];
        let anim =
            Animation::load(&assets[idx].path).with_context(|| format!("Cannot open {n}"))?;
        if self.anim.is_none() {
            map_panel(false);
        }
        self.anim = Some(anim);
        self.selected = n.to_owned();
        self.variant = idx;
        self.epoch += 1;
        self.cfg["last_selected_map"] = json!(n);
        self.dirty = true;
        set("current", n);
        let metadata: Value = fs::read(format!("{}.json", assets[idx].path.display()))
            .ok()
            .and_then(|b| serde_json::from_slice(&b).ok())
            .unwrap_or_default();
        set(
            "realm",
            metadata["realm"]
                .as_str()
                .unwrap_or("Local map")
                .to_uppercase(),
        );
        q(
            "tip",
            "cycle_variant",
            format!("Variant {} of {total}", position + 1),
        );
        set("maps", self.lib.keys().position(|s| s == n).unwrap());
        self.readout = None;
        show("readout", false);
        log(format!(
            "Selected {n} · variant {} of {total}",
            position + 1
        ));
        self.frame();
        self.layout();
        Ok(())
    }
    fn frame(&mut self) {
        self.frame_cache.clear();
        self.paint_frame();
    }
    fn paint_frame(&mut self) {
        self.next_frame = None;
        let Some(a) = &self.anim else {
            let width = int(&overlay(&self.cfg)["size"]).clamp(120, 360) as i32;
            let height = (width / 5).clamp(42, 64);
            self.hud_size = (width, height);
            q("waiting", "picture", format!("{width},{height}"));
            q("waiting", "stage", "300,56");
            return;
        };
        let o = overlay(&self.cfg);
        let size = int(&o["size"]).clamp(80, 1440) as u32;
        let (src, ms) = &a.frames[a.index];
        let build = || {
            (
                render(src, o, size),
                (size > 320).then(|| render(src, o, 320)),
            )
        };
        // Bound extra memory when an animation contains many large frames.
        let cost = (size as usize).pow(2) * 4 + if size > 320 { 320 * 320 * 4 } else { 0 };
        let fresh;
        let (picture, preview) = if a.frames.len() > 1 && a.index < 32 * 1024 * 1024 / cost {
            self.frame_cache.entry(a.index).or_insert_with(build)
        } else {
            fresh = build();

            &fresh
        };
        let hud = hud_image(picture, (a.frames.len() > 1).then_some((src, o)));
        self.hud_size = (hud.width() as i32, hud.height() as i32);
        draw("picture", &hud);
        draw("stage", preview.as_ref().unwrap_or(picture));
        let perf = yes(&self.cfg["detection"]["performance_mode"]);
        if a.frames.len() > 1 && (!perf || a.gif) {
            self.next_frame = Some(
                Instant::now()
                    + Duration::from_millis(
                        ((*ms as f64 / num(&o["animation_speed"]).clamp(0.1, 5.)) as u64).max(20),
                    ),
            );
        }
    }
    fn layout(&self) {
        let o = overlay(&self.cfg);
        let s = self.screen();
        let (r, c) = corner(text(&o["corner"]));
        let pos = match (r, c) {
            (0, 0) => "Top left",
            (0, 3) => "Top right",
            (3, 0) => "Bottom left",
            (3, 3) => "Bottom right",
            (0, 1) => "Top · left center",
            (0, 2) => "Top · right center",
            (3, 1) => "Bottom · left center",
            (3, 2) => "Bottom · right center",
            (1, 0) => "Left · upper",
            (2, 0) => "Left · lower",
            (1, 3) => "Right · upper",
            _ => "Right · lower",
        };
        set("position_name", pos);

        let streak = yes(&self.cfg["escape_streak"]["enabled"]);
        if streak {
            let n = int(&self.cfg["escape_streak"]["streak"]).max(0);
            set(
                "hud_streak",
                if self.hud_size.0 >= 160 {
                    format!("ESCAPE STREAK  {n}")
                } else if self.hud_size.0 >= 92 {
                    format!("STREAK  {n}")
                } else {
                    n.to_string()
                },
            );
        }
        let w = self.hud_size.0 + 4;
        let h = self.hud_size.1 + 4 + 26 * streak as i32 + 46 * self.readout.is_some() as i32;
        let coord = |origin: i32, screen: i32, size: i32, margin: i32, i: i32| {
            let m = margin.clamp(0, (screen - size).max(0) / 2);
            origin + m + ((screen - size - 2 * m).max(0) * i + 1) / 3
        };
        let x = coord(s.x, s.w, w, int(&o["margin_x"]), c);
        let y = coord(s.y, s.h, h, int(&o["margin_y"]), r);
        q("rect", "hud", format!("{x},{y},{w},{h}"));
        q("opacity", "hud", num(&o["opacity"]).clamp(0.05, 1.));
        let visible = yes(&o["enabled"]);
        set(
            "status",
            if visible {
                "Overlay enabled"
            } else {
                "Overlay disabled"
            },
        );
        show("hud", visible && !self.smoke);
    }
    fn scan_box(&mut self) {
        let [x, y, w, h] = self.region(false);
        let s = self.screen();
        let cv = |v: i32| (v as f64 / s.scale).round() as i32;
        q(
            "rect",
            "boxwindow",
            format!(
                "{},{},{},{}",
                s.x + cv(x - s.x),
                s.y + cv(y - s.y),
                cv(w),
                cv(h)
            ),
        );
        show("boxwindow", !self.smoke);
        self.box_until = Some(Instant::now() + Duration::from_secs(8));
    }
    fn spawn(&self, id: &str, work: impl FnOnce() -> Result<Value> + Send + 'static) {
        let tx = self.tx.clone();
        let id = id.to_owned();
        std::thread::spawn(move || {
            let result = std::panic::catch_unwind(std::panic::AssertUnwindSafe(work))
                .unwrap_or_else(|_| Err(anyhow::anyhow!("Worker failed")));
            let _ = tx.send((id, result));
        });
    }
    fn ocr(&mut self, id: &str) {
        if self.ocr_busy {
            if id != "automatic" {
                self.pending_ocr = Some(id.into());
            }
            return;
        }
        self.ocr_busy = true;
        let region = self.region(false);
        let d = self.cfg["detection"].clone();
        let lib = self.lib.clone();
        let epoch = self.epoch;
        if id != "automatic" {
            set("result", "Reading map name…");
        }
        if self
            .worker
            .send(engine::Task {
                action: id.into(),
                epoch,
                region,
                detection: d,
                library: lib,
            })
            .is_err()
        {
            self.ocr_busy = false;
            log("OCR worker unavailable");
        }
    }
    fn sync(&mut self, id: &str) {
        if self.sync_busy {
            if id == "push" {
                self.queued_push = true
            }
            return;
        }
        let mut s = self.cfg["escape_streak"].clone();
        if id == "join" {
            s["sync_lobby_code"] = json!(get("code").trim().to_uppercase());
        }
        self.sync_busy = true;
        if id != "poll" {
            for key in ["create", "join", "push", "leave"] {
                q("enabled", key, 0);
            }
        }
        if id != "poll" {
            set("syncstatus", "Connecting…");
        }
        let action = id.to_owned();
        self.spawn(id, move || services::lobby(&action, &s));
    }
    fn hens(&mut self, force: bool) {
        if self.hens_busy {
            return;
        }
        self.hens_busy = true;
        q("enabled", "hens", 0);
        set("hens", "Checking maps…");
        let dir = self.dir.clone();
        self.spawn("hens", move || services::hens(&dir, force));
    }

    fn finish(&mut self, id: &str, res: Result<Value>) -> Result<()> {
        let sync = matches!(id, "create" | "join" | "push" | "poll" | "leave");
        let ocr = matches!(id, "automatic" | "force_update_map" | "test");
        if sync {
            for key in ["create", "join", "push", "leave"] {
                q("enabled", key, 1);
            }
            self.sync_busy = false;
            if self.discard_sync {
                self.discard_sync = false;
                return Ok(());
            }
            q("reschedule", "sync_tick", 2500);
        }
        if ocr {
            self.ocr_busy = false;
            if id == "automatic" && q("scheduled", "auto_tick", "") == "0" {
                return Ok(());
            }
            q("reschedule", "auto_tick", self.interval().as_millis());
        }
        if id == "hens" {
            self.hens_busy = false;
            q("enabled", "hens", 1);
            set("hens", "Update Hens Maps");
        }
        if matches!(id, "updates" | "stage") {
            q("enabled", "updates", 1);
        }
        let v = match res {
            Ok(v) => v,
            Err(e) => {
                let msg = format!("{e:#}");
                if sync {
                    self.queued_push = false;
                    set("syncstatus", &msg)
                } else if ocr {
                    set("result", &msg);
                    if id == "automatic" {
                        q("reschedule", "auto_tick", 30000);
                    }
                } else if matches!(id, "updates" | "stage") {
                    set("version", "Check failed");
                    q("info", "Update check", &msg);
                } else if id == "hens" {
                    set("version", "Map update failed · see Logs");
                }
                log(msg);
                return Ok(());
            }
        };
        if id == "poll" && !self.online {
            return Ok(());
        }
        if ocr {
            if v["epoch"] != self.epoch || id == "automatic" && !scan::focused(&self.cfg["game"]) {
                return Ok(());
            }
            let n = text(&v["name"]);
            let pct = (num(&v["score"]) * 100.).round();
            set(
                "result",
                format!(
                    "{}\nConfidence: {pct}% · {}\nRaw text: {}",
                    if n.is_empty() {
                        "No confident match"
                    } else {
                        n
                    },
                    text(&v["source"]),
                    text(&v["raw"])
                ),
            );
            if id == "test" {
                self.scan_box();
            }
            if !n.is_empty() && (id != "automatic" || !same_map(n, &self.selected)) {
                self.select(n, false)?;
                if id != "automatic" {
                    set(
                        "readout",
                        format!(
                            "Map Detected: {n} [{}]\nAccuracy: {pct}%",
                            text(&self.cfg["hotkeys"]["force_update_map"]).to_uppercase()
                        ),
                    );
                    self.readout = Some(Instant::now() + Duration::from_secs(2));
                    show("readout", true);
                    self.layout();
                }
            }
        } else if sync {
            let s = &mut self.cfg["escape_streak"];
            let before = s.clone();
            if id == "leave" {
                self.online = false;
                s["sync_enabled"] = json!(false);
                s["sync_lobby_code"] = json!("");
                s["lobby_code"] = json!("");
                set("syncstatus", "Left lobby.");
            } else {
                if id == "join" || id == "create" {
                    ensure!(!text(&v["code"]).is_empty(), "Lobby response missing code");
                    self.online = true;
                    s["sync_enabled"] = json!(true);
                    s["sync_lobby_code"] = v["code"].clone();
                    s["lobby_code"] = v["code"].clone();
                }
                let state = &v["state"];
                if id == "push" || self.queued_push {
                    if state["sync_revision"].is_number() {
                        s["sync_revision"] = state["sync_revision"].clone();
                    }
                } else if id != "poll" || int(&state["sync_revision"]) >= int(&s["sync_revision"]) {
                    for k in ["enabled", "streak", "sync_revision", "players"] {
                        if !state[k].is_null() {
                            s[k] = state[k].clone();
                        }
                    }
                }
                set(
                    "syncstatus",
                    format!("Connected to {}.", text(&s["sync_lobby_code"])),
                );
            }
            for i in 0..4 {
                let m = &v["members"][i];
                let who = if m["tag"] == s["sync_player_tag"] {
                    "You".to_owned()
                } else {
                    format!("Player {}", i + 1)
                };
                set(
                    &format!("member{i}"),
                    if m.is_object() {
                        format!(
                            "{who} · {}{}",
                            text(&m["tag"]),
                            if yes(&m["host"]) { " - Host" } else { "" }
                        )
                    } else {
                        "(Empty Slot)".into()
                    },
                );
            }
            if id != "poll" {
                set("code", text(&s["sync_lobby_code"]));
            }
            if *s != before {
                self.dirty = true;
                self.streak();
                self.layout();
            }
            if matches!(id, "create" | "join" | "leave") {
                self.schedule_sync();
            }
            if self.queued_push {
                self.queued_push = false;
                if id != "leave" {
                    self.sync("push");
                }
            }
        } else if id == "hens" {
            log(text(&v));
            self.reload()?;
        } else if id == "updates" {
            if update::offer(&v)? {
                set("version", "Preparing update…");
                q("enabled", "updates", 0);
                self.spawn("stage", move || update::stage(&v));
            }
        } else if id == "stage" {
            set("version", "Installing and restarting…");
            self.restart = true;
        } else {
            log(text(&v));
        }
        Ok(())
    }
    fn schedule_scan(&self) {
        let delay = if yes(&self.cfg["detection"]["enabled"]) {
            self.interval().as_millis()
        } else {
            0
        };
        q("schedule", "auto_tick", delay);
    }
    fn schedule_sync(&self) {
        let s = &self.cfg["escape_streak"];
        let active =
            self.online && yes(&s["sync_enabled"]) && !text(&s["sync_lobby_code"]).is_empty();
        q("schedule", "sync_tick", if active { 2500 } else { 0 });
    }
    fn interval(&self) -> Duration {
        let d = &self.cfg["detection"];
        Duration::from_millis(int(&d["scan_interval_ms"]).clamp(
            if yes(&d["performance_mode"]) {
                350
            } else {
                100
            },
            60000,
        ) as u64)
    }
    fn action(&mut self, id: &str, v: &str) -> Result<()> {
        match id {
            "auto_tick" => {
                if !self.ocr_busy && scan::focused(&self.cfg["game"]) {
                    self.ocr("automatic");
                }
                return Ok(());
            }
            "sync_tick" => {
                if !self.sync_busy {
                    self.sync("poll");
                }
                return Ok(());
            }
            _ => {}
        }
        if let Some(i) = NAV.iter().position(|&k| k == id) {
            nav(i);
            return Ok(());
        }
        if matches!(
            id,
            "monitor_index"
                | "profile"
                | "confidence_threshold"
                | "auto"
                | "auto_ocr_region"
                | "r0"
                | "r1"
                | "r2"
                | "r3"
                | "calculate"
                | "browse"
                | "find"
                | "tesseract_cmd"
                | "fallback_template_matching"
        ) {
            self.epoch += 1;
        }
        let i = v.parse::<i32>().unwrap_or_default();
        let flag = i != 0;
        let p = profile(&self.cfg);
        if let Some(&(k, _title, _, _, scale)) = SLIDERS.iter().find(|s| s.0 == id) {
            let n = i as f64 / scale as f64;
            readout(k, n);
            if k == "confidence_threshold" {
                self.cfg["detection"][k] = json!(n);
            } else {
                self.cfg["profiles"][p]["overlay"][k] =
                    if scale == 1 { json!(i) } else { json!(n) };
                if k != "opacity" {
                    self.frame()
                }
                self.layout();
            }
            self.dirty = true;
            return Ok(());
        }
        match id {
            "library" | "hide" | "force_select" => {
                self.sidebar = id == "force_select" || !self.sidebar;
                show("scroll", !self.sidebar);
                show("sidebar", self.sidebar);
                set(
                    "library",
                    if self.sidebar {
                        "  Display settings"
                    } else {
                        "  Map library"
                    },
                );
                self.cfg["map_library_visible"] = json!(self.sidebar);
                if id == "force_select" {
                    q("front", "root", "");
                    nav(0);
                }
            }
            "more" => {
                self.advanced = !self.advanced;
                show("advanced", self.advanced);
                if self.advanced {
                    q("bottom", "scroll", "");
                }
                set(
                    "more",
                    if self.advanced {
                        "  Hide advanced settings"
                    } else {
                        "  Advanced settings"
                    },
                );
            }
            "filter" => {
                q("filter", "maps", v);
            }
            "scan" => self.ocr("force_update_map"),
            "reset_view" => {
                let o = &mut self.cfg["profiles"][p]["overlay"];
                let def = defaults();
                for k in [
                    "opacity",
                    "size",
                    "zoom",
                    "corner_radius",
                    "animation_speed",
                    "corner",
                    "rotate_with_minimap",
                ] {
                    o[k] = overlay(&def)[k].clone();
                }
                self.controls();
                self.frame();
                self.layout();
            }
            "maps" => self.select(v, false)?,
            "cycle_variant" => {
                if !self.selected.is_empty() {
                    self.select(&self.selected.clone(), true)?;
                }
            }
            "reload_maps" => self.reload()?,
            "add" => {
                let files = q(
                    "files",
                    "Add map images",
                    "Maps (*.gif *.png *.webp *.jpg *.jpeg)",
                );
                let mut added = vec![];
                let mut errors = vec![];
                for path in files.lines() {
                    let src = Path::new(path);
                    match import_map(src, &self.dir) {
                        Ok(f) => added.push(f),
                        Err(e) => errors.push(format!("{} — {e}", src.display())),
                    }
                }
                if let Some(dst) = added.last() {
                    self.reload()?;
                    let found = self
                        .lib
                        .iter()
                        .find(|(_, a)| a.iter().any(|x| &x.path == dst))
                        .map(|(k, _)| k.clone());
                    if let Some(n) = found {
                        self.select(&n, false)?;
                    }
                    log(format!("Added {} maps", added.len()));
                }
                if !errors.is_empty() {
                    q("info", "Skipped map files", errors.join("\n"));
                }
            }
            "activate" => {
                services::license(true)?;
            }
            "folder" => {
                q("open", "", self.dir.canonicalize()?.display());
            }
            "site" => {
                q("open", "", services::SITE);
            }
            "hens" => self.hens(false),
            "updates" => {
                set("version", "Checking…");
                q("enabled", "updates", 0);
                self.spawn("updates", services::updates);
            }
            "enabled" | "test_overlay" | "toggle_overlay" | "show_test" => {
                let o = &mut self.cfg["profiles"][p]["overlay"];
                let enabled = match id {
                    "show_test" => true,
                    "test_overlay" => !yes(&o["enabled"]),
                    "toggle_overlay" => !yes(&o["enabled"]),
                    _ => flag,
                };
                o["enabled"] = json!(enabled);
                set("enabled", enabled as i32);
                self.layout();
            }
            "monitor_index" | "rotate_with_minimap" | "corner" => {
                self.cfg["profiles"][p]["overlay"][id] = match id {
                    "monitor_index" => json!(i),
                    "corner" => json!(v),
                    _ => json!(flag),
                };
                self.coords();
                self.layout();
            }
            "import_settings" => {
                let src = PathBuf::from(q(
                    "file",
                    "Import companion settings",
                    "Companion settings (settings.json *.json)",
                ));
                if !src.is_file() {
                    return Ok(());
                }
                let raw: Value = serde_json::from_slice(&fs::read(&src)?)?;
                ensure!(
                    raw["profiles"].is_array() && raw["detection"].is_object(),
                    "Select a Companion settings.json file"
                );
                let mut next = config(&src)?;
                windows::Bindings::parse(&next["hotkeys"])?;
                if q(
                    "confirm",
                    "Import settings",
                    "Replace this build’s display profiles, detection settings and hotkeys? The current settings will be backed up. Your local maps, streak and server settings will stay in place.",
                ) != "1"
                {
                    return Ok(());
                }
                for k in [
                    "maps_dir",
                    "escape_streak",
                    "updates",
                    "map_library_visible",
                ] {
                    next[k] = self.cfg[k].clone();
                }
                next["detection"]["tesseract_cmd"] = self.cfg["detection"]["tesseract_cmd"].clone();
                save(Path::new("config/before-import.json"), &self.cfg)?;
                self.cfg = next;
                self.schedule_scan();
                self.epoch += 1;
                for key in KEYS {
                    set(&format!("key_{key}"), text(&self.cfg["hotkeys"][key]));
                }
                self.apply_keys()?;
                self.controls();
                let name = text(&self.cfg["last_selected_map"]).to_owned();
                if self.lib.contains_key(&name) {
                    self.select(&name, false)?;
                } else {
                    self.cfg["last_selected_map"] = json!(self.selected);
                    self.frame();
                    self.layout();
                }
                log("Imported settings. Previous configuration saved to config/before-import.json");
            }
            "new" | "profile" => {
                if id == "new" {
                    let name = q("input", "New Overlay Profile", "Profile name");
                    let name = name.trim();
                    if name.is_empty() {
                        return Ok(());
                    }
                    let mut copy = self.cfg["profiles"][p].clone();
                    copy["name"] = json!(name);
                    let profiles = self.cfg["profiles"].as_array_mut().unwrap();
                    ensure!(
                        !profiles.iter().any(|p| p["name"] == name),
                        "Profile already exists"
                    );
                    profiles.push(copy);
                    self.cfg["active_profile"] = json!(name);
                } else {
                    self.cfg["active_profile"] = self.cfg["profiles"][i as usize]["name"].clone();
                }
                self.controls();
                self.frame();
                self.layout();
            }
            "show_streak" | "sync_enabled" | "plus" | "minus" | "reset" | "streak" => {
                let s = &mut self.cfg["escape_streak"];
                let n = int(&s["streak"]).clamp(0, 999);
                match id {
                    "show_streak" => s["enabled"] = json!(flag),
                    "sync_enabled" => {
                        s["sync_enabled"] = json!(flag);
                        self.online = flag;
                        if !flag {
                            self.queued_push = false;
                            self.discard_sync = self.sync_busy;
                        }
                        set(
                            "syncstatus",
                            if !flag {
                                "Online sync disabled."
                            } else if text(&s["sync_lobby_code"]).is_empty() {
                                "Create a lobby or enter a code and join."
                            } else {
                                "Connecting…"
                            },
                        );
                    }
                    _ => {
                        s["streak"] = json!(
                            match id {
                                "plus" => n + 1,
                                "minus" => n - 1,
                                "reset" => 0,
                                _ => i,
                            }
                            .clamp(0, 999)
                        )
                    }
                }
                if id == "sync_enabled" {
                    self.schedule_sync();
                }
                let push = id != "sync_enabled" && q("scheduled", "sync_tick", "") == "1";
                self.streak();
                self.layout();
                if push {
                    self.sync("push");
                }
            }
            "create" | "join" | "push" | "leave" => {
                if self.sync_busy {
                    set(
                        "syncstatus",
                        "A lobby request is still running. Please retry when it finishes.",
                    );
                    return Ok(());
                }
                self.sync(id);
            }
            "copy" => {
                q("clip", "", get("code"));
            }
            "copy_key" => {
                q("clip", "", get("license_key"));
            }
            "performance_mode" | "fallback_template_matching" | "auto" | "auto_ocr_region" => {
                let key = if id == "auto" { "enabled" } else { id };
                self.cfg["detection"][key] = json!(flag);
                if id == "auto" {
                    self.schedule_scan();
                }
                self.coords();
                if id == "performance_mode" {
                    q("reschedule", "auto_tick", self.interval().as_millis());
                    q("forest_rate", "stage", flag as i32);
                    self.frame()
                }
            }
            "r0" | "r1" | "r2" | "r3" => {
                if !yes(&self.cfg["detection"]["auto_ocr_region"]) {
                    let idx = id[1..].parse::<usize>()?;
                    self.cfg["detection"]["ocr_region"][idx] = json!(
                        v.trim()
                            .parse::<i32>()
                            .context("OCR coordinates must be integers")?
                    );
                }
            }
            "calculate" => {
                self.cfg["detection"]["ocr_region"] = json!(self.region(true));
                self.coords();
            }
            "box" => self.scan_box(),
            "find" => self.find(true),
            "browse" => {
                let path = q("file", "Select tesseract.exe", "Tesseract (tesseract.exe)");
                if !path.is_empty() {
                    set("tesseract_cmd", &path);
                    self.cfg["detection"]["tesseract_cmd"] = json!(path);
                }
            }
            "tesseract_cmd" => self.cfg["detection"][id] = json!(v.trim()),
            "test" | "force_update_map" => self.ocr(id),
            "apply" => self.apply_keys()?,
            "legacy" => {
                set("key_cycle_variant", "f9");
                set("key_force_update_map", "f10");
                self.apply_keys()?;
            }
            "watch" => {
                if let Err(e) = windows::watch(flag) {
                    set("watch", windows::registered() as i32);
                    return Err(e);
                }
            }
            _ => return Ok(()),
        }
        self.dirty = true;
        Ok(())
    }
    fn run(&mut self, minimized: bool, close: bool) -> Result<()> {
        self.schedule_scan();
        self.schedule_sync();
        let mut running = windows::game();
        game_status(running);
        if minimized {
            q("min", "root", "");
        } else {
            show("root", true);
        }
        let mut check = Instant::now() + Duration::from_secs(2);
        let grace = Instant::now() + Duration::from_secs(5);
        let mut save_after = Instant::now();
        if self.online && yes(&self.cfg["updates"]["auto_update_hens_maps"]) {
            self.hens(false)
        }
        if self.online
            && !yes(&self.cfg["detection"]["performance_mode"])
            && yes(&self.cfg["updates"]["check_for_map_updates"])
        {
            let url = text(&self.cfg["updates"]["update_manifest_url"]).to_string();
            let lib = self.lib.clone();
            self.spawn("manifest", move || services::manifest(&url, &lib));
        }
        loop {
            let now = Instant::now();
            if now >= check {
                let active = windows::game();
                if active != running {
                    running = active;
                    game_status(running);
                }
                if close && !active && now >= grace {
                    break;
                }
                check = now + Duration::from_secs(2)
            }
            if self.next_frame.is_some_and(|t| now >= t)
                && !yes(&overlay(&self.cfg)["enabled"])
                && q("viewable", "stage", "") == "0"
            {
                self.next_frame = Some(now + Duration::from_millis(250));
            }
            if self.next_frame.is_some_and(|t| now >= t) {
                if let Some(a) = &mut self.anim {
                    a.index = (a.index + 1) % a.frames.len();
                }
                self.paint_frame();
            }
            if self.box_until.is_some_and(|t| now >= t) {
                show("boxwindow", false);
                self.box_until = None;
            }
            if self.readout.is_some_and(|t| now >= t) {
                show("readout", false);
                self.readout = None;
                self.layout();
            }
            while let Ok((id, res)) = self.rx.try_recv() {
                if let Err(e) = self.finish(&id, res) {
                    log(e.to_string());
                }
            }
            if self.restart {
                break;
            }
            if !self.ocr_busy {
                if let Some(id) = self.pending_ocr.take() {
                    self.ocr(&id);
                }
            }
            if self.dirty && now >= save_after {
                if let Err(e) = save(Path::new(SETTINGS), &self.cfg) {
                    log(e.to_string())
                } else {
                    self.dirty = false;
                }
                save_after = now + Duration::from_millis(400);
            }
            if let Some(id) = self.bindings.poll(&self.cfg["game"])
                && !(id == "cycle_variant"
                    && self.bindings.variant_key().0 != 0
                    && q("active", "", "") == "1")
                && q("editing", "", "") != "1"
            {
                if let Err(e) = self.action(id, "") {
                    log(e.to_string())
                }
            }
            let wait = self.next_frame.map_or(25, |t| {
                t.saturating_duration_since(Instant::now())
                    .as_millis()
                    .clamp(1, 25)
            });
            let event = q("next", "", wait);
            if let Some((id, value)) = event.split_once('=') {
                if id == "quit" {
                    break;
                }
                if let Err(e) = self.action(id, value) {
                    log(format!("{e:#}"));
                    q("info", "DBD Companion Overlay", format!("{e:#}"));
                }
            }
        }
        save(Path::new(SETTINGS), &self.cfg)
    }
}
fn launch() -> Result<()> {
    let exe = std::env::current_exe()?;
    std::env::set_current_dir(exe.parent().unwrap())?;
    let has = |flag: &str| std::env::args().any(|s| s == flag);
    let root = if cfg!(feature = "migration") {
        let runtime = exe.ancestors().nth(2).context("Missing runtime")?;
        ensure!(
            runtime.ends_with(".runtime"),
            "Launch DBDCompanionOverlay.exe"
        );
        runtime.parent().unwrap()
    } else {
        exe.parent().unwrap()
    };
    if has("--verify-migration") {
        std::env::set_current_dir(root)?;
        let cfg = config(Path::new(SETTINGS))?;
        let raw: Value = serde_json::from_slice(&fs::read(SETTINGS)?)?;
        fn kept(a: &Value, b: &Value) -> bool {
            match a {
                Value::Object(m) => m.iter().all(|(k, v)| kept(v, &b[k])),
                Value::Array(arr) => arr.iter().enumerate().all(|(i, v)| kept(v, &b[i])),
                _ => a == b,
            }
        }
        ensure!(kept(&raw, &cfg), "Settings round trip differs");
        return services::verify_saved();
    }
    if has("--watch-dbd") {
        std::env::set_current_dir(root)?;
        return windows::watcher();
    }
    let smoke = has("--smoke");
    let connected = !smoke;
    let checking = has("--check-runtime");
    let Some(_lock) = windows::lock(if checking {
        "UpdateProbe"
    } else if smoke {
        "Smoke"
    } else {
        "GUI"
    }) else {
        ensure!(!checking, "Another update is being checked");
        return Ok(());
    };
    use base64::Engine as _;
    let icon = base64::engine::general_purpose::STANDARD
        .encode(include_bytes!("../../../assets/app_icon.png"));
    ensure!(
        q("init", "", icon).is_empty(),
        "Application icon could not be loaded"
    );
    build();
    std::env::set_current_dir(root)?;
    fs::create_dir_all("config")?;
    if has("--check-runtime") {
        let expected = std::env::args().nth(2).unwrap_or_default();
        ensure!(expected == update::VERSION, "Unexpected runtime version");
        config(Path::new(SETTINGS))?;
        q("end", "", "");
        return Ok(());
    }
    if !smoke && !services::license(connected)? {
        q("end", "", "");
        return Ok(());
    }
    let mut cfg = config(Path::new(SETTINGS))?;
    if smoke {
        for k in ["sync_lobby_code", "lobby_code"] {
            cfg["escape_streak"][k] = json!("");
        }
    }
    let mut app = App::init(cfg, smoke, connected)?;
    if cfg!(feature = "migration") && !smoke {
        if let Err(e) = cleanup::offer() {
            q("info", "Python cleanup", e.to_string());
        }
    }
    if smoke {
        fs::create_dir_all("checks")?;
        set("Access", "Local development");
        set("Expiration", "Unavailable");
        set("Remaining", "Offline");
        set("Devices", "Unavailable");
        game_status(windows::game());
        q("hidden_test", "root", "");
        show("root", true);
        app.finish("hens", Ok(json!("Startup sync test")))?;
        ensure!(
            app.selected.is_empty() && app.anim.is_none(),
            "Restored map on startup"
        );
        q("pump", "", "");
        q("hidden_test", "hud", "");
        show("hud", true);
        for widget in ["stage", "picture"] {
            ensure!(
                q("grab", widget, format!("checks/waiting-{widget}.png")) == "1",
                "Waiting image unavailable"
            );
        }
        ensure!(
            q("grab", "hud", "checks/waiting-hud.png") == "1",
            "Waiting overlay missing"
        );
        let mut unique = [
            std::collections::HashSet::new(),
            std::collections::HashSet::new(),
        ];
        for frame in 1..=24 {
            std::thread::sleep(Duration::from_millis(36));
            q("pump", "", "");
            for (i, widget) in ["picture", "stage"].iter().copied().enumerate() {
                let file = format!("checks/fire-{widget}-{frame}.png");
                ensure!(q("grab", widget, &file) == "1", "Missing fire frame");
                unique[i].insert(fs::read(file)?);
            }
        }
        ensure!(
            unique.iter().all(|frames| frames.len() >= 15),
            "Under 15 distinct frames"
        );
        show("hud", false);
        for (i, n) in NAV.iter().enumerate() {
            q("click", n, "");
            let event = q("next", "", 5);
            let (id, v) = event.split_once('=').context("No click signal")?;
            ensure!(id == NAV[i], "Navigation signal mismatch");
            app.action(id, v)?;
            q("pump", "", "");
            q("pump", "", "");
            ensure!(
                q("grab", "root", format!("checks/{n}.png")) == "1",
                "Could not snapshot {n}"
            );
        }
        let ormond = [
            "Mount Ormond Resort",
            "Mount Ormond Resort II",
            "Mount Ormond Resort III",
        ];
        if ormond.iter().all(|n| app.lib.contains_key(*n))
            && variants(&app.lib, ormond[0]).len() == 3
        {
            set("key_cycle_variant", "c");
            app.apply_keys()?;
            app.action("maps", ormond[0])?;
            for i in 0..=3 {
                if i > 0 {
                    ensure!(
                        q("test_variant_key", "", "") == ormond[i - 1],
                        "Qt searched the map list instead of cycling"
                    );
                    let event = q("next", "", 10);
                    let (id, value) = event.split_once('=').context("No shortcut event")?;
                    ensure!(id == "cycle_variant", "Wrong shortcut event {event}");
                    app.action(id, value)?;
                }
                ensure!(
                    app.selected == ormond[i % 3] && q("selected_map", "", "") == app.selected,
                    "Ormond selection mismatch"
                );
                q("pump", "", "");
                for widget in ["picture", "stage"] {
                    ensure!(
                        q("grab", widget, format!("checks/ormond-{widget}-{i}.png")) == "1",
                        "Capture failed"
                    );
                }
            }
        }
        if app.lib.contains_key("Coal Tower")
            && app.lib.contains_key("Coal Tower II")
            && variants(&app.lib, "Coal Tower").len() == 2
        {
            app.action("maps", "Coal Tower")?;
            for expected in ["Coal Tower II", "Coal Tower"] {
                app.action("cycle_variant", "")?;
                ensure!(
                    app.selected == expected && app.cfg["last_selected_map"] == expected,
                    "Variant switch failed"
                );
            }
            fs::write(
                "checks/variants.txt",
                "Coal Tower -> Coal Tower II -> Coal Tower",
            )?;
        }
        nav(0);
        for (active, path) in [(true, "checks/running.png"), (false, "checks/stopped.png")] {
            game_status(active);
            q("pump", "", "");
            ensure!(q("grab", "root", path) == "1", "Game badge render failed");
        }
        game_status(windows::game());
        app.action("library", "")?;
        q("pump", "", "");
        q("grab", "root", "checks/library.png");
        app.action("hide", "")?;
        app.action("more", "")?;
        app.action("plus", "")?;
        app.action("minus", "")?;
        app.action("toggle_overlay", "")?;
        app.action("test_overlay", "")?;
        app.action("size", "320")?;
        app.action("corner", "grid_3_3")?;
        // The smoke session uses only in-memory state and never starts a network job.
        app.action("show_test", "")?;
        q("hidden_test", "hud", "");
        let mut heights = vec![];
        for (state, file) in [
            ("0", "checks/hud-off.png"),
            ("1", "checks/hud.png"),
            ("0", "checks/hud-off-again.png"),
        ] {
            app.action("show_streak", state)?;
            show("hud", true);
            q("pump", "", "");
            ensure!(q("grab", "hud", file) == "1", "HUD preview not available");
            heights.push(image::image_dimensions(file)?);
            show("hud", false);
        }
        ensure!(
            heights[0] == heights[2] && heights[0].0 == heights[1].0 && heights[1].1 > heights[0].1,
            "HUD failed to resize on toggle"
        );
        for widget in ["stage", "picture"] {
            ensure!(q("fire_visible", widget, "") == "0", "Fire left on map");
        }
        let prior = app.selected.clone();
        app.finish(
            "force_update_map",
            Ok(json!({"epoch":app.epoch,"name":"","score":0.1,"raw":"ambiguous","source":"test"})),
        )?;
        ensure!(
            app.selected == prior,
            "Low-confidence OCR changed the selected map"
        );
        let old = app.epoch;
        app.action("maps", "Blood Lodge")?;
        app.finish(
            "force_update_map",
            Ok(json!({"epoch":old,"name":"Toba Landing","score":1,"source":"test"})),
        )?;
        ensure!(
            app.selected == "Blood Lodge",
            "Outdated scan overrode manual selection"
        );
        app.action("auto", "1")?;
        ensure!(
            q("scheduled", "auto_tick", "") == "1",
            "Automatic timer did not start"
        );
        q("reschedule", "auto_tick", 10);
        ensure!(q("next", "", 300) == "auto_tick=", "Missing OCR tick");
        std::thread::sleep(Duration::from_millis(25));
        q("pump", "", "");
        app.action("auto", "0")?;
        app.finish("automatic", Err(anyhow::anyhow!("late scan")))?;
        ensure!(
            q("scheduled", "auto_tick", "") == "0" && q("next", "", 40).is_empty(),
            "Disabled OCR still scheduled"
        );
        app.action("sync_enabled", "1")?;
        ensure!(
            q("scheduled", "sync_tick", "") == "0",
            "Polling without a lobby"
        );
        app.finish("join",Ok(json!({"code":"DEMO","members":[{"tag":"Fixture","host":true}],"state":{"streak":7,"sync_revision":5,"enabled":true}})))?;
        app.finish("poll", Ok(json!({"state":{"streak":2,"sync_revision":4}})))?;
        ensure!(
            app.cfg["escape_streak"]["streak"] == 7,
            "Stale lobby reply applied"
        );
        ensure!(
            q("scheduled", "sync_tick", "") == "1",
            "Missing lobby timer"
        );
        q("reschedule", "sync_tick", 10);
        ensure!(q("next", "", 300) == "sync_tick=", "Missing lobby tick");
        app.sync_busy = true;
        app.queued_push = true;
        app.action("sync_enabled", "0")?;
        app.finish("poll", Ok(json!({"state":{"streak":99,"sync_revision":6}})))?;
        ensure!(
            q("scheduled", "sync_tick", "") == "0"
                && !app.queued_push
                && app.cfg["escape_streak"]["streak"] == 7,
            "Disabled sync restarted"
        );
        app.action("sync_enabled", "1")?;
        ensure!(
            q("scheduled", "sync_tick", "") == "1",
            "Lobby timer did not restart"
        );
        app.finish("leave", Ok(json!({})))?;
        ensure!(
            app.cfg["escape_streak"]["sync_enabled"] == false,
            "Lobby still connected"
        );
        ensure!(
            q("scheduled", "sync_tick", "") == "0",
            "Lobby timer survived leave"
        );
        let count = app.lib.values().flatten().count();
        let mut animated = 0;
        for assets in app.lib.values() {
            for a in assets {
                let anim = Animation::load(&a.path)?;
                if anim.frames.len() > 1 {
                    animated += 1;
                }
            }
        }
        if let Some((name, _)) = app.lib.iter().find(|(_, variants)| {
            variants
                .iter()
                .any(|a| a.path.extension().is_some_and(|s| s == "gif"))
        }) {
            let name = name.clone();
            app.select(&name, false)?;
            if app
                .anim
                .as_ref()
                .is_some_and(|a| a.frames.len() > 1 && a.gif)
            {
                app.anim.as_mut().unwrap().index = 1;
                app.paint_frame();
                ensure!(app.next_frame.is_some(), "Animation stopped");
            }
        }
        let native = engine::Engine::load(text(&app.cfg["detection"]["tesseract_cmd"]))?;
        let fixture =
            image::load_from_memory(include_bytes!("../../../tests/sample.png"))?.to_luma8();
        let direct = native.recognize(&fixture)?;
        ensure!(
            scan::identify(&app.lib, &direct, 0.72).0 == "Blood Lodge",
            "Native recognition failed"
        );
        let sample = scan::ocr(
            include_bytes!("../../../tests/sample.png"),
            text(&app.cfg["detection"]["tesseract_cmd"]),
        )
        .map_err(anyhow::Error::msg)?;
        let (matched, _) = scan::identify(&app.lib, &sample, 0.72);
        ensure!(matched == "Blood Lodge", "OCR smoke failed");
        fs::write(
            "checks/status.txt",
            format!("OK: {count} images, {animated} animations, 6 pages, OCR {matched}"),
        )?;
    } else {
        app.run(
            has("--minimized") && !has("--show"),
            has("--close-when-dbd-exits") || has("--minimized") && !has("--show"),
        )?;
    }
    q("end", "", "");
    if app.restart {
        drop(app);
        std::process::exit(73);
    }
    Ok(())
}
fn main() {
    std::panic::set_hook(Box::new(|p| {
        let _ = fs::write("startup_error.log", p.to_string());
    }));
    if let Err(e) = launch() {
        let _ = fs::write("startup_error.log", format!("{e:#}"));
        if !std::env::args()
            .any(|s| s == "--smoke" || s == "--verify-migration" || s == "--check-runtime")
        {
            unsafe {
                use windows_sys::Win32::UI::WindowsAndMessaging::*;
                let msg: Vec<_> = format!("{e:#}").encode_utf16().chain([0]).collect();
                MessageBoxW(
                    std::ptr::null_mut(),
                    msg.as_ptr(),
                    std::ptr::null(),
                    MB_ICONERROR,
                );
            }
        }
        std::process::exit(1);
    }
}
