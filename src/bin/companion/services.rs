use super::*;
use base64::{
    Engine,
    engine::general_purpose::{STANDARD, URL_SAFE_NO_PAD},
};
use hmac::{Hmac, Mac};
use sha2::{Digest, Sha256};
use std::{
    os::windows::process::CommandExt,
    process::{Command, Stdio},
};
use windows_sys::Win32::{Foundation::LocalFree, Security::Cryptography::*};
pub const SITE: &str = "https://hens333.com/callouts";
pub(super) fn http(method: &str, url: &str, body: Option<&Value>, token: &str) -> Result<Vec<u8>> {
    ensure!(
        url.starts_with("https://") && !url.contains(['\n', '\r']),
        "A valid HTTPS address is required"
    );
    let mut cmd = Command::new(r"C:\Windows\System32\curl.exe");
    cmd.creation_flags(0x08000000).args([
        "-q",
        "--proto",
        "=https",
        "--proto-redir",
        "=https",
        "--silent",
        "--show-error",
        "--fail-with-body",
        "--max-time",
        if url.contains("/api/lobbies") {
            "5"
        } else {
            "35"
        },
        "--max-filesize",
        "134217728",
        "--user-agent",
        "DBDCompanionOverlay",
    ]);
    let mut input = vec![];
    if let Some(payload) = body {
        cmd.args([
            "-X",
            method,
            "-H",
            "Content-Type: application/json",
            "--data-binary",
            "@-",
        ]);
        input = serde_json::to_vec(payload)?;
    } else {
        cmd.arg("--location");
    }
    if !token.is_empty() {
        ensure!(
            url.starts_with("https://api.github.com/")
                && !token.contains(['\r', '\n'])
                && body.is_none(),
            "Invalid GitHub API parameters"
        );
        cmd.args([
            "-H",
            "@-",
            "-H",
            if url.contains("/assets/") {
                "Accept: application/octet-stream"
            } else {
                "Accept: application/vnd.github+json"
            },
        ]);
        input = format!("Authorization: Bearer {token}\n").into_bytes();
    }
    let mut child = cmd
        .arg("--url")
        .arg(url)
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()?;
    let write = child.stdin.take().unwrap().write_all(&input);
    let out = child.wait_with_output()?;
    write?;
    if !out.status.success() {
        let msg: Value = serde_json::from_slice(&out.stdout).unwrap_or_default();
        anyhow::bail!(
            "{}",
            msg["error"]
                .as_str()
                .unwrap_or(&String::from_utf8_lossy(&out.stderr))
        )
    }
    Ok(out.stdout)
}
fn request(method: &str, url: &str, v: Option<&Value>) -> Result<Value> {
    Ok(serde_json::from_slice(&http(method, url, v, "")?)?)
}
fn server(file: &str) -> Result<String> {
    let cfg: Value =
        serde_json::from_slice(&fs::read(file).with_context(|| format!("Missing {file}"))?)?;
    ensure!(cfg["version"] == 1, "Unsupported service configuration");
    let decode = |k: &str| URL_SAFE_NO_PAD.decode(text(&cfg[k]).trim_end_matches('='));
    let (nonce, data, sig) = (
        decode("nonce")?,
        decode("ciphertext")?,
        decode("signature")?,
    );
    let mac = || {
        <Hmac<Sha256> as Mac>::new_from_slice(include_bytes!("../../../native/config.bin")).unwrap()
    };
    let mut m = mac();
    m.update(b"dbd-overlay-config-v1");
    m.update(&nonce);
    m.update(&data);
    m.verify_slice(&sig)
        .map_err(|_| anyhow::anyhow!("Invalid service configuration signature"))?;
    let mut plain = vec![];
    for (i, part) in data.chunks(32).enumerate() {
        let mut h = mac();
        h.update(b"stream");
        h.update(&nonce);
        h.update(&(i as u32).to_be_bytes());
        plain.extend(
            part.iter()
                .zip(h.finalize().into_bytes())
                .map(|(a, b)| a ^ b),
        );
    }
    let val: Value = serde_json::from_slice(&plain)?;
    let url = text(&val["server_url"]).trim_end_matches('/');
    ensure!(url.starts_with("https://"), "Invalid service URL");
    Ok(url.into())
}
pub fn lobby(action: &str, s: &Value) -> Result<Value> {
    let mut url = text(&s["sync_server_url"]).trim_end_matches('/').to_owned();
    if url.is_empty() {
        url = server("streak_config.json")?;
    }
    let code: String = text(&s["sync_lobby_code"])
        .to_uppercase()
        .chars()
        .filter(|c| c.is_ascii_alphanumeric() || *c == '-')
        .collect();
    ensure!(
        action == "create" || !code.is_empty(),
        "Enter a lobby code first"
    );
    let player = &s["sync_player_id"];
    let tag = &s["sync_player_tag"];
    let mut state = s.clone();
    for k in [
        "sync_server_url",
        "sync_player_id",
        "sync_player_tag",
        "sync_player_name",
    ] {
        state.as_object_mut().unwrap().remove(k);
    }
    let base = format!("{url}/api/lobbies");
    let endpoint = format!("{base}/{code}");
    match action {
        "create" => request(
            "POST",
            &base,
            Some(&json!({"player_id":player,"player_tag":tag,"state":state})),
        ),
        "join" => request(
            "POST",
            &format!("{endpoint}/join"),
            Some(&json!({"player_id":player,"player_tag":tag})),
        ),
        "leave" => request(
            "POST",
            &format!("{endpoint}/leave"),
            Some(&json!({"player_id":player})),
        ),
        "poll" => request("GET", &endpoint, None),
        "push" => request(
            "PUT",
            &endpoint,
            Some(&json!({"player_id":player,"state":state})),
        ),
        _ => anyhow::bail!("Unknown lobby operation"),
    }
}
fn dpapi(data: &[u8], protect: bool) -> Result<Vec<u8>> {
    unsafe {
        use std::ptr::{null, null_mut};
        let src = CRYPT_INTEGER_BLOB {
            cbData: data.len() as _,
            pbData: data.as_ptr() as _,
        };
        let mut dst = std::mem::zeroed();
        let ok = if protect {
            CryptProtectData(
                &src,
                null(),
                null(),
                null_mut(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut dst,
            )
        } else {
            CryptUnprotectData(
                &src,
                null_mut(),
                null(),
                null_mut(),
                null(),
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut dst,
            )
        };
        ensure!(ok != 0, "Windows could not access the saved license");
        let out = std::slice::from_raw_parts(dst.pbData, dst.cbData as usize).to_vec();
        LocalFree(dst.pbData.cast());
        Ok(out)
    }
}
fn device_id() -> Result<String> {
    let data = windows::reg(&[
        "query",
        r"HKLM\SOFTWARE\Microsoft\Cryptography",
        "/v",
        "MachineGuid",
    ])?;
    let machine = data
        .split_whitespace()
        .last()
        .context("Machine ID unavailable")?;
    let device = hex::encode(Sha256::digest(format!("dbd-companion-overlay:{machine}")));
    Ok(device)
}
fn activate(key: &str) -> Result<Value> {
    let device = device_id()?;
    let details = request(
        "POST",
        &format!("{}/activate", server("license_config.json")?),
        Some(&json!({"license_key":key,"device_id":device,"app_version":"Beta 2.75"})),
    )?;
    let updated = activation_state(stored(), key, details)?;
    save(Path::new("config/license.json"), &updated)?;
    Ok(updated)
}
fn activation_state(mut saved: Value, key: &str, mut details: Value) -> Result<Value> {
    ensure!(
        yes(&details["valid"]),
        "{}",
        details["error"].as_str().unwrap_or("Invalid license")
    );
    details.as_object_mut().unwrap().retain(|k, _| {
        matches!(
            k.as_str(),
            "plan" | "expires_at" | "max_devices" | "used_devices"
        )
    });
    if !saved.is_object() {
        saved = json!({});
    }
    if saved_key(&saved) != key {
        saved["license_key_dpapi"] = json!(STANDARD.encode(dpapi(key.as_bytes(), true)?));
    }
    for (field, value) in details.as_object().unwrap() {
        saved[field] = value.clone();
    }
    Ok(saved)
}
fn stored() -> Value {
    fs::read("config/license.json")
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default()
}
fn saved_key(details: &Value) -> String {
    STANDARD
        .decode(text(&details["license_key_dpapi"]))
        .ok()
        .and_then(|b| dpapi(&b, false).ok())
        .and_then(|v| String::from_utf8(v).ok())
        .unwrap_or_default()
}
#[test]
fn migrated_activation() -> Result<()> {
    let key = "synthetic-test";
    let state = json!({"license_key_dpapi":STANDARD.encode(dpapi(key.as_bytes(),true)?),"extra":"keep","plan":"old"});
    ensure!(
        activation_state(state.clone(), key, json!({"valid":false})).is_err(),
        "Invalid key accepted"
    );
    let next = activation_state(
        state.clone(),
        key,
        json!({"valid":true,"plan":"new","license_key":"discard"}),
    )?;
    assert_eq!(next["license_key_dpapi"], state["license_key_dpapi"]);
    assert_eq!(next["extra"], "keep");
    assert_eq!(next["plan"], "new");
    assert!(next.get("license_key").is_none());
    Ok(())
}
pub fn verify_saved() -> Result<()> {
    if let Ok(id) = std::env::var("DBD_TEST_DEVICE") {
        ensure!(id == device_id()?, "Device ID changed");
    }
    ensure!(!saved_key(&stored()).is_empty(), "Cannot decrypt license");
    server("license_config.json")?;
    server("streak_config.json")?;
    Ok(())
}
pub fn license(connected: bool) -> Result<bool> {
    let mut details = stored();
    let mut key = saved_key(&details);
    if connected {
        loop {
            if key.is_empty() {
                key = q("input", "DBD Companion Overlay", "License key")
                    .trim()
                    .to_string();
                if key.is_empty() {
                    return Ok(false);
                }
            }
            match activate(&key) {
                Ok(v) => {
                    details = v;
                    break;
                }
                Err(e) => {
                    q("info", "Activation failed", e.to_string());
                    key.clear();
                }
            }
        }
    }
    set("license_key", key);
    set(
        "Access",
        details["plan"]
            .as_str()
            .unwrap_or("Local development")
            .replace('_', " "),
    );
    let expires = text(&details["expires_at"]);
    let mut exp = if details.is_null() {
        "Unavailable"
    } else {
        "Never"
    }
    .to_string();
    let mut remaining = if details.is_null() {
        "Offline"
    } else {
        "Lifetime access"
    }
    .to_string();
    if !expires.is_empty() {
        exp = expires.to_string();
        remaining = "Unavailable".into();
        if let Ok(dt) = chrono::DateTime::parse_from_rfc3339(expires) {
            exp = dt
                .with_timezone(&chrono::Local)
                .format("%Y-%m-%d %H:%M")
                .to_string();
            let delta = dt.to_utc() - chrono::Utc::now();
            remaining = if delta.num_seconds() <= 0 {
                "Expired".into()
            } else if delta.num_days() > 0 {
                format!("{} days", delta.num_days())
            } else {
                format!("{} hours", delta.num_hours().max(1))
            };
        }
    }
    set("Expiration", exp);
    set("Remaining", remaining);
    set(
        "Devices",
        if details["max_devices"].is_number() {
            format!(
                "{} out of {} used",
                details["used_devices"], details["max_devices"]
            )
        } else {
            "Unavailable".into()
        },
    );
    Ok(true)
}
pub fn manifest(url: &str, lib: &Library) -> Result<Value> {
    let v = request("GET", url, None)?;
    let missing = v["maps"]
        .as_array()
        .context("Invalid map manifest")?
        .iter()
        .filter_map(|m| m["name"].as_str())
        .filter(|n| !lib.contains_key(*n))
        .collect::<Vec<_>>();
    Ok(json!(if missing.is_empty() {
        "Map library is up to date".to_owned()
    } else {
        format!("Map updates available: {}", missing.join(", "))
    }))
}
pub fn updates() -> Result<Value> {
    let cfg: Value = fs::read("updater_config.json")
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    let repo = cfg["repository"]
        .as_str()
        .unwrap_or("Werdtuy/DBD_MAP_Overlay");
    let tag = cfg["release_tag"].as_str().unwrap_or("latest-beta");
    let name = cfg["manifest_asset"]
        .as_str()
        .unwrap_or("update_manifest.json");
    let package = cfg["package_asset"]
        .as_str()
        .unwrap_or("DBDCompanionOverlay.zip");
    let token = update_token();
    let mut api_assets = json!({});
    let (raw, package_url) = if token.is_empty() {
        let base = format!("https://github.com/{repo}/releases/download/{tag}");
        (
            http("GET", &format!("{base}/{name}"), None, "")?,
            format!("{base}/{package}"),
        )
    } else {
        let rel: Value = serde_json::from_slice(&http(
            "GET",
            &format!("https://api.github.com/repos/{repo}/releases/tags/{tag}"),
            None,
            &token,
        )?)?;
        if let Some(entries) = rel["assets"].as_array() {
            for item in entries {
                api_assets[text(&item["name"])] = item["url"].clone();
            }
        }
        let asset = |s: &str| {
            rel["assets"]
                .as_array()
                .and_then(|a| a.iter().find(|x| x["name"] == s))
                .and_then(|v| v["url"].as_str())
                .context("Release asset missing")
        };
        (
            http("GET", asset(name)?, None, &token)?,
            asset(package)?.to_string(),
        )
    };
    let mut manifest: Value = serde_json::from_slice(&raw)?;
    ensure!(manifest["version"].is_string(), "Missing release version");
    manifest["package_url"] = json!(package_url);
    manifest["api_assets"] = api_assets;
    Ok(manifest)
}
pub fn update_token() -> String {
    let cfg: Value = fs::read("updater_config.json")
        .ok()
        .and_then(|b| serde_json::from_slice(&b).ok())
        .unwrap_or_default();
    std::env::var("DBD_OVERLAY_GITHUB_TOKEN")
        .unwrap_or_else(|_| text(&cfg["github_token"]).to_string())
}
fn parse_maps(html: &str) -> Result<Vec<Value>> {
    let heading =
        regex::Regex::new(r#"(?s)<h2\b[^>]*class="realm-name\b[^"]*"[^>]*>.*?</span>\s*([^<]+)"#)?;
    let card = regex::Regex::new(r#"(?s)<li\b[^>]*\bdata-map=[^>]*>(.*?)</li>"#)?;
    let image = regex::Regex::new(r#"<img\b[^>]*\bdata-style="classic"[^>]*>"#)?;
    let src = regex::Regex::new(r#"\ssrc="(/_astro/[\w.-]+\.(?:webp|gif|png))""#)?;
    let title = regex::Regex::new(r#"class="map-name"[^>]*>([^<]+)"#)?;
    let decode = |s: &str| {
        s.trim()
            .replace("&#39;", "'")
            .replace("&apos;", "'")
            .replace("&amp;", "&")
    };
    let mut out = vec![];
    let mut seen = std::collections::HashSet::new();
    for section in html.split("</section>") {
        let Some(h) = heading.captures(section) else {
            continue;
        };
        let group = decode(&h[1]);
        for c in card.captures_iter(section) {
            let Some(tag) = image.find(&c[1]) else {
                continue;
            };
            let Some(path) = src.captures(tag.as_str()) else {
                continue;
            };
            let Some(label) = title.captures(&c[1]) else {
                continue;
            };
            let name = decode(&label[1]);
            if !seen.insert(path[1].to_owned()) {
                continue;
            }
            let mut names = vec![name.clone(), group.clone(), format!("{group} - {name}")];
            if let Some((_, legacy)) = legacy_location(&name) {
                names.push(legacy.into());
            }
            out.push(json!({"name":name,"aliases":names,"realm":group,"source":SITE,"source_image":&path[1],"source_url":format!("https://hens333.com{}",&path[1]),"credit":"Callout images by Lethia and diesermerlin. Original page by Broosley and Evo, modified by Zexov."}));
        }
    }
    ensure!(
        !out.is_empty(),
        "No classic maps found on the Hens callouts page"
    );
    Ok(out)
}
fn legacy_location(name: &str) -> Option<(&'static str, &'static str)> {
    Some(match name {
        "Father Campbell's Chapel" => ("Crotus Prenn Asylum", "Father Campbells Chapel"),
        "The Shattered Square" => ("Decimated Borgo", "Shattered Square"),
        "Dead Dawg Saloon" => ("Grave of Glennvale", "Dead Dawg Saloon"),
        "RPD East Wing" => ("Raccoon City", "Police Station East Wing"),
        "RPD West Wing" => ("Raccoon City", "Police Station West Wing"),
        "Badham Preschool" => ("Badham", "Preschool I"),
        "Badham Preschool II" => ("Badham", "Preschool II"),
        "Badham Preschool III" => ("Badham", "Preschool III"),
        "Badham Preschool IV" => ("Badham", "Preschool IIIV"),
        "Badham Preschool V" => ("Badham", "Preschool V"),
        "Freddy Fazbear's Pizza" => ("Withered Isle", "Freddy Fazbears Pizza"),
        _ => return None,
    })
}
pub fn hens(dir: &Path, force: bool) -> Result<Value> {
    let page = String::from_utf8(http("GET", SITE, None, "")?)?;
    let maps = parse_maps(&page)?;
    let clean = |v: &str| {
        v.replace(['<', '>', ':', '"', '/', '\\', '|', '?', '*'], "_")
            .trim_matches([' ', '.'])
            .to_owned()
    };
    let base = dir.join("Hens Callouts");
    let mut downloaded = 0;
    for item in &maps {
        let realm = clean(text(&item["realm"]));
        let name = clean(text(&item["name"]));
        ensure!(!realm.is_empty() && !name.is_empty(), "Invalid map name");
        if !force {
            if let Some((old_group, old_name)) = legacy_location(&name) {
                if base
                    .join(old_group)
                    .join(format!("{old_name}.webp"))
                    .is_file()
                {
                    continue;
                }
            }
            if name == "Midwich Elementary School"
                && base.join(&realm).join(format!("{name}.gif")).is_file()
            {
                continue;
            }
        }
        let folder = base.join(realm);
        fs::create_dir_all(&folder)?;
        let ext = text(&item["source_image"])
            .rsplit('.')
            .next()
            .unwrap_or("webp")
            .to_lowercase();
        ensure!(
            matches!(ext.as_str(), "gif" | "webp" | "png"),
            "Unexpected map format"
        );
        let path = folder.join(format!("{name}.{ext}"));
        let meta = folder.join(format!("{name}.{ext}.json"));
        if force || !path.exists() {
            let bytes = http("GET", text(&item["source_url"]), None, "")?;
            image::load_from_memory(&bytes)?;
            let tmp = path.with_extension("download");
            fs::write(&tmp, bytes)?;
            fs::rename(tmp, path)?;
            downloaded += 1;
        }
        if force || !meta.exists() {
            save(&meta, item)?;
        }
    }
    save(
        &base.join("hens_manifest_cache.json"),
        &json!({"source":SITE,"maps":maps}),
    )?;
    Ok(json!(format!(
        "Hens maps: {downloaded} downloaded, {} cached",
        maps.len() - downloaded
    )))
}
#[test]
fn formats() {
    let html = r#"<section><h2 class="realm-name label"><span></span>Léry&#39;s<span>1</span></h2>
 <li data-map="one"><img src="/_astro/dark.webp" data-style="dark"><img data-style="classic" src="/_astro/one.hash.webp"><span class="map-name">Father Campbell&#39;s Chapel</span></li>
 <li data-map="two"><img src="https://invalid.example/x.webp" data-style="classic"><span class="map-name">Bad</span></li></section>"#;
    let m = parse_maps(html).unwrap();
    assert_eq!(m.len(), 1);
    assert_eq!(m[0]["realm"], "Léry's");
    assert_eq!(m[0]["name"], "Father Campbell's Chapel");
    assert_eq!(
        m[0]["source_url"],
        "https://hens333.com/_astro/one.hash.webp"
    );
    assert!(parse_maps("empty").is_err());
}
#[test]
#[ignore = "live Hens download"]
fn live_hens() -> Result<()> {
    let dir = Path::new("target/hens-test");
    println!("{}", hens(dir, false)?);
    let again = hens(dir, false)?;
    println!("{again}");
    ensure!(
        text(&again).contains(": 0 downloaded,"),
        "Unexpected re-download"
    );
    Ok(())
}
#[test]
fn dpapi_roundtrip() {
    let test = b"local fixture";
    assert_eq!(dpapi(&dpapi(test, true).unwrap(), false).unwrap(), test);
}

#[test]
fn bundled_configs() -> Result<()> {
    for path in ["local/license_config.json", "local/streak_config.json"] {
        if Path::new(path).exists() {
            ensure!(
                server(path)?.starts_with("https://"),
                "Invalid service address"
            );
        }
    }
    Ok(())
}
