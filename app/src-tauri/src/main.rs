//! The Mac app: a window around `offpixel-install`. Everything that touches the TV happens there.

mod update;

use offpixel_install::wallpapers::Own;
use offpixel_install::{
    data_dir, find, inspect, packages, support, Access, Event, Installer, Options,
};
use serde::Serialize;
use std::net::Ipv4Addr;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use tauri::{AppHandle, Emitter, Manager};

/// One TV, one job at a time.
static BUSY: AtomicBool = AtomicBool::new(false);
/// The user has seen the TV refuse.
static REFUSED: AtomicBool = AtomicBool::new(false);

#[derive(Serialize)]
struct Found {
    ip: Ipv4Addr,
    version: String,
}

#[derive(Serialize)]
struct Tv {
    ip: Ipv4Addr,
    version: String,
    support: String,
    access: String,
    model: Option<String>,
    installed: Option<String>,
    /// This app brings something newer than what the TV has.
    outdated: bool,
}

#[derive(Serialize)]
struct Package {
    name: &'static str,
    version: &'static str,
    author: &'static str,
    licence: &'static str,
    purpose: &'static str,
    home: &'static str,
}

#[derive(Clone, Serialize)]
#[serde(tag = "kind", content = "text", rename_all = "lowercase")]
enum Progress {
    Step(String),
    Ask(&'static str),
    Log(String),
    Percent(u32),
}

/// Everything here waits for the network, so it runs beside the window's thread.
async fn beside<T: Send + 'static>(
    work: impl FnOnce() -> Result<T, String> + Send + 'static,
) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(work)
        .await
        .map_err(|e| e.to_string())?
}

#[tauri::command]
async fn find_tvs() -> Result<Vec<Found>, String> {
    beside(|| {
        let found = find::find().into_iter();
        Ok(found.map(|(ip, version)| Found { ip, version }).collect())
    })
    .await
}

#[tauri::command]
async fn look_at(ip: Ipv4Addr) -> Result<Tv, String> {
    beside(move || {
        let tv = inspect(ip, &data_dir())?;
        Ok(Tv {
            ip,
            support: format!("{:?}", support(&tv.version)),
            access: format!("{:?}", tv.access),
            version: tv.version,
            model: tv.model,
            outdated: tv
                .installed
                .as_ref()
                .is_some_and(|v| update::is_newer(update::VERSION, v)),
            installed: tv.installed,
        })
    })
    .await
}

/// The TV shows an error instead of the question about restarting.
#[tauri::command]
fn tv_refused() {
    REFUSED.store(true, Ordering::SeqCst);
}

/// The software by others that this TV and this Mac need; nothing for a TV that is rooted already.
#[tauri::command]
async fn needed_packages(stock: bool) -> Result<Vec<Package>, String> {
    beside(move || {
        let all = if stock {
            packages::needed()
        } else {
            Vec::new()
        };
        let show = |p: packages::Package| Package {
            name: p.name,
            version: p.version,
            author: p.author,
            licence: p.licence,
            purpose: p.purpose,
            home: p.home,
        };
        Ok(all.into_iter().map(show).collect())
    })
    .await
}

fn with_installer<T>(
    app: &AppHandle,
    work: impl FnOnce(&Installer) -> Result<T, String>,
) -> Result<T, String> {
    if BUSY.swap(true, Ordering::SeqCst) {
        return Err("Already at work.".into());
    }
    REFUSED.store(false, Ordering::SeqCst);
    let emit = |event: Event| {
        let progress = match event {
            Event::Step(step) => Progress::Step(format!("{step:?}")),
            Event::Ask(text) => Progress::Ask(text),
            Event::Log(line) => Progress::Log(line),
            Event::Progress(percent) => Progress::Percent(percent),
        };
        let _ = app.emit("progress", progress);
    };
    let payload = app
        .path()
        .resource_dir()
        .map(|dir| dir.join("offpixel-tv.tar.gz"))
        .unwrap_or_else(|_| PathBuf::new());
    let done = work(&Installer {
        dir: data_dir(),
        payload,
        emit: &emit,
        refused: &|| REFUSED.load(Ordering::SeqCst),
    });
    BUSY.store(false, Ordering::SeqCst);
    done
}

#[tauri::command]
async fn patch(
    app: AppHandle,
    ip: Ipv4Addr,
    block_updates: bool,
    agreed: bool,
) -> Result<(), String> {
    beside(move || {
        with_installer(&app, |installer| {
            let tv = inspect(ip, &installer.dir)?;
            if tv.access == Access::Stock && !agreed {
                return Err("Rooting needs your consent to the packages by others.".into());
            }
            installer.install(&tv, &Options { block_updates })
        })
    })
    .await
}

#[tauri::command]
async fn remove(app: AppHandle, ip: Ipv4Addr) -> Result<(), String> {
    beside(move || {
        with_installer(&app, |installer| {
            let tv = inspect(ip, &installer.dir)?;
            installer.uninstall(&tv)
        })
    })
    .await
}

#[derive(Serialize)]
struct Clip {
    id: String,
    name: String,
}

#[derive(Serialize)]
struct Wallpapers {
    clips: Vec<Clip>,
    free_mb: u64,
}

#[tauri::command]
async fn wallpapers(app: AppHandle, ip: Ipv4Addr) -> Result<Wallpapers, String> {
    beside(move || {
        with_installer(&app, |installer| {
            let stored = installer.wallpapers(&inspect(ip, &installer.dir)?)?;
            let clips = stored.clips.into_iter();
            Ok(Wallpapers {
                clips: clips
                    .map(|c| Clip {
                        id: c.id,
                        name: c.name,
                    })
                    .collect(),
                free_mb: stored.free_mb,
            })
        })
    })
    .await
}

#[tauri::command]
async fn add_wallpaper_pack(app: AppHandle, ip: Ipv4Addr) -> Result<(), String> {
    beside(move || {
        with_installer(&app, |installer| {
            installer.add_pack(&inspect(ip, &installer.dir)?)
        })
    })
    .await
}

#[tauri::command]
async fn remove_wallpaper(app: AppHandle, ip: Ipv4Addr, id: String) -> Result<(), String> {
    beside(move || {
        with_installer(&app, |installer| {
            installer.remove_wallpaper(&inspect(ip, &installer.dir)?, &id)
        })
    })
    .await
}

/// The video chosen in the window arrives here in pieces: raw bytes, with their place in a header.
fn upload() -> PathBuf {
    data_dir().join("upload.mp4")
}

#[tauri::command]
async fn wallpaper_piece(request: tauri::ipc::Request<'_>) -> Result<(), String> {
    let first = request.headers().get("first").is_some_and(|v| v == "1");
    let tauri::ipc::InvokeBody::Raw(bytes) = request.body() else {
        return Err("raw bytes expected".into());
    };
    let bytes = bytes.clone();
    beside(move || {
        let _ = std::fs::create_dir_all(data_dir());
        let mut options = std::fs::OpenOptions::new();
        options
            .create(true)
            .write(true)
            .append(!first)
            .truncate(first);
        let mut file = options.open(upload()).map_err(|e| e.to_string())?;
        std::io::Write::write_all(&mut file, &bytes).map_err(|e| e.to_string())
    })
    .await
}

#[tauri::command]
async fn add_wallpaper(
    app: AppHandle,
    ip: Ipv4Addr,
    name: String,
    photo: bool,
    still: Vec<u8>,
    thumb: Vec<u8>,
) -> Result<(), String> {
    beside(move || {
        let video = upload();
        let done = with_installer(&app, |installer| {
            let own = Own {
                name: &name,
                video: (!photo).then_some(video.as_path()),
                still: &still,
                thumb: &thumb,
            };
            installer.add_own(&inspect(ip, &installer.dir)?, &own)
        });
        let _ = std::fs::remove_file(upload());
        done
    })
    .await
}

/// Bytes of a PNG, or nothing for the Offpixel logo.
#[tauri::command]
async fn startup_logo(app: AppHandle, ip: Ipv4Addr, png: Option<Vec<u8>>) -> Result<(), String> {
    beside(move || {
        with_installer(&app, |installer| {
            let tv = inspect(ip, &installer.dir)?;
            installer.startup_logo(&tv, png.as_deref())
        })
    })
    .await
}

#[tauri::command]
fn app_version() -> &'static str {
    update::VERSION
}

#[tauri::command]
async fn newer_version() -> Result<Option<String>, String> {
    beside(update::newer).await
}

/// Replace this app by a newer release and start that.
#[tauri::command]
async fn update_app(app: AppHandle, version: String) -> Result<(), String> {
    if BUSY.swap(true, Ordering::SeqCst) {
        return Err("Wait until the TV is done.".into());
    }
    let done = beside(move || update::install(&version, &data_dir())).await;
    BUSY.store(false, Ordering::SeqCst);
    update::restart(&done?);
    app.exit(0);
    Ok(())
}

/// Project pages only; the window itself never leaves the app.
#[tauri::command]
fn open_page(url: &str) -> Result<(), String> {
    if !url.starts_with("https://github.com/") {
        return Err("not a project page".into());
    }
    std::process::Command::new("/usr/bin/open")
        .arg(url)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn main() {
    tauri::Builder::default()
        .invoke_handler(tauri::generate_handler![
            find_tvs,
            look_at,
            needed_packages,
            tv_refused,
            patch,
            remove,
            startup_logo,
            wallpapers,
            add_wallpaper_pack,
            add_wallpaper,
            wallpaper_piece,
            remove_wallpaper,
            app_version,
            newer_version,
            update_app,
            open_page
        ])
        .run(tauri::generate_context!())
        .expect("the window could not be opened");
}
