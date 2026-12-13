//! Terminal tool for testing router adapters without the UI.
//!
//!   WARDENFI_PASS=... wardenfi-cli --user admin devices
//!   wardenfi-cli block aa:bb:cc:dd:ee:ff
//!   wardenfi-cli watch

use clap::{Parser, Subcommand, ValueEnum};
use router_core::session::{Credentials, Session};
use router_core::{Brand, Device};
use std::process::ExitCode;
use std::time::Duration;

#[derive(Parser)]
#[command(
    name = "wardenfi-cli",
    about = "See and control devices on your router"
)]
struct Cli {
    #[arg(long, value_enum, default_value = "huawei")]
    brand: BrandArg,
    #[arg(long, default_value = "http://192.168.100.1")]
    url: String,
    #[arg(long, default_value = "admin")]
    user: String,
    /// Admin password; better passed via the WARDENFI_PASS environment variable.
    #[arg(
        long,
        env = "WARDENFI_PASS",
        default_value = "admin",
        hide_env_values = true
    )]
    pass: String,
    #[command(subcommand)]
    command: Command,
}

#[derive(Clone, Copy, ValueEnum)]
enum BrandArg {
    Huawei,
}

impl From<BrandArg> for Brand {
    fn from(b: BrandArg) -> Self {
        match b {
            BrandArg::Huawei => Brand::Huawei,
        }
    }
}

#[derive(Subcommand)]
enum Command {
    /// Guess the router brand from its admin page.
    Detect,
    /// List connected devices, heaviest first.
    Devices,
    /// Refresh the device list every 2 seconds.
    Watch,
    Block {
        mac: String,
    },
    Unblock {
        mac: String,
    },
    /// Cap a device's speed in kbps; omit the value to remove the cap.
    Limit {
        mac: String,
        kbps: Option<u32>,
    },
}

#[tokio::main]
async fn main() -> ExitCode {
    let cli = Cli::parse();
    match run(cli).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(e) => {
            eprintln!("error: {e}");
            ExitCode::FAILURE
        }
    }
}

async fn run(cli: Cli) -> router_core::Result<()> {
    if let Command::Detect = cli.command {
        match router_core::detect::detect(&cli.url).await {
            Some(b) => println!("Detected: {b:?}"),
            None => println!("Could not recognise the router at {}", cli.url),
        }
        return Ok(());
    }

    let router = router_core::connect(cli.brand.into(), &cli.url);
    let session = Session::start(
        router,
        Credentials {
            username: cli.user,
            password: cli.pass,
        },
    )
    .await?;

    match cli.command {
        Command::Detect => unreachable!(),
        Command::Devices => print_devices(
            &session.devices().await?,
            session.router().capabilities().live_speed,
        ),
        Command::Watch => loop {
            let devices = session.devices().await?;
            print!("\x1B[2J\x1B[H"); // clear screen
            print_devices(&devices, session.router().capabilities().live_speed);
            tokio::time::sleep(Duration::from_secs(2)).await;
        },
        Command::Block { mac } => {
            session.set_blocked(&mac, true).await?;
            println!("Blocked {mac}");
        }
        Command::Unblock { mac } => {
            session.set_blocked(&mac, false).await?;
            println!("Unblocked {mac}");
        }
        Command::Limit { mac, kbps } => {
            session.set_speed_limit(&mac, kbps).await?;
            match kbps {
                Some(k) => println!("Limited {mac} to {k} kbps"),
                None => println!("Removed limit on {mac}"),
            }
        }
    }
    Ok(())
}

fn print_devices(devices: &[Device], live_speed: bool) {
    let mut devices = devices.to_vec();
    devices.sort_by(|a, b| {
        b.online
            .cmp(&a.online)
            .then(b.down_bytes_per_sec.cmp(&a.down_bytes_per_sec))
    });
    let rate = |r: u64| {
        if live_speed {
            router_core::human_rate(r)
        } else {
            "-".into()
        }
    };
    let total = |d: &Device| {
        if live_speed {
            router_core::human_bytes(d.down_total_bytes + d.up_total_bytes)
        } else {
            "-".into()
        }
    };
    println!(
        "{:<20} {:<17} {:<16} {:>11} {:>11} {:>10}  STATUS",
        "NAME", "MAC", "IP", "DOWN", "UP", "TOTAL"
    );
    for d in devices {
        let status = if d.blocked {
            "blocked".to_string()
        } else if let Some(k) = d.speed_limit_kbps {
            format!("limited {k} kbps")
        } else if d.online {
            "online".to_string()
        } else {
            "offline".to_string()
        };
        println!(
            "{:<20} {:<17} {:<16} {:>11} {:>11} {:>10}  {}",
            truncate(&d.name, 20),
            d.mac,
            d.ip.as_deref().unwrap_or("-"),
            rate(d.down_bytes_per_sec),
            rate(d.up_bytes_per_sec),
            total(&d),
            status
        );
    }
}

fn truncate(s: &str, n: usize) -> String {
    if s.chars().count() <= n {
        s.to_string()
    } else {
        s.chars().take(n - 1).chain(std::iter::once('…')).collect()
    }
}
