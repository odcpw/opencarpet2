//! Locate the private interpreter relative to the application, preserving CLI paths.
#![forbid(unsafe_code)]
#![cfg_attr(windows, windows_subsystem = "windows")]
#[cfg(unix)]
use std::os::unix::process::CommandExt;
#[cfg(windows)]
use std::os::windows::process::CommandExt;
use std::{env, io, process::Command};

fn main() -> io::Result<()> {
    let executable = env::current_exe()?;
    let root = executable.parent().expect("executable directory");
    #[cfg(target_os = "macos")]
    let root = root.parent().expect("bundle contents").join("Resources");
    let runtime = root.join("runtime");
    #[cfg(windows)]
    let (python, tcl, tk) = ("python.exe", "tcl/tcl8.6", "tcl/tk8.6");
    #[cfg(unix)]
    let (python, tcl, tk) = ("bin/python3", "lib/tcl9.0", "lib/tk9.0");
    let mut player = Command::new(runtime.join(python));
    player
        .env("TCL_LIBRARY", runtime.join(tcl))
        .env("TK_LIBRARY", runtime.join(tk))
        .args(["-IB", "-X", "utf8"])
        .arg(root.join("tools/launcher/launcher.py"))
        .args(env::args_os().skip(1));
    #[cfg(unix)]
    return Err(player.exec());
    #[cfg(windows)]
    {
        const CREATE_NO_WINDOW: u32 = 0x0800_0000;
        if env::args_os().len() == 1 {
            // Explorer does not supply usable console handles to a GUI process.
            use std::process::Stdio;
            player
                .stdin(Stdio::null())
                .stdout(Stdio::null())
                .stderr(Stdio::null());
        }
        let result = player.creation_flags(CREATE_NO_WINDOW).status()?;
        std::process::exit(result.code().unwrap_or(1));
    }
}
