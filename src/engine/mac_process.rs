use super::*;
use std::os::unix::ffi::OsStringExt;

pub(crate) fn listener_pid() -> Result<u32> {
    let out = Command::new("/usr/sbin/lsof")
        .args(["-nP", "-a", "-t", "-iTCP@127.0.0.1:18084", "-sTCP:LISTEN"])
        .output()?;
    let ids = String::from_utf8_lossy(&out.stdout);
    let mut ids = ids.split_ascii_whitespace();
    let pid = ids.next().context("Порт 18084")?.parse::<u32>()?;
    ensure!(pid > 1 && ids.next().is_none(), "Порт 18084 занят");
    Ok(pid)
}
fn identity(pid: u32) -> Result<(PathBuf, u64)> {
    ensure!(pid > 1 && pid <= i32::MAX as u32, "PID");
    let mut buf = vec![0u8; libc::PROC_PIDPATHINFO_MAXSIZE as usize];
    let mut info = std::mem::MaybeUninit::<libc::proc_bsdinfo>::uninit();
    let size = std::mem::size_of::<libc::proc_bsdinfo>() as i32;
    // Both libproc calls write only to their own sized buffers. Reject partial data.
    let len = unsafe { libc::proc_pidpath(pid as i32, buf.as_mut_ptr().cast(), buf.len() as u32) };
    ensure!(len > 0, "proc_pidpath");
    buf.truncate(len as usize);
    if buf.last() == Some(&0) {
        buf.pop();
    }
    let path = PathBuf::from(std::ffi::OsString::from_vec(buf));
    let bytes = unsafe {
        libc::proc_pidinfo(
            pid as i32,
            libc::PROC_PIDTBSDINFO,
            0,
            info.as_mut_ptr().cast(),
            size,
        )
    };
    ensure!(bytes == size, "proc_pidinfo");
    let info = unsafe { info.assume_init() };
    Ok((
        path,
        info.pbi_start_tvsec * 1_000_000 + info.pbi_start_tvusec,
    ))
}
impl Server {
    pub(crate) fn capture(pid: u32, launch: &Launch) -> Result<Self> {
        let (path, started) = identity(pid)?;
        let asset = super::super::artifacts(&launch.engine)?.remove(0);
        let exe = crate::mac::installed(&asset, "llama-server").context("llama.cpp")?;
        ensure!(
            path.canonicalize()? == exe.canonicalize()?,
            "Проверь путь llama-server"
        );
        Ok(Self {
            pid,
            path,
            started,
            launch: Some(launch.clone()),
        })
    }
    pub(crate) fn save(&self) -> Result<()> {
        write_atomic(&server_file(), &serde_json::to_vec(self)?)
    }
    fn validate(&self) -> Result<()> {
        let (path, start) = identity(self.pid)?;
        ensure!(
            start == self.started
                && path == self.path
                && path.file_name().is_some_and(|n| n == "llama-server")
                && path.canonicalize()?.starts_with(
                    crate::state_dir()
                        .with_file_name("runtime")
                        .canonicalize()?
                ),
            "Сервер уже сменился"
        );
        Ok(())
    }
    pub(crate) fn current() -> Option<Self> {
        let r: Self = serde_json::from_slice(&fs::read(server_file()).ok()?).ok()?;
        r.validate().ok()?;
        Some(r)
    }
    pub(crate) fn terminate(&self) -> Result<()> {
        if listening() {
            ensure!(
                listener_pid()? == self.pid,
                "Обнаружен другой процесс на порту 18084"
            );
        }
        self.validate()?;
        // Never send a signal to a process group, an unrelated listener or a reused PID.
        ensure!(
            unsafe { libc::kill(self.pid as i32, libc::SIGTERM) } == 0,
            "Остановка сервера"
        );
        for _ in 0..100 {
            if self.validate().is_err() {
                return Ok(());
            }
            std::thread::sleep(Duration::from_millis(100))
        }
        bail!("Сервер ещё останавливается")
    }
}
