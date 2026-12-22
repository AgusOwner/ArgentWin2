//! Only the latest published version may run: an older one asks to update and
//! does not start.

use windows::{
    Win32::UI::WindowsAndMessaging::{
        IDYES, MB_ICONINFORMATION, MB_SETFOREGROUND, MB_TOPMOST, MB_YESNO, MessageBoxW,
    },
    core::{HSTRING, w},
};

const REPOSITORY: &str = "AgusOwner/ArgentWin2";

/// Whether the shell may start. With a newer version out, offers to install
/// it and returns `false` either way.
pub fn require() -> bool {
    let current = env!("CARGO_PKG_VERSION");
    let Some(latest) = argentwin_shell::plugins::newer_release(REPOSITORY, current) else {
        return true;
    };
    let message = HSTRING::from(format!(
        "Hay una versión nueva de ArgentWin ({latest}) y la tuya ({current}) ya no se puede usar.\n\n¿Actualizar ahora? Se descarga sola y ArgentWin se abre al terminar."
    ));
    // SAFETY: The strings outlive the call.
    let answer = unsafe {
        MessageBoxW(
            None,
            &message,
            w!("ArgentWin - Actualización"),
            MB_YESNO | MB_ICONINFORMATION | MB_TOPMOST | MB_SETFOREGROUND,
        )
    };
    if answer == IDYES {
        // The Settings program downloads, checks the signature and installs.
        let settings = std::env::current_exe()
            .map(|exe| exe.with_file_name("argentwin-settings.exe"))
            .and_then(|exe| {
                std::process::Command::new(exe)
                    .arg("--install-update")
                    .spawn()
            });
        if let Err(error) = settings {
            argentwin_shell::log::line(&format!("could not update: {error}"));
        }
    }
    false
}
