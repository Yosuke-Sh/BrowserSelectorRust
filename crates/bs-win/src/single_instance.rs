//! Single instance via a named mutex, with URL hand-over through a named pipe
//! (port of C# `SingleInstanceManager`, but with distinct names so both apps can coexist).
//!
//! Protocol: one message per connection; the client writes UTF-8 bytes and closes. An empty
//! message means "just show yourself". Messages are capped at 64 KiB. The client then flushes,
//! which returns once the server has read the bytes: a successful send was really received.
//!
//! Pipe security: created with the default DACL, which grants write access only to the owner,
//! SYSTEM and Administrators (others get read-only), so other users cannot inject messages.
//! `PIPE_REJECT_REMOTE_CLIENTS` blocks network clients.

use std::fs::{File, OpenOptions};
use std::io::{self, Read, Write};
use std::os::windows::io::{AsRawHandle, FromRawHandle};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use windows::Win32::Foundation::{
    ERROR_ALREADY_EXISTS, ERROR_NO_DATA, ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, GetLastError,
    HANDLE,
};
use windows::Win32::Storage::FileSystem::PIPE_ACCESS_INBOUND;
use windows::Win32::System::IO::CancelSynchronousIo;
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, DisconnectNamedPipe, PIPE_READMODE_BYTE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_WAIT,
};
use windows::Win32::System::Threading::{CreateMutexW, OpenMutexW, SYNCHRONIZATION_SYNCHRONIZE};
use windows::core::{HSTRING, Owned};

pub const DEFAULT_NAME: &str = "BrowserSelectorRust_SingleInstance";
const MAX_MESSAGE: u64 = 64 * 1024;
const CONNECT_TIMEOUT: Duration = Duration::from_secs(2);

pub enum Instance {
    /// First instance: owns the mutex and runs the pipe server (stopped on drop).
    Primary(Primary),
    /// Another instance is already running.
    Secondary(Secondary),
}

pub struct Primary {
    _mutex: Owned<HANDLE>,
    pipe_path: String,
    stop: Arc<AtomicBool>,
    server: Option<JoinHandle<()>>,
}

pub struct Secondary {
    pipe_path: String,
}

/// Claims the single-instance slot with the default names. If this process is the first one,
/// `on_message` is called on a background thread for every message a later instance sends.
pub fn acquire(on_message: impl FnMut(String) + Send + 'static) -> io::Result<Instance> {
    acquire_named(DEFAULT_NAME, on_message)
}

/// Like [`acquire`] with a custom base name (used by tests to avoid clashing).
pub fn acquire_named(
    name: &str,
    on_message: impl FnMut(String) + Send + 'static,
) -> io::Result<Instance> {
    let pipe_path = format!(r"\\.\pipe\{name}_Pipe");
    // SAFETY: default security attributes, not initially owned, NUL-terminated name.
    let mutex = unsafe { CreateMutexW(None, false, &HSTRING::from(format!("{name}_Mutex"))) }?;
    // SAFETY: CreateMutexW succeeded and nothing ran in between that could change the error.
    let exists = unsafe { GetLastError() } == ERROR_ALREADY_EXISTS;
    // SAFETY: we own the handle returned by CreateMutexW; `Owned` closes it exactly once.
    let mutex = unsafe { Owned::new(mutex) };
    if exists {
        return Ok(Instance::Secondary(Secondary { pipe_path }));
    }

    // Created before returning so a client that follows immediately can already connect.
    let pipe = create_pipe(&pipe_path)?;
    let stop = Arc::new(AtomicBool::new(false));
    let server = {
        let stop = Arc::clone(&stop);
        thread::Builder::new()
            .name("single-instance-pipe".into())
            .spawn(move || serve(pipe, &stop, on_message))?
    };
    Ok(Instance::Primary(Primary {
        _mutex: mutex,
        pipe_path,
        stop,
        server: Some(server),
    }))
}

/// True while some process holds the slot called `name`.
pub fn is_taken(name: &str) -> bool {
    let name = HSTRING::from(format!("{name}_Mutex"));
    // SAFETY: NUL-terminated name; `Owned` closes the handle right away.
    unsafe { OpenMutexW(SYNCHRONIZATION_SYNCHRONIZE, false, &name).map(|h| Owned::new(h)) }.is_ok()
}

fn create_pipe(path: &str) -> io::Result<File> {
    // SAFETY: valid NUL-terminated name, default security attributes.
    let h = unsafe {
        CreateNamedPipeW(
            &HSTRING::from(path),
            PIPE_ACCESS_INBOUND,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            1,
            0,
            4096,
            0,
            None,
        )
    };
    if h.is_invalid() {
        return Err(io::Error::last_os_error());
    }
    // SAFETY: `h` is a freshly created, valid handle that the `File` now owns.
    Ok(unsafe { File::from_raw_handle(h.0) })
}

/// Accept loop. One pipe instance is reused (disconnect + reconnect) so there is never a
/// moment without a listening pipe.
fn serve(pipe: File, stop: &AtomicBool, mut on_message: impl FnMut(String)) {
    let handle = HANDLE(pipe.as_raw_handle());
    while !stop.load(Ordering::Acquire) {
        // SAFETY: `handle` stays valid for as long as `pipe` lives.
        if let Err(e) = unsafe { ConnectNamedPipe(handle, None) }
            // CONNECTED / NO_DATA: the client was faster than us (it may already be gone);
            // its bytes are still readable.
            && ![ERROR_PIPE_CONNECTED, ERROR_NO_DATA].map(|c| c.to_hresult()).contains(&e.code())
        {
            break; // unexpected pipe failure: stop serving rather than spin
        }
        if stop.load(Ordering::Acquire) {
            break;
        }
        let mut buf = Vec::new();
        // A client that vanishes mid-message just yields a short/empty read.
        let read = (&pipe).take(MAX_MESSAGE).read_to_end(&mut buf);
        // While stopping, a complete message still counts: its sender was told it arrived.
        // An empty one is the wake-up from `Primary::drop`, a failed read was cancelled by it.
        if stop.load(Ordering::Acquire) && (read.is_err() || buf.is_empty()) {
            break;
        }
        on_message(String::from_utf8_lossy(&buf).into_owned());
        // SAFETY: as above.
        let _ = unsafe { DisconnectNamedPipe(handle) };
    }
}

/// Opens the pipe for writing, waiting while the server is busy with another client.
fn connect(pipe_path: &str) -> io::Result<File> {
    let start = Instant::now();
    loop {
        match OpenOptions::new().write(true).open(pipe_path) {
            Err(e)
                if e.raw_os_error() == Some(ERROR_PIPE_BUSY.0 as i32)
                    && start.elapsed() < CONNECT_TIMEOUT =>
            {
                thread::sleep(Duration::from_millis(20));
            }
            other => return other,
        }
    }
}

impl Secondary {
    /// Sends one message (a URL, or "" to just raise the window) to the primary instance.
    /// An error means it was not received, typically because the primary was exiting.
    pub fn send(&self, message: &str) -> io::Result<()> {
        let mut pipe = connect(&self.pipe_path)?;
        pipe.write_all(message.as_bytes())?;
        // FlushFileBuffers: without it the bytes may be discarded with a closing server.
        // It cannot hang while the server's pipe thread is alive (it only queues messages).
        pipe.sync_all()
    }
}

impl Drop for Primary {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Release);
        let Some(server) = self.server.take() else {
            return;
        };
        // The server may sit in ConnectNamedPipe (wake it with an empty connection) or in a
        // read from a client that never writes (cancel that read, but only after giving a
        // real client time to finish). Repeat until it has noticed `stop`; give up after a
        // second so exit can never hang.
        let handle = HANDLE(server.as_raw_handle());
        let start = Instant::now();
        while !server.is_finished() && start.elapsed() < Duration::from_secs(1) {
            if start.elapsed() > Duration::from_millis(300) {
                // SAFETY: `handle` belongs to the server thread, which we have not joined yet.
                let _ = unsafe { CancelSynchronousIo(handle) };
            }
            let _ = OpenOptions::new().write(true).open(&self.pipe_path);
            thread::sleep(Duration::from_millis(10));
        }
        if server.is_finished() {
            let _ = server.join();
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::mpsc;

    #[test]
    fn a_send_the_server_never_reads_is_an_error() {
        let name = format!("BrowserSelectorRustTestFlush_{}", std::process::id());
        let path = format!(r"\\.\pipe\{name}_Pipe");
        // Nobody ever reads, with or without the connection having been accepted.
        for accept in [false, true] {
            let server = create_pipe(&path).unwrap();
            let second = Secondary {
                pipe_path: path.clone(),
            };
            let sender = thread::spawn(move || second.send("https://example.com"));
            thread::sleep(Duration::from_millis(200));
            assert!(!sender.is_finished(), "send must wait for the reader");
            if accept {
                // SAFETY: a valid pipe handle; the client is already connected.
                let _ = unsafe { ConnectNamedPipe(HANDLE(server.as_raw_handle()), None) };
            }
            drop(server);
            assert!(sender.join().unwrap().is_err(), "accept={accept}");
        }
    }

    #[test]
    fn second_instance_forwards_messages() {
        let name = format!("BrowserSelectorRustTest_{}", std::process::id());
        let (tx, rx) = mpsc::channel();
        let primary = acquire_named(&name, move |m| {
            let _ = tx.send(m);
        })
        .unwrap();
        assert!(matches!(primary, Instance::Primary(_)));

        assert!(is_taken(&name));
        let Instance::Secondary(second) = acquire_named(&name, |_| unreachable!()).unwrap() else {
            panic!("expected secondary");
        };
        let msgs = [
            "https://example.com/?q=日本語&a=b".to_string(),
            String::new(),
            "x".repeat(8191),
        ];
        for m in &msgs {
            second.send(m).unwrap();
            assert_eq!(&rx.recv_timeout(Duration::from_secs(3)).unwrap(), m);
        }

        // A client that connects and never writes must not block the shutdown.
        // `connect` retries ERROR_PIPE_BUSY: the server may not have disconnected the last client yet.
        let hung = connect(&second.pipe_path).unwrap();
        thread::sleep(Duration::from_millis(100));
        let t = Instant::now();
        drop(primary); // stops the server and frees the names
        assert!(t.elapsed() < Duration::from_secs(2));
        drop(hung);
        assert!(second.send("late").is_err());
        let again = acquire_named(&name, |_| {}).unwrap();
        assert!(matches!(again, Instance::Primary(_)));
    }
}
