// Spike 3b/3c: picker-like window, DWM backdrop, open/close cycles, memory log.
// Build: --features sw (software renderer) or --features gl (femtovg).
// Args: --backdrop=N (DWM_SYSTEMBACKDROP_TYPE: 0 auto, 1 none, 2 mica, 3 acrylic, 4 tabbed)
//       --no-extend (skip DwmExtendFrameIntoClientArea) --dark --hook (winit with_transparent)
//       --hold=SECS (first window shown time) --cycles=N
use raw_window_handle::{HasWindowHandle, RawWindowHandle};
use slint::ComponentHandle;
use std::cell::RefCell;
use std::sync::mpsc;
use std::time::Duration;
use windows::Win32::Foundation::{FILETIME, HWND};
use windows::Win32::Graphics::Dwm::*;
use windows::Win32::System::SystemInformation::GetSystemTimeAsFileTime;
use windows::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes};
use windows::Win32::UI::Controls::MARGINS;

slint::include_modules!();

thread_local! {
    // The window lives only while "open"; dropping it frees renderer resources.
    static WIN: RefCell<Option<Picker>> = const { RefCell::new(None) };
}

fn arg(name: &str) -> Option<String> {
    std::env::args().find_map(|a| a.strip_prefix(&format!("--{name}=")).map(String::from))
}
fn flag(name: &str) -> bool {
    std::env::args().any(|a| a == format!("--{name}"))
}

fn report(label: &str) {
    let m = bs_win::memory::current();
    let (private, ws) = (m.private_bytes, m.working_set_bytes);
    println!(
        "{label}: private={:.1}MB workingset={:.1}MB",
        private as f64 / 1048576.0,
        ws as f64 / 1048576.0
    );
}

/// Milliseconds since this process was created (kernel creation time).
fn ms_since_process_start() -> f64 {
    let (mut c, mut e, mut k, mut u) = (
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
        FILETIME::default(),
    );
    // SAFETY: all out-pointers are valid locals; the pseudo handle is always valid.
    let now = unsafe {
        GetProcessTimes(GetCurrentProcess(), &mut c, &mut e, &mut k, &mut u).unwrap();
        GetSystemTimeAsFileTime()
    };
    let to_u64 = |f: FILETIME| ((f.dwHighDateTime as u64) << 32) | f.dwLowDateTime as u64;
    (to_u64(now) - to_u64(c)) as f64 / 10_000.0 // 100 ns units -> ms
}

/// Run `f` on the Slint (UI) thread and wait until it finished.
fn on_ui(f: impl FnOnce() + Send + 'static) {
    let (tx, rx) = mpsc::channel();
    slint::invoke_from_event_loop(move || {
        f();
        tx.send(()).unwrap();
    })
    .unwrap();
    rx.recv().unwrap();
}

fn open_window() {
    let ui = Picker::new().unwrap();
    if flag("opaque") {
        ui.set_bg(slint::Color::from_rgb_u8(40, 40, 40));
    }
    ui.show().unwrap();
    WIN.with(|w| *w.borrow_mut() = Some(ui));
}

fn close_window() {
    WIN.with(|w| {
        if let Some(ui) = w.borrow_mut().take() {
            ui.hide().unwrap();
        } // `ui` dropped here
    });
}

/// Apply Mica/Acrylic etc. to the window. Must run after the native window exists.
fn apply_dwm(backdrop: i32, extend: bool, dark: bool) {
    WIN.with(|w| {
        let w = w.borrow();
        let ui = w.as_ref().unwrap();
        let handle = ui.window().window_handle();
        let RawWindowHandle::Win32(h) = handle.window_handle().unwrap().as_raw() else {
            panic!("not a Win32 handle");
        };
        let hwnd = HWND(h.hwnd.get() as *mut _);
        // SAFETY: hwnd is a live window of this process; each attribute value is a 4-byte i32
        // and we pass its address together with its size, as DwmSetWindowAttribute requires.
        unsafe {
            let set = |attr: DWMWINDOWATTRIBUTE, v: i32| {
                DwmSetWindowAttribute(hwnd, attr, (&v as *const i32).cast(), 4)
                    .unwrap_or_else(|e| println!("DWM attr {} failed: {e}", attr.0));
            };
            if dark {
                set(DWMWA_USE_IMMERSIVE_DARK_MODE, 1);
            }
            set(DWMWA_SYSTEMBACKDROP_TYPE, backdrop);
            set(DWMWA_WINDOW_CORNER_PREFERENCE, DWMWCP_ROUND.0);
            if extend {
                // -1 on all sides = "sheet of glass": the whole client area gets the backdrop.
                let m = MARGINS {
                    cxLeftWidth: -1,
                    cxRightWidth: -1,
                    cyTopHeight: -1,
                    cyBottomHeight: -1,
                };
                DwmExtendFrameIntoClientArea(hwnd, &m).unwrap();
            }
        }
    });
}

fn main() {
    let t_main = ms_since_process_start();
    let backdrop: i32 = arg("backdrop").and_then(|s| s.parse().ok()).unwrap_or(2);
    let extend = !flag("no-extend");
    let dark = flag("dark");
    let hold: u64 = arg("hold").and_then(|s| s.parse().ok()).unwrap_or(6);
    let cycles: u32 = arg("cycles").and_then(|s| s.parse().ok()).unwrap_or(20);

    let mut sel = slint::BackendSelector::new().backend_name("winit".into());
    #[cfg(feature = "sw")]
    {
        sel = sel.renderer_name("software".into());
    }
    #[cfg(feature = "gl")]
    {
        sel = sel.renderer_name("femtovg".into());
    }
    if flag("hook") {
        sel = sel.with_winit_window_attributes_hook(|a| a.with_transparent(true));
    }
    sel.select().unwrap();
    println!(
        "pid={} main_start_ms={t_main:.1} backdrop={backdrop} extend={extend} dark={dark}",
        std::process::id()
    );
    report("start");

    std::thread::spawn(move || {
        let sleep = |ms| std::thread::sleep(Duration::from_millis(ms));
        on_ui(open_window);
        let t_shown = ms_since_process_start();
        on_ui(|| {}); // one more event-loop turn: window created and first frame requested
        let t_iter = ms_since_process_start();
        println!(
            "COLD START: show() returned at {t_shown:.0} ms, after next loop turn {t_iter:.0} ms (since process creation)"
        );
        sleep(200);
        on_ui(move || apply_dwm(backdrop, extend, dark));
        sleep(hold * 1000 / 2);
        report("window shown (+hold/2)");
        sleep(hold * 1000 / 2);
        report("window shown (+hold)");

        on_ui(close_window);
        sleep(2000);
        report("closed +2s (no trim)");
        bs_win::memory::trim();
        sleep(2000);
        report("closed + trim +2s");

        for _ in 0..cycles {
            on_ui(open_window);
            sleep(300);
            on_ui(move || apply_dwm(backdrop, extend, dark));
            sleep(300);
            on_ui(close_window);
            sleep(100);
        }
        sleep(2000);
        report(&format!("after {cycles} cycles +2s (no trim)"));
        bs_win::memory::trim();
        sleep(2000);
        report(&format!("after {cycles} cycles + trim +2s"));
        slint::invoke_from_event_loop(|| slint::quit_event_loop().unwrap()).unwrap();
    });
    slint::run_event_loop_until_quit().unwrap();
}
