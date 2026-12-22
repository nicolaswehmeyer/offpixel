//! Command line version of the installer, for those who prefer a terminal to the Mac app.

use offpixel_install::wallpapers::Own;
use offpixel_install::{
    data_dir, find, inspect, packages, support, Access, Event, Installer, Options, Support, Tv,
};
use std::io::Write;
use std::net::Ipv4Addr;
use std::path::Path;
use std::process::{Command, ExitCode};

const USAGE: &str = "usage:
  offpixel-install find                    TVs on this network
  offpixel-install status <ip>             how far a TV is
  offpixel-install install <ip> <package>  install offpixel-tv.tar.gz, rooting the TV first if needed
  offpixel-install logo <ip> [picture.png] show this picture at startup, or the Offpixel logo again
  offpixel-install wallpapers <ip>         list the videos on the TV
  offpixel-install add-pack <ip>           fetch six videos made from NASA footage and add them
  offpixel-install add-video <ip> <video.mp4> <first-frame.jpg>
  offpixel-install add-photo <ip> <picture.jpg>      best in 16:9
  offpixel-install remove-video <ip> <id>
  offpixel-install uninstall <ip>          bring LG's home screen back";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let done = match args[..] {
        ["find"] => {
            let tvs = find::find();
            for (ip, version) in &tvs {
                println!("{ip}  webOS {version}");
            }
            if tvs.is_empty() {
                Err("No LG TV found. It has to be on and in the same network.".into())
            } else {
                Ok(())
            }
        }
        ["status", ip] => tv(ip).map(|tv| println!("{tv:#?}")),
        ["install", ip, package] => address(ip).and_then(|ip| install(ip, package)),
        ["logo", ip, ref png @ ..] if png.len() < 2 => address(ip).and_then(|ip| {
            let png = png.first().map(std::fs::read).transpose();
            let png = png.map_err(|e| e.to_string())?;
            let tv = inspect(ip, &data_dir())?;
            installer("").startup_logo(&tv, png.as_deref())
        }),
        ["wallpapers", ip] => tv(ip).and_then(|tv| {
            let stored = installer("").wallpapers(&tv)?;
            for clip in &stored.clips {
                println!("{}  {}", clip.id, clip.name);
            }
            println!("{} MB free", stored.free_mb);
            Ok(())
        }),
        ["add-pack", ip] => tv(ip).and_then(|tv| installer("").add_pack(&tv)),
        ["add-video", ip, video, still] => tv(ip).and_then(|tv| add(&tv, Some(video), still)),
        ["add-photo", ip, photo] => tv(ip).and_then(|tv| add(&tv, None, photo)),
        ["remove-video", ip, id] => tv(ip).and_then(|tv| installer("").remove_wallpaper(&tv, id)),
        ["uninstall", ip] => tv(ip).and_then(|tv| installer("").uninstall(&tv)),
        _ => Err(USAGE.into()),
    };
    match done {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("{e}");
            ExitCode::FAILURE
        }
    }
}

fn address(ip: &str) -> Result<Ipv4Addr, String> {
    ip.parse().map_err(|_| format!("not an address: {ip}"))
}

fn tv(ip: &str) -> Result<Tv, String> {
    inspect(address(ip)?, &data_dir())
}

fn add(tv: &Tv, video: Option<&str>, still: &str) -> Result<(), String> {
    let video = video.map(Path::new);
    let named = video.unwrap_or(Path::new(still));
    let name = named.file_stem().unwrap_or_default().to_string_lossy();
    installer("").add_own(
        tv,
        &Own {
            name: &name,
            video,
            still: &scaled(still, 1920, 1080)?,
            thumb: &scaled(still, 570, 320)?,
        },
    )
}

/// A JPEG of this size, made by macOS.
fn scaled(picture: &str, width: u32, height: u32) -> Result<Vec<u8>, String> {
    let out = std::env::temp_dir().join(format!("offpixel-{}.jpg", std::process::id()));
    let (w, h) = (width.to_string(), height.to_string());
    let done = Command::new("/usr/bin/sips")
        .args(["-s", "format", "jpeg", "-z", &h, &w, picture, "--out"])
        .arg(&out)
        .output()
        .map_err(|e| e.to_string())?;
    let bytes = std::fs::read(&out).map_err(|_| format!("cannot read {picture}"));
    let _ = std::fs::remove_file(&out);
    if done.status.success() {
        bytes
    } else {
        Err(format!("cannot read {picture}"))
    }
}

fn installer(package: &str) -> Installer<'static> {
    Installer {
        dir: data_dir(),
        payload: package.into(),
        emit: &|event| match event {
            Event::Step(step) => println!("== {step:?}"),
            Event::Ask("") => {}
            Event::Ask(text) => println!(">> {text}"),
            Event::Log(line) => println!("   {line}"),
            Event::Progress(p) => eprint!("\r   {p} %{}", if p == 100 { "\n" } else { "" }),
        },
        refused: &|| false, // Ctrl-C does it here
    }
}

fn install(ip: Ipv4Addr, package: &str) -> Result<(), String> {
    let tv = inspect(ip, &data_dir())?;
    if tv.access == Access::Stock {
        println!("This TV has to be rooted first. That needs software by others:\n");
        for p in packages::needed() {
            println!(
                "  {} {} by {}, {}\n    {}\n    {}",
                p.name, p.version, p.author, p.licence, p.purpose, p.home
            );
        }
        if support(&tv.version) == Support::MaybeClosed {
            println!(
                "\nWith webOS {} it depends on the firmware: LG closed the gap in recent updates. You can try.",
                tv.version
            );
        }
        print!("\nDownload and use it on your own TV? [y/N] ");
        let _ = std::io::stdout().flush();
        let mut answer = String::new();
        let _ = std::io::stdin().read_line(&mut answer);
        if !answer.trim().eq_ignore_ascii_case("y") {
            return Err("Nothing was changed.".into());
        }
    }
    installer(package).install(
        &tv,
        &Options {
            block_updates: true,
        },
    )
}
