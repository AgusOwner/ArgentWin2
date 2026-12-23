//! The Plugins page: the companion programs that the launcher
//! opens too (see `argentwin_shell::plugins`).

use argentwin_shell::{
    plugins::{self, Plugin},
    shell_link,
};

async fn work<R: Send + 'static>(
    f: impl FnOnce() -> Result<R, String> + Send + 'static,
) -> Result<R, String> {
    tauri::async_runtime::spawn_blocking(f)
        .await
        .map_err(|e| e.to_string())?
}

/// The launcher lists what is installed: tell it that changed.
fn tell_shell() {
    let _ = shell_link::send("apps reload");
}

#[tauri::command]
pub async fn list_plugins() -> Result<Vec<Plugin>, String> {
    work(|| Ok(plugins::list())).await
}

#[tauri::command]
pub async fn refresh_plugins() -> Result<Vec<Plugin>, String> {
    work(plugins::refresh).await
}

#[tauri::command]
pub async fn add_plugin_repository(repository: String) -> Result<Plugin, String> {
    work(move || plugins::add_repository(&repository)).await
}

/// What the license includes (see `argentwin_shell::plan`).
#[tauri::command]
pub fn license_plan() -> u32 {
    argentwin_shell::plan::get()
}

#[tauri::command]
pub async fn install_plugin(id: String) -> Result<Plugin, String> {
    work(move || {
        // ArgentFast, the only downloadable one, comes with plan 2.
        if argentwin_shell::plan::get() < 2 {
            return Err("locked".into());
        }
        let plugin = plugins::install(&id)?;
        tell_shell();
        Ok(plugin)
    })
    .await
}

#[tauri::command]
pub async fn install_optimizer() -> Result<(), String> {
    work(|| {
        if argentwin_shell::plan::get() < 3 {
            return Err("locked".into());
        }
        plugins::install_optimizer()
    })
    .await
}

#[tauri::command]
pub fn wallpaper_installed() -> bool {
    plugins::wallpaper_installed()
}

/// Every plan includes it.
#[tauri::command]
pub async fn wallpaper_app() -> Result<(), String> {
    work(plugins::wallpaper).await
}

#[tauri::command]
pub async fn open_plugin(id: String) -> Result<(), String> {
    work(move || plugins::open(&id)).await
}
