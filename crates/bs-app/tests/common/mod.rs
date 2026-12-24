//! Helpers for the black-box tests: run the real exe in a sandbox (temp `%APPDATA%`, own
//! single-instance name, harmless dummy browsers) and look at its windows through Win32.
#![allow(dead_code)] // each test file uses a different subset

use serde_json::{Value, json};
use std::ffi::c_void;
use std::os::windows::io::AsRawHandle;
use std::path::{Path, PathBuf};
use std::process::{Child, Command, Stdio};
use std::sync::atomic::{AtomicU32, Ordering};
use std::sync::{Mutex, MutexGuard, OnceLock};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{HWND, LPARAM, RECT, WPARAM};
use windows::Win32::Graphics::Gdi::{
    BITMAPINFO, BITMAPINFOHEADER, CreateCompatibleBitmap, CreateCompatibleDC, DIB_RGB_COLORS,
    DeleteDC, DeleteObject, GetDC, GetDIBits, ReleaseDC, SelectObject,
};
use windows::Win32::Storage::Xps::PrintWindow;
use windows::Win32::System::ProcessStatus::{
    GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
};
use windows::Win32::System::Threading::{
    OpenProcess, PROCESS_NAME_WIN32, PROCESS_QUERY_LIMITED_INFORMATION, QueryFullProcessImageNameW,
};
use windows::Win32::UI::Controls::EM_SETSEL;
use windows::Win32::UI::Input::KeyboardAndMouse::{MAPVK_VK_TO_VSC, MapVirtualKeyW};
use windows::Win32::UI::WindowsAndMessaging::GetWindowRect;
use windows::Win32::UI::WindowsAndMessaging::{
    EnumChildWindows, EnumWindows, GCLP_HICON, GWL_EXSTYLE, GWL_STYLE, GetClassLongPtrW,
    GetClassNameW, GetClientRect, GetForegroundWindow, GetLayeredWindowAttributes,
    GetWindowLongPtrW, GetWindowTextW, GetWindowThreadProcessId, ICON_BIG, ICON_SMALL,
    IsWindowVisible, LAYERED_WINDOW_ATTRIBUTES_FLAGS, PostMessageW, SendMessageW, WM_CHAR,
    WM_COMMAND, WM_GETICON, WM_GETTEXT, WM_KEYDOWN, WM_KEYUP, WM_LBUTTONDOWN, WM_LBUTTONUP,
    WM_MOUSEMOVE,
};
use windows::core::{BOOL, Owned, PWSTR};

pub const VK_ESCAPE: u16 = 0x1B;
pub const VK_RETURN: u16 = 0x0D;

/// The tests start real windows, so only one may run at a time.
pub fn serial() -> MutexGuard<'static, ()> {
    static LOCK: Mutex<()> = Mutex::new(());
    // Per-monitor aware like the app, so window sizes and click coordinates are physical pixels.
    static DPI: std::sync::Once = std::sync::Once::new();
    DPI.call_once(|| {
        // SAFETY: plain process-wide setting, done before any window call.
        unsafe {
            let _ = windows::Win32::UI::HiDpi::SetProcessDpiAwarenessContext(
                windows::Win32::UI::HiDpi::DPI_AWARENESS_CONTEXT_PER_MONITOR_AWARE_V2,
            );
        }
    });
    LOCK.lock().unwrap_or_else(|e| e.into_inner())
}

/// Polls `f` until it returns `Some` (or panics with `what` after `secs`).
pub fn wait_for<T>(what: &str, secs: u64, mut f: impl FnMut() -> Option<T>) -> T {
    let end = Instant::now() + Duration::from_secs(secs);
    loop {
        if let Some(v) = f() {
            return v;
        }
        assert!(Instant::now() < end, "timed out waiting for: {what}");
        std::thread::sleep(Duration::from_millis(50));
    }
}

pub fn sleep_ms(ms: u64) {
    std::thread::sleep(Duration::from_millis(ms));
}

// ---------------------------------------------------------------- recording browser

/// The dummy browser (`recorder.rs`), compiled once per test binary.
fn recorder_exe() -> &'static Path {
    static EXE: OnceLock<PathBuf> = OnceLock::new();
    EXE.get_or_init(|| {
        let exe = Path::new(env!("CARGO_TARGET_TMPDIR")).join(concat!(
            "recorder-",
            env!("CARGO_CRATE_NAME"),
            ".exe"
        ));
        let built = Command::new("rustc")
            .args(["--edition", "2024", "-o"])
            .arg(&exe)
            .arg(Path::new(env!("CARGO_MANIFEST_DIR")).join("tests/common/recorder.rs"))
            .status()
            .unwrap();
        assert!(built.success(), "could not build the recorder");
        exe
    })
}

// ---------------------------------------------------------------- sandbox

/// Temp `%APPDATA%` with fixture settings. Dropping it deletes the folder.
pub struct Sandbox {
    pub root: PathBuf,
    pub instance: String,
    /// Throwaway `BS_REG_NAME`: Run value and browser registration of this sandbox.
    pub reg_name: String,
}

impl Sandbox {
    /// `tweak` edits `appsettings.json` (the fixture with the safe defaults already applied).
    pub fn new(tweak: impl FnOnce(&mut Value)) -> Self {
        Self::with_visual(tweak, |_| {})
    }

    /// Same, and `visual` edits `visualsettings.json` too.
    pub fn with_visual(tweak: impl FnOnce(&mut Value), visual: impl FnOnce(&mut Value)) -> Self {
        static N: AtomicU32 = AtomicU32::new(0);
        let tag = format!(
            "bs-e2e-{}-{}",
            std::process::id(),
            N.fetch_add(1, Ordering::SeqCst)
        );
        let root = std::env::temp_dir().join(&tag);
        let dir = root.join("BrowserSelectorRust");
        std::fs::create_dir_all(&dir).unwrap();

        let fixtures = Path::new(env!("CARGO_MANIFEST_DIR")).join("../bs-core/tests/fixtures");
        let read = |name: &str| -> Value {
            let text = std::fs::read_to_string(fixtures.join(name)).unwrap();
            serde_json::from_str(text.trim_start_matches('\u{feff}')).unwrap()
        };
        let write = |name: &str, v: &Value| {
            std::fs::write(dir.join(name), serde_json::to_string_pretty(v).unwrap()).unwrap();
        };

        let mut app = read("appsettings.json");
        app["RegisterProtocol"] = json!(false); // never touch HKCU
        app["Language"] = json!("en-US");
        app["DefaultDelay"] = json!(0);
        app["AlwaysResidentInTray"] = json!(false);
        app["CheckForUpdates"] = json!(false);
        tweak(&mut app);
        write("appsettings.json", &app);
        let mut vis = read("visualsettings.json");
        visual(&mut vis);
        write("visualsettings.json", &vis);
        write("logsettings.json", &read("logsettings.json"));
        write("urlrules.json", &json!([])); // no rule may launch anything

        // Slot 1 (default): an exe that does not exist; slot 2: the recorder, which exits at once.
        let template = read("browsers.json")[0].clone();
        let browser = |n: u32, name: &str, exe: &str, args: &str| {
            let mut b = template.clone();
            b["Id"] = json!(format!("00000000-0000-0000-0000-00000000000{n}"));
            b["Name"] = json!(name);
            b["DisplayName"] = json!(name);
            b["ExecutablePath"] = json!(exe);
            b["Arguments"] = json!(args);
            b["IsDefault"] = json!(n == 1);
            b["IsEnabled"] = json!(true);
            b["DisplayOrder"] = json!(n);
            b["Hotkey"] = json!("");
            b
        };
        write(
            "browsers.json",
            &json!([
                browser(1, "Missing", r"C:\bs-e2e-does-not-exist\browser.exe", ""),
                browser(2, "Dummy", &recorder_exe().to_string_lossy(), ""),
            ]),
        );
        Self {
            root,
            reg_name: format!(
                "BsE2e{}x{}",
                std::process::id(),
                tag.rsplit('-').next().unwrap()
            ),
            instance: tag,
        }
    }

    pub fn dir(&self) -> PathBuf {
        self.root.join("BrowserSelectorRust")
    }

    /// Makes the recorder the only (and default) browser.
    pub fn use_recorder(&self) {
        let mut list: Value = serde_json::from_slice(&self.file("browsers.json")).unwrap();
        let mut b = list[0].clone();
        b["Name"] = json!("Recorder");
        b["DisplayName"] = json!("Recorder");
        b["ExecutablePath"] = json!(recorder_exe());
        b["Arguments"] = json!("");
        list = json!([b]);
        std::fs::write(self.dir().join("browsers.json"), list.to_string()).unwrap();
    }

    /// The URLs the recorder has received, oldest first.
    pub fn records(&self) -> Vec<String> {
        let Ok(entries) = std::fs::read_dir(self.root.join("records")) else {
            return Vec::new();
        };
        let mut files: Vec<PathBuf> = entries
            .flatten()
            .map(|e| e.path())
            .filter(|p| p.extension().is_some_and(|x| x == "url"))
            .collect();
        files.sort();
        files
            .iter()
            .map(|p| std::fs::read_to_string(p).unwrap())
            .collect()
    }

    /// Waits for `n` records, then a little longer so that a duplicate would show up.
    pub fn wait_records(&self, n: usize) -> Vec<String> {
        let end = Instant::now() + Duration::from_secs(20);
        while self.records().len() < n && Instant::now() < end {
            sleep_ms(50);
        }
        sleep_ms(500);
        self.records()
    }

    /// Waits until no instance is left, including ones the test did not start itself (links
    /// reopened by an exiting primary).
    pub fn wait_idle(&self) {
        wait_for("free instance slot", 20, || {
            (!bs_win::single_instance::is_taken(&self.instance)).then_some(())
        });
    }

    pub fn clear_records(&self) {
        let _ = std::fs::remove_dir_all(self.root.join("records"));
    }

    pub fn file(&self, name: &str) -> Vec<u8> {
        std::fs::read(self.dir().join(name)).unwrap()
    }

    /// Settings files as bytes, to prove that nothing was rewritten.
    pub fn snapshot(&self) -> Vec<Vec<u8>> {
        [
            "appsettings.json",
            "browsers.json",
            "urlrules.json",
            "visualsettings.json",
            "logsettings.json",
        ]
        .iter()
        .map(|f| self.file(f))
        .collect()
    }

    /// All log text written so far.
    pub fn log_text(&self) -> String {
        let mut all = String::new();
        if let Ok(entries) = std::fs::read_dir(self.dir().join("logs")) {
            for e in entries.flatten() {
                all += &std::fs::read_to_string(e.path()).unwrap_or_default();
            }
        }
        all
    }

    pub fn command(&self, args: &[&str]) -> Command {
        self.command_for(Path::new(env!("CARGO_BIN_EXE_browser-selector")), args)
    }

    /// Same sandbox for another copy of the exe (the updater tests replace a copy).
    pub fn command_for(&self, exe: &Path, args: &[&str]) -> Command {
        let mut c = Command::new(exe);
        c.args(args)
            .env("APPDATA", &self.root)
            .env("LOCALAPPDATA", &self.root)
            .env("BS_INSTANCE_NAME", &self.instance)
            .env("BS_REG_NAME", &self.reg_name)
            .env("BS_RECORD_DIR", self.root.join("records"))
            // Never the real GitHub: a closed loopback port unless a test starts a fake server.
            .env("BS_UPDATE_API", "http://127.0.0.1:9")
            .stdin(Stdio::null())
            .stdout(Stdio::null())
            .stderr(Stdio::null());
        c
    }

    pub fn spawn(&self, args: &[&str]) -> Proc {
        Proc(Some(self.command(args).spawn().unwrap()))
    }
}

impl Drop for Sandbox {
    fn drop(&mut self) {
        // Whatever the test (or a failing assertion) left in HKCU under the throwaway name.
        let _ = bs_win::autostart::unregister(&self.reg_name);
        let _ = bs_win::browser_registration::unregister(&self.reg_name);
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// A running exe, killed on drop (also when a test panics).
pub struct Proc(Option<Child>);

impl Proc {
    pub fn from_command(mut c: Command) -> Proc {
        Proc(Some(c.spawn().unwrap()))
    }

    fn child(&mut self) -> &mut Child {
        self.0.as_mut().unwrap()
    }

    pub fn pid(&mut self) -> u32 {
        self.child().id()
    }

    pub fn running(&mut self) -> bool {
        matches!(self.child().try_wait(), Ok(None))
    }

    /// Waits for the process to exit by itself; returns its exit code.
    pub fn wait_exit(&mut self, secs: u64) -> i32 {
        let c = self.child();
        wait_for("process exit", secs, || {
            c.try_wait().unwrap().map(|s| s.code().unwrap_or(-1))
        })
    }

    pub fn private_bytes(&mut self) -> usize {
        let mut c = PROCESS_MEMORY_COUNTERS_EX {
            cb: size_of::<PROCESS_MEMORY_COUNTERS_EX>() as u32,
            ..Default::default()
        };
        let handle = windows::Win32::Foundation::HANDLE(self.child().as_raw_handle());
        // SAFETY: valid process handle and a correctly sized counters struct.
        unsafe {
            GetProcessMemoryInfo(
                handle,
                (&mut c as *mut PROCESS_MEMORY_COUNTERS_EX).cast::<PROCESS_MEMORY_COUNTERS>(),
                c.cb,
            )
            .unwrap();
        }
        c.PrivateUsage
    }

    pub fn windows(&mut self) -> Vec<Win> {
        windows_of(self.pid())
    }

    /// The picker / settings window: visible, titled, and not a message box.
    pub fn main_window(&mut self) -> Option<Win> {
        self.windows()
            .into_iter()
            .find(|w| w.visible && !w.title.is_empty() && !w.is_dialog())
    }

    pub fn wait_main_window(&mut self) -> Win {
        let pid = self.pid();
        wait_for("main window", 15, || {
            windows_of(pid)
                .into_iter()
                .find(|w| w.visible && !w.title.is_empty() && !w.is_dialog())
        })
    }

    pub fn dialog(&mut self) -> Option<Win> {
        self.windows()
            .into_iter()
            .find(|w| w.visible && w.is_dialog())
    }
}

impl Drop for Proc {
    fn drop(&mut self) {
        if let Some(mut c) = self.0.take() {
            let _ = c.kill();
            let _ = c.wait();
        }
    }
}

// ---------------------------------------------------------------- windows

#[derive(Debug, Clone)]
pub struct Win {
    pub hwnd: isize,
    pub class: String,
    pub title: String,
    pub visible: bool,
    pub style: u32,
    pub ex_style: u32,
}

impl Win {
    /// `#32770` is the class of `MessageBoxW`.
    pub fn is_dialog(&self) -> bool {
        self.class == "#32770"
    }

    pub fn h(&self) -> HWND {
        HWND(self.hwnd as *mut c_void)
    }

    pub fn has_style(&self, bits: u32) -> bool {
        self.style & bits == bits
    }

    pub fn topmost(&self) -> bool {
        self.ex_style & 0x8 != 0 // WS_EX_TOPMOST
    }

    /// Big or small icon set on the window (or its class).
    pub fn has_icon(&self) -> bool {
        // SAFETY: plain message sends / class queries on a window of the child process.
        unsafe {
            [ICON_SMALL, ICON_BIG]
                .iter()
                .any(|&k| SendMessageW(self.h(), WM_GETICON, Some(WPARAM(k as usize)), None).0 != 0)
                || GetClassLongPtrW(self.h(), GCLP_HICON) != 0
        }
    }

    pub fn client_size(&self) -> (i32, i32) {
        let mut r = RECT::default();
        // SAFETY: valid out pointer.
        unsafe { GetClientRect(self.h(), &mut r).unwrap() };
        (r.right, r.bottom)
    }

    /// Pixels of the whole window (BGRA, row by row) and its width, via `PrintWindow`.
    pub fn capture(&self) -> (Vec<u8>, usize) {
        let mut r = RECT::default();
        // SAFETY: GDI calls on a window of the child process; every handle made here is released.
        unsafe {
            GetWindowRect(self.h(), &mut r).unwrap();
            let (w, h) = (r.right - r.left, r.bottom - r.top);
            let screen = GetDC(None);
            let dc = CreateCompatibleDC(Some(screen));
            let bmp = CreateCompatibleBitmap(screen, w, h);
            let old = SelectObject(dc, bmp.into());
            let _ = PrintWindow(
                self.h(),
                dc,
                windows::Win32::Storage::Xps::PRINT_WINDOW_FLAGS(2),
            );
            let mut info = BITMAPINFO {
                bmiHeader: BITMAPINFOHEADER {
                    biSize: size_of::<BITMAPINFOHEADER>() as u32,
                    biWidth: w,
                    biHeight: -h,
                    biPlanes: 1,
                    biBitCount: 32,
                    ..Default::default()
                },
                ..Default::default()
            };
            let mut px = vec![0u8; (w * h * 4) as usize];
            GetDIBits(
                dc,
                bmp,
                0,
                h as u32,
                Some(px.as_mut_ptr().cast()),
                &mut info,
                DIB_RGB_COLORS,
            );
            SelectObject(dc, old);
            let _ = DeleteObject(bmp.into());
            let _ = DeleteDC(dc);
            ReleaseDC(None, screen);
            (px, w as usize)
        }
    }

    /// Layered-window alpha, if the window is layered with `LWA_ALPHA`.
    pub fn layered_alpha(&self) -> Option<u8> {
        let (mut alpha, mut flags) = (0u8, LAYERED_WINDOW_ATTRIBUTES_FLAGS(0));
        // SAFETY: valid out pointers; fails for windows that are not layered.
        unsafe {
            GetLayeredWindowAttributes(self.h(), None, Some(&mut alpha), Some(&mut flags)).ok()?;
        }
        (flags.0 & 2 != 0).then_some(alpha) // LWA_ALPHA
    }

    /// DPI scale of the window (1.0 = 96 dpi).
    pub fn scale(&self) -> f64 {
        // SAFETY: plain query.
        f64::from(unsafe { windows::Win32::UI::HiDpi::GetDpiForWindow(self.h()) }) / 96.0
    }

    /// RGB of the pixel at client coordinates `(x, y)` of a [`capture`](Self::capture).
    pub fn pixel(&self, shot: &(Vec<u8>, usize), x: i32, y: i32) -> (u8, u8, u8) {
        let (data, width) = shot;
        let mut r = RECT::default();
        let mut pt = windows::Win32::Foundation::POINT::default();
        // SAFETY: valid out pointers on a window of the child process.
        unsafe {
            GetWindowRect(self.h(), &mut r).unwrap();
            let _ = windows::Win32::Graphics::Gdi::ClientToScreen(self.h(), &mut pt);
        }
        let (px, py) = ((pt.x - r.left + x) as usize, (pt.y - r.top + y) as usize);
        let i = (py * width + px) * 4;
        (data[i + 2], data[i + 1], data[i]) // BGRA
    }

    pub fn is_foreground(&self) -> bool {
        // SAFETY: no arguments.
        unsafe { GetForegroundWindow() == self.h() }
    }

    pub fn post(&self, msg: u32, w: usize, l: isize) {
        // SAFETY: posting to a window of the child process; failure just means it is gone.
        unsafe {
            let _ = PostMessageW(Some(self.h()), msg, WPARAM(w), LPARAM(l));
        }
    }

    /// A key press the way the message loop sees it (keydown, char for printable keys, keyup).
    pub fn key(&self, vk: u16, ch: Option<char>) {
        // SAFETY: plain lookup.
        let scan = unsafe { MapVirtualKeyW(u32::from(vk), MAPVK_VK_TO_VSC) } as isize;
        self.post(WM_KEYDOWN, vk as usize, 1 | scan << 16);
        if let Some(c) = ch {
            self.post(WM_CHAR, c as usize, 1 | scan << 16);
        }
        self.post(
            WM_KEYUP,
            vk as usize,
            1 | scan << 16 | 0xC000_0000u32 as isize,
        );
    }

    pub fn esc(&self) {
        self.key(VK_ESCAPE, Some('\u{1b}'));
    }

    pub fn enter(&self) {
        self.key(VK_RETURN, Some('\r'));
    }

    /// Left click at client coordinates (physical pixels).
    pub fn click(&self, x: i32, y: i32) {
        let lp = (y as isize) << 16 | (x as isize & 0xFFFF);
        self.post(WM_MOUSEMOVE, 0, lp);
        sleep_ms(50);
        self.post(WM_LBUTTONDOWN, 1, lp);
        self.post(WM_LBUTTONUP, 0, lp);
    }
}

/// Types `path` into the process's native open / save dialog and confirms it. `preset` is the
/// start of the name the dialog opens with ("" for none).
pub fn choose_file(p: &mut Proc, path: &Path, preset: &str) {
    let pid = p.pid();
    let dialog = wait_for("file dialog", 15, || {
        windows_of(pid)
            .into_iter()
            .find(|w| w.visible && w.is_dialog())
    });
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        // SAFETY: `l` is the `&mut Vec` passed to EnumChildWindows below, alive for the call.
        unsafe {
            if text_of(|b| GetClassNameW(h, b)) == "Edit" && IsWindowVisible(h).as_bool() {
                (*(l.0 as *mut Vec<isize>)).push(h.0 as isize);
            }
        }
        true.into()
    }
    // Found by its preset name, which also shows that the dialog has filled it in.
    let edit = wait_for("file name box", 15, || {
        let mut edits: Vec<isize> = Vec::new();
        // SAFETY: the callback only runs during this call.
        unsafe {
            let _ = EnumChildWindows(
                Some(dialog.h()),
                Some(each),
                LPARAM(&mut edits as *mut _ as isize),
            );
        }
        edits
            .into_iter()
            .map(|h| HWND(h as *mut c_void))
            .find(|&h| edit_text(h).starts_with(preset))
    });
    sleep_ms(1500);
    let typed = path.to_string_lossy();
    // Typed over the preset like a user would: on CI (Windows Server) the save dialog showed a
    // name set with WM_SETTEXT, but saved somewhere else.
    // SAFETY: plain messages without pointers.
    unsafe {
        SendMessageW(edit, EM_SETSEL, Some(WPARAM(0)), Some(LPARAM(-1)));
        for c in typed.encode_utf16() {
            SendMessageW(edit, WM_CHAR, Some(WPARAM(c as usize)), None);
        }
    }
    sleep_ms(300);
    assert_eq!(edit_text(edit), typed, "the file name box changed");
    dialog.post(WM_COMMAND, 1, 0); // IDOK
    wait_for("file dialog to close", 15, || {
        windows_of(pid)
            .iter()
            .all(|w| !(w.visible && w.is_dialog()))
            .then_some(())
    });
}

/// Text of an edit box in another process (GetWindowText does not read those).
fn edit_text(h: HWND) -> String {
    let mut buf = [0u16; 1024];
    // SAFETY: WM_GETTEXT is marshalled across processes; WPARAM is the size of `buf`.
    let n = unsafe {
        SendMessageW(
            h,
            WM_GETTEXT,
            Some(WPARAM(buf.len())),
            Some(LPARAM(buf.as_mut_ptr() as isize)),
        )
    };
    String::from_utf16_lossy(&buf[..n.0 as usize])
}

fn text_of(f: impl Fn(&mut [u16]) -> i32) -> String {
    let mut buf = [0u16; 256];
    let n = f(&mut buf).max(0) as usize;
    String::from_utf16_lossy(&buf[..n])
}

/// Pickers / settings windows of any process running the exe under test, so also of one that
/// a test did not start itself. An installed instance has another path and is never matched.
pub fn windows_of_test_exe() -> Vec<Win> {
    let exe = env!("CARGO_BIN_EXE_browser-selector");
    windows_where(|pid| image_of(pid).is_some_and(|p| p.eq_ignore_ascii_case(exe)))
        .into_iter()
        .filter(|w| w.visible && !w.title.is_empty() && !w.is_dialog())
        .collect()
}

fn image_of(pid: u32) -> Option<String> {
    let mut buf = [0u16; 1024];
    let mut len = buf.len() as u32;
    // SAFETY: the handle is closed by `Owned`; `len` carries the buffer size in and out.
    unsafe {
        let h = Owned::new(OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, pid).ok()?);
        QueryFullProcessImageNameW(*h, PROCESS_NAME_WIN32, PWSTR(buf.as_mut_ptr()), &mut len)
            .ok()?;
    }
    Some(String::from_utf16_lossy(&buf[..len as usize]))
}

/// Top-level windows of the process, topmost first (z-order).
pub fn windows_of(pid: u32) -> Vec<Win> {
    windows_where(|owner| owner == pid)
}

fn windows_where(wanted: impl Fn(u32) -> bool) -> Vec<Win> {
    struct Ctx<'a>(&'a dyn Fn(u32) -> bool, Vec<Win>);
    unsafe extern "system" fn each(h: HWND, l: LPARAM) -> BOOL {
        // SAFETY: `l` is the `&mut Ctx` passed to EnumWindows below, alive for the call.
        unsafe {
            let ctx = &mut *(l.0 as *mut Ctx);
            let mut owner = 0u32;
            GetWindowThreadProcessId(h, Some(&mut owner));
            if (ctx.0)(owner) {
                ctx.1.push(Win {
                    hwnd: h.0 as isize,
                    class: text_of(|b| GetClassNameW(h, b)),
                    title: text_of(|b| GetWindowTextW(h, b)),
                    visible: IsWindowVisible(h).as_bool(),
                    style: GetWindowLongPtrW(h, GWL_STYLE) as u32,
                    ex_style: GetWindowLongPtrW(h, GWL_EXSTYLE) as u32,
                });
            }
        }
        true.into()
    }
    let mut ctx = Ctx(&wanted, Vec::new());
    // SAFETY: the callback only runs during this call.
    unsafe {
        let _ = EnumWindows(Some(each), LPARAM(&mut ctx as *mut Ctx as isize));
    }
    ctx.1
}

pub const WS_CAPTION: u32 = 0x00C0_0000;
pub const WS_SYSMENU: u32 = 0x0008_0000;
pub const WS_MINIMIZEBOX: u32 = 0x0002_0000;
pub const WS_MAXIMIZEBOX: u32 = 0x0001_0000;
