//! Stand-alone version of the service, for testing next to another one:
//! `offpixel-control [--port 9124] [--no-background]`. `OFFPIXEL_TVD_CONFIG` names another file for the settings.

fn main() -> std::io::Result<()> {
    let mut port = 9124;
    let mut background = true;
    let mut args = std::env::args().skip(1);
    while let Some(arg) = args.next() {
        match (arg.as_str(), args.len()) {
            ("--no-background", _) => background = false,
            ("--port", 1..) => {
                let value = args.next().unwrap_or_default();
                port = value.parse().map_err(|_| usage())?;
            }
            _ => return Err(usage()),
        }
    }
    offpixel_control::serve(port, background)
}

fn usage() -> std::io::Error {
    std::io::Error::new(
        std::io::ErrorKind::InvalidInput,
        "usage: offpixel-control [--port N] [--no-background]",
    )
}
