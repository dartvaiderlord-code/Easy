//! Kernel-assisted outgoing file transfer. The TCP protocol and ACK are unchanged.
use std::{fs::File, io::{self, Seek, SeekFrom}, net::TcpStream, time::{Duration, Instant}};

const CHUNK: u64 = 4 * 1024 * 1024;
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Mode { Native, Buffered, Mixed }
enum Step { Sent(u64), Unsupported }

/// Uses the current file position, sends exactly len bytes, and never replays
/// an ambiguously completed Windows operation on the same connection.
pub fn send(file: &mut File, socket: &mut TcpStream, len: u64, limit: u32,
    mut progress: impl FnMut(u64, f64)) -> io::Result<Mode> {
    if len == 0 { return Ok(Mode::Buffered); }
    if limit != 0 || !native_available() {
        crate::net::copy_stream(file, socket, len, limit, progress)?;
        return Ok(Mode::Buffered);
    }
    let base = file.stream_position()?;
    let end = base.checked_add(len).ok_or_else(|| io::Error::new(io::ErrorKind::InvalidInput, "File range overflow"))?;
    if end > file.metadata()?.len() {
        return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "File is shorter than requested range"));
    }
    let mut done = 0u64;
    let mut last = Instant::now();
    let mut last_done = 0u64;
    while done < len {
        let amount = (len - done).min(CHUNK);
        match native_step(file, socket, base + done, amount)? {
            Step::Sent(n) if n > 0 && n <= amount => {
                done += n;
                let elapsed = last.elapsed();
                if elapsed >= Duration::from_millis(250) || done == len {
                    progress(done, (done-last_done) as f64 * 8.0 / 1e6 / elapsed.as_secs_f64().max(0.001));
                    last = Instant::now(); last_done = done;
                }
            }
            Step::Sent(_) => return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "Native transfer returned an invalid byte count")),
            Step::Unsupported => {
                file.seek(SeekFrom::Start(base + done))?;
                crate::net::copy_stream(file, socket, len - done, 0, |n, mbps| progress(done + n, mbps))?;
                return Ok(if done == 0 { Mode::Buffered } else { Mode::Mixed });
            }
        }
    }
    file.seek(SeekFrom::Start(end))?;
    Ok(Mode::Native)
}

#[cfg(any(target_os = "linux", target_os = "android"))]
fn native_available() -> bool { true }

#[cfg(any(target_os = "linux", target_os = "android"))]
fn native_step(file: &File, socket: &TcpStream, offset: u64, amount: u64) -> io::Result<Step> {
    use std::os::fd::AsRawFd;
    // sendfile may raise SIGPIPE, unlike Rust's TcpStream::write on Unix.
    // These are dedicated transfer threads; block it for this thread only.
    unsafe {
        let mut set: libc::sigset_t = std::mem::zeroed();
        libc::sigemptyset(&mut set);
        libc::sigaddset(&mut set, libc::SIGPIPE);
        let rc = libc::pthread_sigmask(libc::SIG_BLOCK, &set, std::ptr::null_mut());
        if rc != 0 { return Err(io::Error::from_raw_os_error(rc)); }
    }
    let mut position: libc::off64_t = offset.try_into().map_err(|_|io::Error::new(io::ErrorKind::InvalidInput,"File offset overflow"))?;
    loop {
        // Explicit 64-bit offset; does not change the file descriptor position.
        #[cfg(target_os = "linux")]
        let n = unsafe { libc::sendfile64(socket.as_raw_fd(), file.as_raw_fd(), &mut position, amount as usize) };
        #[cfg(target_os = "android")]
        let n = {
            type Sendfile = unsafe extern "C" fn(libc::c_int, libc::c_int, *mut libc::off64_t, libc::size_t) -> libc::ssize_t;
            static API: std::sync::OnceLock<Option<Sendfile>> = std::sync::OnceLock::new();
            let api = API.get_or_init(|| unsafe {
                let p = libc::dlsym(libc::RTLD_DEFAULT, b"sendfile64\0".as_ptr().cast());
                if p.is_null() { None } else { Some(std::mem::transmute::<*mut libc::c_void, Sendfile>(p)) }
            });
            let Some(sendfile) = api else { return Ok(Step::Unsupported); };
            unsafe { sendfile(socket.as_raw_fd(),file.as_raw_fd(),&mut position,amount as usize) }
        };
        if n >= 0 { return Ok(Step::Sent(n as u64)); }
        let e = io::Error::last_os_error();
        match e.raw_os_error() {
            Some(libc::EINTR) => continue,
            Some(libc::EINVAL | libc::ENOSYS | libc::EOPNOTSUPP | libc::EXDEV) if position == offset as libc::off64_t => return Ok(Step::Unsupported),
            _ => return Err(e),
        }
    }
}

#[cfg(target_os = "windows")]
static WINDOWS_DISABLED: std::sync::atomic::AtomicBool = std::sync::atomic::AtomicBool::new(false);
#[cfg(target_os = "windows")]
fn native_available() -> bool { !WINDOWS_DISABLED.load(std::sync::atomic::Ordering::Relaxed) }

#[cfg(target_os = "windows")]
#[link(name = "mswsock")]
extern "system" {
    fn TransmitFile(socket: usize, file: *mut std::ffi::c_void, bytes: u32, chunk: u32,
        overlapped: *mut std::ffi::c_void, buffers: *mut std::ffi::c_void, flags: u32) -> i32;
}
#[cfg(target_os = "windows")]
#[link(name = "ws2_32")]
extern "system" { fn WSAGetLastError() -> i32; }

#[cfg(target_os = "windows")]
fn native_step(mut file: &File, socket: &TcpStream, offset: u64, amount: u64) -> io::Result<Step> {
    use std::os::windows::io::{AsRawHandle, AsRawSocket};
    // Synchronous TransmitFile starts at the current file offset. Set it
    // explicitly for each bounded call; no disconnect/reuse flags are used.
    file.seek(SeekFrom::Start(offset))?;
    let ok = unsafe { TransmitFile(socket.as_raw_socket() as usize, file.as_raw_handle(), amount as u32, 0,
        std::ptr::null_mut(), std::ptr::null_mut(), 0) };
    if ok != 0 { return Ok(Step::Sent(amount)); }
    let code = unsafe { WSAGetLastError() };
    // A failed call does not report how many bytes reached the peer. Abort
    // this connection, and if unsupported use the buffered path on reconnect.
    if matches!(code, 10022 | 10045 | 10043 | 10044 | 10047 | 10050) {
        WINDOWS_DISABLED.store(true, std::sync::atomic::Ordering::Relaxed);
    }
    Err(io::Error::from_raw_os_error(code))
}

#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "android")))]
fn native_available() -> bool { false }
#[cfg(not(any(target_os = "windows", target_os = "linux", target_os = "android")))]
fn native_step(_: &File, _: &TcpStream, _: u64, _: u64) -> io::Result<Step> { Ok(Step::Unsupported) }

#[cfg(test)]
mod tests {
    use super::*;
    use std::{io::Read, net::TcpListener, thread};
    fn round_trip(limit: u32, offset: u64, len: u64) -> Mode {
        let path = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let data: Vec<u8> = (0..offset+len+17).map(|i|(i%251) as u8).collect();
        std::fs::write(&path,&data).unwrap();
        let listener = TcpListener::bind("127.0.0.1:0").unwrap();
        let addr = listener.local_addr().unwrap();
        let rx = thread::spawn(move || {
            let (mut sock,_) = listener.accept().unwrap();
            sock.set_read_timeout(Some(Duration::from_secs(15))).unwrap();
            let mut out = vec![0;len as usize]; sock.read_exact(&mut out).unwrap(); out
        });
        let mut socket = TcpStream::connect(addr).unwrap();
        socket.set_write_timeout(Some(Duration::from_secs(15))).unwrap();
        let mut file = File::open(&path).unwrap();
        file.seek(SeekFrom::Start(offset)).unwrap();
        let mut progress = 0;
        let mode = send(&mut file,&mut socket,len,limit,|done,_|{ assert!(done>=progress && done<=len); progress=done; }).unwrap();
        assert_eq!(progress,len);
        assert_eq!(file.stream_position().unwrap(),offset+len);
        assert_eq!(rx.join().unwrap(),data[offset as usize..(offset+len) as usize]);
        drop(file); std::fs::remove_file(path).unwrap();
        mode
    }
    #[test] fn native_or_safe_fallback_exact_range() {
        let mode = round_trip(0, 12345, CHUNK+777);
        #[cfg(any(target_os="linux",target_os="android",target_os="windows"))]
        assert_eq!(mode,Mode::Native, "Native API must work on this CI host");
    }
    #[test] fn limited_mode_uses_buffer() { assert_eq!(round_trip(1000, 19, 65537),Mode::Buffered); }
}

static FORCE_BUFFERED:std::sync::atomic::AtomicBool=std::sync::atomic::AtomicBool::new(false);
pub fn fallback_required()->bool{FORCE_BUFFERED.load(std::sync::atomic::Ordering::Relaxed)}
pub fn require_fallback(){FORCE_BUFFERED.store(true,std::sync::atomic::Ordering::Relaxed);}
