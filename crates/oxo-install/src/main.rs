//! Command line version of the installer, for those who prefer a terminal to the Mac app.

use oxo_install::{data_dir, find, inspect, packages, Access, Event, Installer, Options};
use std::io::Write;
use std::net::Ipv4Addr;
use std::process::ExitCode;

const USAGE: &str = "usage:
  oxo-install find                    TVs on this network
  oxo-install status <ip>             how far a TV is
  oxo-install install <ip> <package>  install oxolight-tv.tar.gz, rooting the TV first if needed
  oxo-install logo <ip> [picture.png] show this picture at startup, or the Oxolight logo again
  oxo-install uninstall <ip>          bring LG's home screen back";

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
        ["status", ip] => address(ip)
            .and_then(|ip| inspect(ip, &data_dir()))
            .map(|tv| println!("{tv:#?}")),
        ["install", ip, package] => address(ip).and_then(|ip| install(ip, package)),
        ["logo", ip, ref png @ ..] if png.len() < 2 => address(ip).and_then(|ip| {
            let png = png.first().map(std::fs::read).transpose();
            let png = png.map_err(|e| e.to_string())?;
            let tv = inspect(ip, &data_dir())?;
            installer("").startup_logo(&tv, png.as_deref())
        }),
        ["uninstall", ip] => address(ip).and_then(|ip| {
            let tv = inspect(ip, &data_dir())?;
            installer("").uninstall(&tv)
        }),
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

fn installer(package: &str) -> Installer<'static> {
    Installer {
        dir: data_dir(),
        payload: package.into(),
        emit: &|event| match event {
            Event::Step(step) => println!("== {step:?}"),
            Event::Ask("") => {}
            Event::Ask(text) => println!(">> {text}"),
            Event::Log(line) => println!("   {line}"),
        },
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
