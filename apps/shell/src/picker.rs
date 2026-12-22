//! Windows' own file picker, for choosing a program or shortcut to pin to
//! the bar (a game's launcher, a script).

use windows::{
    Win32::{
        Foundation::HWND,
        System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance, CoTaskMemFree},
        UI::Shell::{
            Common::COMDLG_FILTERSPEC, FILEOPENDIALOGOPTIONS, FOS_FILEMUSTEXIST,
            FOS_FORCEFILESYSTEM, FOS_NODEREFERENCELINKS, FOS_PICKFOLDERS, FileOpenDialog,
            IFileOpenDialog, SIGDN_FILESYSPATH,
        },
    },
    core::{HSTRING, PCWSTR, w},
};

/// Asks for a program or shortcut (`.exe`, `.lnk`, `.url`, `.bat`, `.cmd`)
/// and returns its path, or `None` when cancelled. A shortcut is returned
/// as itself, not what it points to, so its own icon and arguments are
/// kept. Blocks until the picker closes; needs COM on this thread.
pub fn program(owner: HWND, title: &str) -> Option<String> {
    pick(
        owner,
        title,
        w!("Programs and shortcuts"),
        w!("*.exe;*.lnk;*.url;*.bat;*.cmd"),
    )
}

/// Asks for a GIF or a video (an animated wallpaper) and returns its path,
/// or `None` when cancelled. Blocks until the picker closes; needs COM.
pub fn animation(owner: HWND, title: &str) -> Option<String> {
    pick(
        owner,
        title,
        w!("GIF and video"),
        w!("*.gif;*.mp4;*.m4v;*.webm;*.mkv;*.mov;*.wmv;*.avi"),
    )
}

/// Asks for a folder and returns its path, or `None` when cancelled. Blocks
/// until the picker closes; needs COM.
pub fn folder(owner: HWND, title: &str) -> Option<String> {
    // SAFETY: A COM call on this (COM) thread.
    let dialog: IFileOpenDialog =
        unsafe { CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER) }.ok()?;
    show(&dialog, owner, title, FOS_PICKFOLDERS)
}

fn pick(owner: HWND, title: &str, kind: PCWSTR, spec: PCWSTR) -> Option<String> {
    // SAFETY: COM calls on this (COM) thread; the filter's strings are
    // constants.
    unsafe {
        let dialog: IFileOpenDialog =
            CoCreateInstance(&FileOpenDialog, None, CLSCTX_INPROC_SERVER).ok()?;
        let filters = [COMDLG_FILTERSPEC {
            pszName: kind,
            pszSpec: spec,
        }];
        dialog.SetFileTypes(&filters).ok()?;
        show(&dialog, owner, title, FOS_FILEMUSTEXIST)
    }
}

/// Shows `dialog` and returns the path chosen.
fn show(
    dialog: &IFileOpenDialog,
    owner: HWND,
    title: &str,
    extra: FILEOPENDIALOGOPTIONS,
) -> Option<String> {
    let title = HSTRING::from(title);
    // SAFETY: COM calls on this (COM) thread; the title outlives them and
    // the returned path is freed with CoTaskMemFree.
    unsafe {
        let options = dialog.GetOptions().ok()?;
        dialog
            .SetOptions(options | extra | FOS_FORCEFILESYSTEM | FOS_NODEREFERENCELINKS)
            .ok()?;
        dialog.SetTitle(PCWSTR(title.as_ptr())).ok()?;
        dialog.Show(Some(owner)).ok()?;
        let item = dialog.GetResult().ok()?;
        let name = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
        let path = name.to_string().ok();
        CoTaskMemFree(Some(name.0 as _));
        path.filter(|p| !p.is_empty())
    }
}
