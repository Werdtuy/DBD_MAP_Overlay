//! Lazily loaded Tesseract 5 C API. Each worker owns its instance and module.
use super::*;
use std::ffi::{CStr, CString, c_char, c_void};
use std::os::windows::ffi::OsStrExt;
use windows_sys::Win32::{
    Foundation::{FreeLibrary, HMODULE},
    System::LibraryLoader::*,
};
type Handle = *mut c_void;
type Dispose = unsafe extern "C" fn(Handle);
struct Module(HMODULE);
impl Drop for Module {
    fn drop(&mut self) {
        unsafe {
            FreeLibrary(self.0);
        }
    }
}
pub struct Engine {
    handle: Handle,
    delete: Dispose,
    clear: Dispose,
    set_image: unsafe extern "C" fn(Handle, *const u8, i32, i32, i32, i32),
    read: unsafe extern "C" fn(Handle) -> *mut c_char,
    free_text: unsafe extern "C" fn(*mut c_char),
    _module: Module,
}
impl Drop for Engine {
    fn drop(&mut self) {
        unsafe {
            (self.delete)(self.handle);
        }
    }
}
impl Engine {
    pub fn load(exe: &str) -> Result<Self> {
        let dir = Path::new(exe)
            .canonicalize()?
            .parent()
            .context("No OCR directory")?
            .to_path_buf();
        let data = dir.join("tessdata");
        ensure!(
            data.join("eng.traineddata").is_file(),
            "Missing English OCR data"
        );
        let lang = CString::new(data.to_string_lossy().trim_start_matches(r"\\?\"))?;
        let dll: Vec<u16> = dir
            .join("libtesseract-5.dll")
            .as_os_str()
            .encode_wide()
            .chain([0])
            .collect();
        // Resolve the documented C entry points only from the selected installation.
        unsafe {
            let h = LoadLibraryExW(
                dll.as_ptr(),
                std::ptr::null_mut(),
                LOAD_LIBRARY_SEARCH_DLL_LOAD_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
            );
            ensure!(
                !h.is_null(),
                "Tesseract 5 unavailable: {}",
                std::io::Error::last_os_error()
            );
            let module = Module(h);
            macro_rules! symbol {
                ($id:literal,$t:ty) => {
                    std::mem::transmute::<unsafe extern "system" fn() -> isize, $t>(
                        GetProcAddress(h, concat!($id, "\0").as_ptr()).context($id)?,
                    )
                };
            }
            let create = symbol!("TessBaseAPICreate", unsafe extern "C" fn() -> Handle);
            let init = symbol!(
                "TessBaseAPIInit3",
                unsafe extern "C" fn(Handle, *const c_char, *const c_char) -> i32
            );
            let mode = symbol!(
                "TessBaseAPISetPageSegMode",
                unsafe extern "C" fn(Handle, i32)
            );
            let delete = symbol!("TessBaseAPIDelete", Dispose);
            let clear = symbol!("TessBaseAPIClear", Dispose);
            let set_image = symbol!(
                "TessBaseAPISetImage",
                unsafe extern "C" fn(Handle, *const u8, i32, i32, i32, i32)
            );
            let read = symbol!(
                "TessBaseAPIGetUTF8Text",
                unsafe extern "C" fn(Handle) -> *mut c_char
            );
            let free_text = symbol!("TessDeleteText", unsafe extern "C" fn(*mut c_char));
            let handle = create();
            ensure!(!handle.is_null(), "Cannot create OCR instance");
            let engine = Self {
                handle,
                delete,
                clear,
                set_image,
                read,
                free_text,
                _module: module,
            };
            ensure!(
                init(handle, lang.as_ptr(), c"eng".as_ptr()) == 0,
                "Cannot initialize OCR"
            );
            mode(handle, 6);
            Ok(engine)
        }
    }
    pub fn recognize(&self, img: &image::GrayImage) -> Result<String> {
        let w = img.width() as i32;
        let h = img.height() as i32;
        ensure!(w > 0 && h > 0, "Empty frame");
        unsafe {
            (self.set_image)(self.handle, img.as_ptr(), w, h, 1, w);
            let ptr = (self.read)(self.handle);
            (self.clear)(self.handle);
            ensure!(!ptr.is_null(), "OCR failed");
            let s = CStr::from_ptr(ptr).to_string_lossy().into_owned();
            (self.free_text)(ptr);
            Ok(s)
        }
    }
}

pub struct Task {
    pub action: String,
    pub epoch: u64,
    pub region: [i32; 4],
    pub detection: Value,
    pub library: std::sync::Arc<Library>,
}
pub fn worker(results: Sender<Job>) -> Sender<Task> {
    let (tx, rx) = mpsc::channel::<Task>();
    std::thread::spawn(move || {
        let mut current = String::new();
        let mut engine = None;
        let mut templates = scan::Templates::default();
        let mut idle = true;
        loop {
            // Sleep indefinitely until a request. Release cached OCR resources once after use.
            let task = if idle {
                let Ok(task) = rx.recv() else { break };
                task
            } else {
                match rx.recv_timeout(Duration::from_secs(45)) {
                    Ok(t) => t,
                    Err(mpsc::RecvTimeoutError::Disconnected) => break,
                    Err(_) => {
                        engine = None;
                        current.clear();
                        templates.clear();
                        idle = true;
                        continue;
                    }
                }
            };
            idle = false;
            let result =
                std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| -> Result<Value> {
                    let exe = text(&task.detection["tesseract_cmd"]);
                    if current != exe {
                        current = exe.into();
                        engine = if Path::new(exe)
                            .file_name()
                            .is_some_and(|n| n.eq_ignore_ascii_case("tesseract.exe"))
                        {
                            Engine::load(exe).ok()
                        } else {
                            None
                        };
                    }
                    let mut result = scan::run(
                        task.region,
                        &task.detection,
                        &task.library,
                        engine.as_ref(),
                        &mut templates,
                    )?;
                    result["epoch"] = json!(task.epoch);
                    Ok(result)
                }))
                .unwrap_or_else(|_| Err(anyhow::anyhow!("OCR worker failed")));
            if results.send((task.action, result)).is_err() {
                break;
            }
        }
    });
    tx
}
#[test]
fn repeated_ocr() -> Result<()> {
    let (exe, _) = scan::find();
    let img = image::load_from_memory(include_bytes!("../../../tests/sample.png"))?.to_luma8();
    let start = Instant::now();
    let e = Engine::load(&exe)?;
    let init = start.elapsed();
    let run = Instant::now();
    for _ in 0..10 {
        ensure!(e.recognize(&img)?.trim() == "BLOOD LODGE", "Incorrect OCR");
    }
    let elapsed = run.elapsed() / 10;
    let mut bytes = format!("P5\n{} {}\n255\n", img.width(), img.height()).into_bytes();
    bytes.extend_from_slice(img.as_raw());
    let cli = Instant::now();
    for _ in 0..10 {
        ensure!(
            scan::ocr(&bytes, &exe).map_err(anyhow::Error::msg)?.trim() == "BLOOD LODGE",
            "CLI OCR failed"
        );
    }
    println!(
        "OCR fixture init {init:?}, warm average {elapsed:?}, process average {:?}",
        cli.elapsed() / 10
    );
    Ok(())
}
