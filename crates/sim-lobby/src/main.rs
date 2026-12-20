#![forbid(unsafe_code)]
use sim_lobby::{LobbyConfig, LobbyServer};
use std::{env, io, process, thread, time::Duration};
fn number<T: std::str::FromStr>(flag: &str, value: &str) -> io::Result<T> {
    value.parse().map_err(|_| {
        io::Error::new(
            io::ErrorKind::InvalidInput,
            format!("invalid value for {flag}: {value}"),
        )
    })
}

fn run() -> io::Result<()> {
    let mut args = env::args().skip(1);
    let mut config = LobbyConfig::default();
    let mut supervised = false;
    let mut bind = "127.0.0.1:8080".to_owned();
    while let Some(arg) = args.next() {
        if arg == "--mc2-demo" {
            config.mc2_demo = true;
            continue;
        }
        if arg == "--gates-only" {
            config.gates_only = true;
            config.idle_ttl = Duration::from_secs(120);
            continue;
        }
        if arg == "--campaign-only" {
            config.campaign_only = true;
            continue;
        }
        if arg == "--supervised" {
            supervised = true;
            continue;
        }
        if arg == "--help" || arg == "-h" {
            println!("--mc2-demo  Serve multiplayer rooms with the five-mission demo installation");
            println!(
                "Usage: sim-lobby --bind <address:port> [--web-dir <path>] [--title <title>] [--public-url <url>] [--play-url <url>] [--feedback-dir <path>] [--stats-dir <DIR>] [--github-repo <owner/repo>] [--mc2-upstream <http://host:port>] [--invite-code <secret>] [--campaign-only] [--gates-only] [--supervised] [--mc2-pool-max <N>] [--mc2-pool-base-port <PORT>] [--mc2-idle-secs <SECS>] [--mc2-profile-root <DIR>] [--mc2-spawn-bin <BIN>] [--mc2-spawn-arg <ARG>]..."
            );
            return Ok(());
        }
        let value = args.next().ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidInput,
                format!("missing value for {arg}"),
            )
        })?;
        match arg.as_str() {
            "--bind" => bind = value,
            "--web-dir" => config.web_dir = Some(value.into()),
            "--title" => config.title = value,
            "--public-url" => config.public_url = Some(value),
            "--play-url" => config.play_url = Some(value),
            "--feedback-dir" => config.feedback_dir = value.into(),
            "--stats-dir" => config.stats_dir = value.into(),
            "--github-repo" => config.github_repo = Some(value),
            "--mc2-upstream" => config.mc2_upstream = Some(value),
            "--mc2-pool-max" => config.mc2_pool.max = number(&arg, &value)?,
            "--mc2-pool-base-port" => config.mc2_pool.base_port = number(&arg, &value)?,
            "--mc2-idle-secs" => {
                config.mc2_pool.idle_timeout = Duration::from_secs(number(&arg, &value)?);
            }
            "--mc2-profile-root" => config.mc2_pool.profile_root = value.into(),
            "--mc2-spawn-bin" => config.mc2_pool.spawn_bin = Some(value.into()),
            "--mc2-spawn-arg" => config.mc2_pool.spawn_args.push(value),
            "--invite-code" if !value.is_empty() => config.invite_code = Some(value),
            _ => {
                return Err(io::Error::new(
                    io::ErrorKind::InvalidInput,
                    format!("unknown option {arg}"),
                ));
            }
        }
    }
    if supervised {
        // The launcher keeps this pipe open throughout the session. Never put
        // the invitation in a URL, command line, log or bridge environment.
        let mut code = String::new();
        io::stdin().read_line(&mut code)?;
        let code = code.trim();
        if code.len() < 16
            || !code
                .bytes()
                .all(|c| c.is_ascii_alphanumeric() || b"-_".contains(&c))
        {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "missing or invalid invitation",
            ));
        }
        config.invite_code = Some(code.to_owned());
    }
    let server = LobbyServer::bind(&bind, config)?;
    println!("Lobby listening on http://{}", server.local_addr());
    if supervised {
        // Dropping the server also stops its active campaign processes.
        io::stdin().read_line(&mut String::new())?;
        return Ok(());
    }
    loop {
        thread::sleep(Duration::from_secs(3600));
    }
}
fn main() {
    if let Err(e) = run() {
        eprintln!("sim-lobby: {e}");
        process::exit(1);
    }
}
