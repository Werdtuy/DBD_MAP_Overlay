use super::*;

#[test]
fn profile_roundtrip() -> Result<()> {
    let file = std::env::temp_dir().join(format!("dbd-{}.json", uuid::Uuid::new_v4()));
    save(
        &file,
        &json!({"unknown":{"item":7},"active_profile":"Small","profiles":[{"name":"Default"},{"name":"Small","overlay":{"size":120,"future":true}}]}),
    )?;
    let first = config(&file)?;
    assert_eq!(overlay(&first)["size"], 120);
    assert_eq!(overlay(&first)["opacity"], 0.86);
    save(&file, &first)?;
    let second = config(&file)?;
    fs::remove_file(file)?;
    assert_eq!(first, second);
    assert_eq!(second["unknown"]["item"], 7);
    assert_eq!(overlay(&second)["future"], true);
    Ok(())
}
#[test]
fn region_scales_and_clamps() {
    let mut d = defaults()["detection"].clone();
    let a = Screen {
        x: 0,
        y: 0,
        w: 2560,
        h: 1440,
        scale: 1.,
    };
    let b = Screen {
        x: -3840,
        y: 0,
        w: 2560,
        h: 1440,
        scale: 1.5,
    };
    let screens = &[a, b];
    assert_eq!(a.region(&d, true, screens), [871, 1195, 819, 129]);
    assert_eq!(b.region(&d, true, screens), [-2534, 1792, 1228, 194]);
    d["ocr_region"] = json!([960, 620, 640, 200]);
    assert_eq!(b.region(&d, false, screens), [-2240, 980, 640, 200]);
    d["ocr_region"] = json!([8000, -500, 0, 4000]);
    assert_eq!(a.region(&d, false, screens), [2559, 0, 1, 1440]);
}
#[test]
fn shortcuts_reject_duplicates() -> Result<()> {
    let mut keys = defaults()["hotkeys"].clone();
    windows::Bindings::parse(&keys)?;
    keys["toggle_overlay"] = json!("Shift+CTRL+V");
    assert!(windows::Bindings::parse(&keys).is_err());
    keys["toggle_overlay"] = json!("o");
    keys["cycle_variant"] = json!("f9");
    keys["force_update_map"] = json!("f10");
    windows::Bindings::parse(&keys)?;
    Ok(())
}
#[test]
fn ocr_ambiguity() {
    let mut lib = Library::new();
    for name in ["Blood Lodge", "Gas Heaven"] {
        lib.insert(
            name.into(),
            vec![Asset {
                path: PathBuf::new(),
                aliases: vec![name.into(), "Autohaven Wreckers".into()],
            }],
        );
    }
    assert_eq!(scan::identify(&lib, "BLOOD L0DGE", 0.72).0, "Blood Lodge");
    assert_eq!(scan::identify(&lib, "BLOOD L0DGE", 0.98).0, "");
    assert_eq!(scan::identify(&lib, "Autohaven Wreckers", 0.72).0, "");
    assert_eq!(scan::identify(&lib, "garbage", 0.72).0, "");
}
#[test]
fn every_cached_map_matches() -> Result<()> {
    let lib = library(Path::new("Maps"))?;
    ensure!(!lib.is_empty(), "No map fixtures");
    for name in lib.keys() {
        assert_eq!(&scan::identify(&lib, name, 0.72).0, name);
    }
    Ok(())
}
#[test]
fn crop_and_round() {
    let cfg = defaults();
    let src = image::RgbaImage::from_pixel(240, 240, image::Rgba([1, 2, 3, 255]));
    let img = render(&src, overlay(&cfg), 120);
    assert_eq!(img.dimensions(), (120, 120));
    assert_eq!(img.get_pixel(0, 0)[3], 0);
    assert_eq!(img.get_pixel(60, 60)[3], 255);
}
#[test]
fn variants_from_sidecars() -> Result<()> {
    let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    fs::create_dir(&dir)?;
    let files = ["Sample - variant.png", "alternative.png"];
    for f in files {
        fs::write(dir.join(f), include_bytes!("../../../tests/sample.png"))?;
    }
    let meta = dir.join("alternative.png.json");
    save(&meta, &json!({"name":"Sample","aliases":["Test Place"]}))?;
    let lib = library(&dir)?;
    assert_eq!(lib["Sample"].len(), 2);
    assert_eq!(scan::identify(&lib, "Test Place", 0.72).0, "Sample");
    for f in files {
        fs::remove_file(dir.join(f))?;
    }
    fs::remove_file(meta)?;
    fs::remove_dir(dir)?;
    Ok(())
}

#[test]
fn duplicate_import_preserves_file() -> Result<()> {
    let dir = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
    fs::create_dir(&dir)?;
    let src = Path::new("tests/sample.png");
    let dst = import_map(src, &dir)?;
    assert!(import_map(src, &dir).is_err());
    assert_eq!(fs::read(&dst)?, fs::read(src)?);
    fs::remove_file(dst)?;
    fs::remove_dir(dir)?;
    Ok(())
}

#[test]
fn numbered_layouts_keep_library_entries_and_cycle_in_order() {
    let mut lib = Library::new();
    for n in [
        "Coal Tower",
        "Coal Tower II",
        "Shelter Woods",
        "Preschool I",
        "Preschool II",
        "Preschool III",
        "Preschool IIIV",
        "Preschool V",
        "Mount Ormond Resort",
        "Mount Ormond Resort II",
        "Mount Ormond Resort III",
    ] {
        lib.insert(
            n.to_owned(),
            vec![Asset {
                path: PathBuf::from(n),
                aliases: vec![n.to_owned()],
            }],
        );
    }
    assert_eq!(
        variants(&lib, "Coal Tower II"),
        [("Coal Tower", 0), ("Coal Tower II", 0)]
    );
    assert_eq!(variants(&lib, "Shelter Woods").len(), 1);
    assert_eq!(variants(&lib, "Preschool V").len(), 5);
    assert_eq!(
        variants(&lib, "Mount Ormond Resort II")[2],
        ("Mount Ormond Resort III", 0)
    );
    assert!(same_map("Coal Tower", "Coal Tower II"));
    assert!(!same_map("Coal Tower", "Shelter Woods"));
    let duplicate = lib["Coal Tower"][0].clone();
    lib.get_mut("Coal Tower").unwrap().push(duplicate);
    assert_eq!(
        variants(&lib, "Coal Tower"),
        [("Coal Tower", 0), ("Coal Tower", 1), ("Coal Tower II", 0)]
    );
}
