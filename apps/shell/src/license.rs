//! The license gate: ArgentWin starts only with a license the Fast server
//! accepts. The key is remembered in the registry, encrypted for this user.

use std::{
    cell::Cell,
    env, fs,
    path::PathBuf,
    thread,
    time::{Duration, SystemTime, UNIX_EPOCH},
};

use argentwin_core::license::{self as fast, Rejected};
use serde_json::{Value, json};
use sha2::{Digest, Sha256};
use windows::{
    Win32::{
        Foundation::{HINSTANCE, HLOCAL, HWND, LPARAM, LRESULT, LocalFree, WPARAM},
        Graphics::Gdi::{COLOR_BTNFACE, CreateFontIndirectW, DeleteObject, HBRUSH, UpdateWindow},
        Networking::WinHttp::*,
        Security::Cryptography::{
            CRYPT_INTEGER_BLOB, CRYPTPROTECT_UI_FORBIDDEN, CryptProtectData, CryptUnprotectData,
        },
        System::{
            LibraryLoader::GetModuleHandleW,
            Registry::{
                HKEY_CURRENT_USER, HKEY_LOCAL_MACHINE, REG_BINARY, RRF_RT_REG_BINARY,
                RRF_RT_REG_SZ, RRF_SUBKEY_WOW6464KEY, RegGetValueW, RegSetKeyValueW,
            },
        },
        UI::{
            HiDpi::{GetDpiForSystem, SystemParametersInfoForDpi},
            Input::KeyboardAndMouse::SetFocus,
            WindowsAndMessaging::*,
        },
    },
    core::{HSTRING, PCWSTR, w},
};

/// Attempts to reach the server with a remembered key before asking: at
/// sign-in the network is often not up yet.
const ATTEMPTS: u32 = 5;
const MAX_ANSWER: usize = 64 * 1024;
const EDIT: usize = 100;

enum Failure {
    /// The server could not be reached.
    Offline,
    /// The message to show.
    Refused(String),
}

/// Whether the shell may start. Shows the license window when it needs to;
/// `false` means the user closed it.
pub fn require() -> bool {
    let saved = saved_key();
    let mut status = String::from("Escribe tu licencia para usar ArgentWin.");
    if let Some(key) = &saved {
        let mut result = check(key);
        for _ in 1..ATTEMPTS {
            if !matches!(result, Err(Failure::Offline)) {
                break;
            }
            thread::sleep(Duration::from_secs(3));
            result = check(key);
        }
        match result {
            Ok(()) => return true,
            Err(failure) => status = describe(failure),
        }
    }
    ask(saved.as_deref().unwrap_or_default(), &status).unwrap_or_else(|error| {
        argentwin_shell::log::line(&format!("license window: {error}"));
        false
    })
}

fn key_path() -> Option<PathBuf> {
    let folder = PathBuf::from(env::var_os("LOCALAPPDATA")?);
    Some(folder.join("ArgentWin").join("license.key"))
}

const STORE_KEY: PCWSTR = w!(r"Software\Argent\ArgentWin");
const STORE_VALUE: PCWSTR = w!("Activation");

/// The remembered key. One left in the old plain file is moved and deleted.
fn saved_key() -> Option<String> {
    if let Some(key) = stored_bytes().and_then(|sealed| dpapi(&sealed, false)) {
        return String::from_utf8(key).ok().filter(|key| !key.is_empty());
    }
    let old = fs::read_to_string(key_path()?).ok()?.trim().to_string();
    if old.is_empty() {
        return None;
    }
    remember(&old);
    Some(old)
}

fn stored_bytes() -> Option<Vec<u8>> {
    let mut data = [0u8; 2048];
    let mut size = data.len() as u32;
    // SAFETY: The buffer and its size in bytes are valid for the call.
    let status = unsafe {
        RegGetValueW(
            HKEY_CURRENT_USER,
            STORE_KEY,
            STORE_VALUE,
            RRF_RT_REG_BINARY,
            None,
            Some(data.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    status.is_ok().then(|| data[..size as usize].to_vec())
}

/// Encrypts (`seal`) or decrypts with Windows' data protection, which ties
/// the result to this user on this computer.
fn dpapi(input: &[u8], seal: bool) -> Option<Vec<u8>> {
    let source = CRYPT_INTEGER_BLOB {
        cbData: u32::try_from(input.len()).ok()?,
        pbData: input.as_ptr().cast_mut(),
    };
    let mut output = CRYPT_INTEGER_BLOB::default();
    // SAFETY: `source` outlives the call, which only reads it; `output` is
    // allocated by Windows and freed below, once copied.
    unsafe {
        if seal {
            CryptProtectData(
                &source,
                PCWSTR::null(),
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        } else {
            CryptUnprotectData(
                &source,
                None,
                None,
                None,
                None,
                CRYPTPROTECT_UI_FORBIDDEN,
                &mut output,
            )
        }
        .ok()?;
        let bytes = std::slice::from_raw_parts(output.pbData, output.cbData as usize).to_vec();
        LocalFree(Some(HLOCAL(output.pbData.cast())));
        Some(bytes)
    }
}

fn remember(key: &str) {
    let Some(sealed) = dpapi(key.as_bytes(), true) else {
        argentwin_shell::log::line("license not saved: encryption failed");
        return;
    };
    // SAFETY: The buffer and its length are valid for the call.
    let status = unsafe {
        RegSetKeyValueW(
            HKEY_CURRENT_USER,
            STORE_KEY,
            STORE_VALUE,
            REG_BINARY.0,
            Some(sealed.as_ptr().cast()),
            sealed.len() as u32,
        )
    };
    if status.is_err() {
        argentwin_shell::log::line("license not saved: registry");
        return;
    }
    if let Some(path) = key_path() {
        let _ = fs::remove_file(path);
    }
}

/// Opens a session, presents `key` and closes the session again.
fn check(key: &str) -> Result<(), Failure> {
    let hwid =
        hwid().ok_or_else(|| Failure::Refused("No se pudo identificar este equipo.".into()))?;
    let started = call(
        "init",
        json!({
            "owner_id": fast::OWNER_ID,
            "name": fast::APP_NAME,
            "version": fast::APP_VERSION,
            "hwid": hwid,
        }),
    )?;
    let session = started["session"].as_str().unwrap_or_default().to_string();
    let answer = call("license", json!({ "session": session, "license": key }))?;
    let subscription = answer["user"]["subscription"].as_str().unwrap_or_default();
    argentwin_shell::plan::set(argentwin_shell::plan::from_subscription(subscription));
    // So the application's limit of simultaneous sessions is not used up.
    let _ = call("logout", json!({ "session": session }));
    Ok(())
}

/// One request; its answer only if the signature, nonce and time are right.
fn call(endpoint: &str, mut body: Value) -> Result<Value, Failure> {
    let mut random = [0u8; 16];
    getrandom::fill(&mut random)
        .map_err(|_| Failure::Refused("No se pudo preparar la solicitud.".into()))?;
    let nonce: String = random.iter().map(|byte| format!("{byte:02x}")).collect();
    body["nonce"] = Value::from(nonce.as_str());
    let (status, signature, answer) = post(
        &format!("/api/client/{endpoint}"),
        body.to_string().as_bytes(),
    )
    .ok_or(Failure::Offline)?;
    if status != 200 {
        // Unsigned errors can only refuse, never accept.
        let message = serde_json::from_slice::<Value>(&answer)
            .ok()
            .and_then(|answer| answer["message"].as_str().map(str::to_string))
            .unwrap_or_else(|| format!("El servidor respondió con el error {status}."));
        return Err(Failure::Refused(message));
    }
    let now = SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |since| since.as_secs());
    fast::verify(&answer, &signature, fast::PUBLIC_KEY, &nonce, now).map_err(|rejected| {
        Failure::Refused(match rejected {
            Rejected::Signature => "La respuesta del servidor no es auténtica.".into(),
            Rejected::Stale => "Revisa la fecha y la hora de tu equipo.".into(),
            Rejected::Denied(message) => message,
        })
    })
}

fn describe(failure: Failure) -> String {
    let message = match failure {
        Failure::Offline => return "No hay conexión con el servidor de licencias.".into(),
        Failure::Refused(message) => message,
    };
    match message.as_str() {
        "Invalid or already used license" => "La licencia no es válida o ya se usó.".into(),
        "HWID mismatch" => "La licencia está vinculada a otro equipo.".into(),
        "Subscription expired" => "Tu licencia venció.".into(),
        "Subscription paused" => "Tu licencia está en pausa.".into(),
        "Blacklisted" => "Este equipo está bloqueado.".into(),
        "Application is disabled" => "ArgentWin está desactivado por ahora.".into(),
        _ if message.starts_with("Update required") => {
            "Esta versión ya no es válida. Pide la nueva en nuestro Discord.".into()
        }
        _ => message,
    }
}

/// A stable identifier of this Windows installation, hashed.
fn hwid() -> Option<String> {
    let mut value = [0u16; 128];
    let mut size = std::mem::size_of_val(&value) as u32;
    // SAFETY: The buffer and its size in bytes are valid for the call.
    let status = unsafe {
        RegGetValueW(
            HKEY_LOCAL_MACHINE,
            w!(r"SOFTWARE\Microsoft\Cryptography"),
            w!("MachineGuid"),
            RRF_RT_REG_SZ | RRF_SUBKEY_WOW6464KEY,
            None,
            Some(value.as_mut_ptr().cast()),
            Some(&mut size),
        )
    };
    if status.is_err() {
        return None;
    }
    let guid = String::from_utf16_lossy(&value);
    let hash = Sha256::digest(guid.trim_end_matches('\0').as_bytes());
    let hex: String = hash
        .iter()
        .take(20)
        .map(|byte| format!("{byte:02x}"))
        .collect();
    Some(format!("HW-{hex}"))
}

struct Handle(*mut std::ffi::c_void);

impl Handle {
    fn new(handle: *mut std::ffi::c_void) -> Option<Self> {
        (!handle.is_null()).then_some(Self(handle))
    }
}

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: A WinHTTP handle this value owns, closed once.
        unsafe {
            let _ = WinHttpCloseHandle(self.0);
        }
    }
}

/// An HTTPS POST of JSON: status, `X-Signature` and body; `None` on a
/// transport failure.
fn post(path: &str, body: &[u8]) -> Option<(u32, String, Vec<u8>)> {
    // SAFETY: Plain WinHTTP calls on handles owned by this function; each
    // buffer outlives the call that uses it.
    unsafe {
        let session = Handle::new(WinHttpOpen(
            w!("ArgentWin"),
            WINHTTP_ACCESS_TYPE_AUTOMATIC_PROXY,
            PCWSTR::null(),
            PCWSTR::null(),
            0,
        ))?;
        WinHttpSetTimeouts(session.0, 8000, 8000, 8000, 8000).ok()?;
        let host = HSTRING::from(fast::HOST);
        let connection = Handle::new(WinHttpConnect(
            session.0,
            &host,
            INTERNET_DEFAULT_HTTPS_PORT,
            0,
        ))?;
        let object = HSTRING::from(path);
        let request = Handle::new(WinHttpOpenRequest(
            connection.0,
            w!("POST"),
            &object,
            PCWSTR::null(),
            PCWSTR::null(),
            std::ptr::null(),
            WINHTTP_FLAG_SECURE,
        ))?;
        let headers: Vec<u16> = "Content-Type: application/json".encode_utf16().collect();
        let length = u32::try_from(body.len()).ok()?;
        WinHttpSendRequest(
            request.0,
            Some(&headers),
            Some(body.as_ptr().cast()),
            length,
            length,
            0,
        )
        .ok()?;
        WinHttpReceiveResponse(request.0, std::ptr::null_mut()).ok()?;

        let mut status = 0u32;
        let mut size = std::mem::size_of::<u32>() as u32;
        WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_STATUS_CODE | WINHTTP_QUERY_FLAG_NUMBER,
            PCWSTR::null(),
            Some((&raw mut status).cast()),
            &raw mut size,
            std::ptr::null_mut(),
        )
        .ok()?;

        let mut signature = [0u16; 160];
        let mut size = std::mem::size_of_val(&signature) as u32;
        let signed = WinHttpQueryHeaders(
            request.0,
            WINHTTP_QUERY_CUSTOM,
            w!("X-Signature"),
            Some(signature.as_mut_ptr().cast()),
            &raw mut size,
            std::ptr::null_mut(),
        )
        .is_ok();
        let signature = if signed {
            String::from_utf16_lossy(&signature[..size as usize / 2])
        } else {
            String::new()
        };

        let mut answer = Vec::new();
        let mut chunk = [0u8; 4096];
        loop {
            let mut read = 0u32;
            WinHttpReadData(
                request.0,
                chunk.as_mut_ptr().cast(),
                chunk.len() as u32,
                &raw mut read,
            )
            .ok()?;
            if read == 0 {
                break;
            }
            answer.extend_from_slice(&chunk[..read as usize]);
            if answer.len() > MAX_ANSWER {
                return None;
            }
        }
        Some((status, signature, answer))
    }
}

thread_local! {
    /// The button pressed in the license window (`IDOK` or `IDCANCEL`).
    static PRESSED: Cell<Option<i32>> = const { Cell::new(None) };
}

unsafe extern "system" fn window_proc(
    window: HWND,
    message: u32,
    wparam: WPARAM,
    lparam: LPARAM,
) -> LRESULT {
    match message {
        WM_COMMAND => {
            let id = (wparam.0 & 0xffff) as i32;
            if id == IDOK.0 || id == IDCANCEL.0 {
                PRESSED.set(Some(id));
            }
            LRESULT(0)
        }
        WM_CLOSE => {
            PRESSED.set(Some(IDCANCEL.0));
            LRESULT(0)
        }
        // SAFETY: The default handling of this window's own message.
        _ => unsafe { DefWindowProcW(window, message, wparam, lparam) },
    }
}

/// The license window. `true` once a key is accepted.
fn ask(key: &str, status: &str) -> windows::core::Result<bool> {
    // SAFETY: Creates and destroys this thread's own window and font; the
    // strings and structures passed outlive their calls.
    unsafe {
        let instance = HINSTANCE::from(GetModuleHandleW(None)?);
        let class = w!("ArgentWin.License");
        RegisterClassW(&WNDCLASSW {
            lpfnWndProc: Some(window_proc),
            hInstance: instance,
            lpszClassName: class,
            hCursor: LoadCursorW(None, IDC_ARROW)?,
            hbrBackground: HBRUSH((COLOR_BTNFACE.0 + 1) as usize as *mut _),
            ..Default::default()
        });

        let dpi = GetDpiForSystem();
        let px = |value: i32| value * dpi as i32 / 96;
        let (width, height) = (px(420), px(200));
        let window = CreateWindowExW(
            WS_EX_TOPMOST,
            class,
            w!("ArgentWin - Licencia"),
            WS_CAPTION | WS_SYSMENU,
            (GetSystemMetrics(SM_CXSCREEN) - width) / 2,
            (GetSystemMetrics(SM_CYSCREEN) - height) / 2,
            width,
            height,
            None,
            None,
            Some(instance),
            None,
        )?;

        let mut metrics = NONCLIENTMETRICSW {
            cbSize: std::mem::size_of::<NONCLIENTMETRICSW>() as u32,
            ..Default::default()
        };
        SystemParametersInfoForDpi(
            SPI_GETNONCLIENTMETRICS.0,
            metrics.cbSize,
            Some((&raw mut metrics).cast()),
            0,
            dpi,
        )?;
        let font = CreateFontIndirectW(&metrics.lfMessageFont);

        let child = |class: PCWSTR,
                     text: &str,
                     style: u32,
                     [x, y, w, h]: [i32; 4],
                     id: usize|
         -> windows::core::Result<HWND> {
            let child = CreateWindowExW(
                if id == EDIT {
                    WS_EX_CLIENTEDGE
                } else {
                    WINDOW_EX_STYLE(0)
                },
                class,
                &HSTRING::from(text),
                WS_CHILD | WS_VISIBLE | WINDOW_STYLE(style),
                px(x),
                px(y),
                px(w),
                px(h),
                Some(window),
                Some(HMENU(id as *mut _)),
                Some(instance),
                None,
            )?;
            SendMessageW(
                child,
                WM_SETFONT,
                Some(WPARAM(font.0 as usize)),
                Some(LPARAM(1)),
            );
            Ok(child)
        };
        let label = child(w!("STATIC"), status, 0, [20, 16, 364, 40], 101)?;
        let edit = child(
            w!("EDIT"),
            key,
            WS_TABSTOP.0 | ES_AUTOHSCROLL as u32,
            [20, 64, 364, 26],
            EDIT,
        )?;
        child(
            w!("BUTTON"),
            "Activar",
            WS_TABSTOP.0 | BS_DEFPUSHBUTTON as u32,
            [184, 112, 96, 30],
            IDOK.0 as usize,
        )?;
        child(
            w!("BUTTON"),
            "Salir",
            WS_TABSTOP.0,
            [288, 112, 96, 30],
            IDCANCEL.0 as usize,
        )?;

        let _ = ShowWindow(window, SW_SHOW);
        let _ = UpdateWindow(window);
        let _ = SetForegroundWindow(window);
        let _ = SetFocus(Some(edit));

        PRESSED.set(None);
        let mut message = MSG::default();
        let mut accepted = false;
        while GetMessageW(&mut message, None, 0, 0).0 > 0 {
            if !IsDialogMessageW(window, &message).as_bool() {
                let _ = TranslateMessage(&message);
                DispatchMessageW(&message);
            }
            match PRESSED.take() {
                Some(id) if id == IDCANCEL.0 => break,
                Some(_) => {
                    let mut text = [0u16; 128];
                    let length = GetWindowTextW(edit, &mut text).max(0) as usize;
                    let key = String::from_utf16_lossy(&text[..length]).trim().to_string();
                    if key.is_empty() {
                        continue;
                    }
                    SetWindowTextW(label, w!("Comprobando la licencia..."))?;
                    let _ = UpdateWindow(label);
                    match check(&key) {
                        Ok(()) => {
                            remember(&key);
                            accepted = true;
                            break;
                        }
                        Err(failure) => {
                            SetWindowTextW(label, &HSTRING::from(describe(failure)))?;
                        }
                    }
                }
                None => {}
            }
        }
        DestroyWindow(window)?;
        let _ = DeleteObject(font.into());
        Ok(accepted)
    }
}
