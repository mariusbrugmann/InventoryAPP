use inv_sync_server::{serve, EventLog};
use std::path::PathBuf;
use std::process::ExitCode;
use std::sync::Arc;

const USAGE: &str = "\
Sync server for one store.

  inv-sync-server [--db store.db] [--listen 0.0.0.0:4780] [--token TOKEN]

  --db      where the store's data is kept
  --listen  address and port to answer on
  --token   the password registers connect with. Can also be set with INV_TOKEN.
            Without one, a token is made on the first run and kept in the database.
";

struct Options {
    db: PathBuf,
    listen: String,
    token: Option<String>,
}

/// None = show the usage text.
fn parse(mut args: impl Iterator<Item = String>, env_token: Option<String>) -> Result<Option<Options>, String> {
    let mut options = Options { db: "store.db".into(), listen: "0.0.0.0:4780".into(), token: env_token };
    while let Some(arg) = args.next() {
        let (flag, inline) = match arg.split_once('=') {
            Some((flag, value)) => (flag, Some(value.to_owned())),
            None => (arg.as_str(), None),
        };
        if matches!(flag, "--help" | "-h") {
            return Ok(None);
        }
        if !matches!(flag, "--db" | "--listen" | "--token") {
            return Err(format!("unknown option {flag}"));
        }
        let value = inline.or_else(|| args.next()).ok_or_else(|| format!("{flag} needs a value"))?;
        match flag {
            "--db" => options.db = value.into(),
            "--listen" => options.listen = value,
            _ => options.token = Some(value),
        }
    }
    Ok(Some(options))
}

#[tokio::main]
async fn main() -> ExitCode {
    let env_token = std::env::var("INV_TOKEN").ok().filter(|t| !t.trim().is_empty());
    let options = match parse(std::env::args().skip(1), env_token) {
        Ok(Some(options)) => options,
        Ok(None) => {
            print!("{USAGE}");
            return ExitCode::SUCCESS;
        }
        Err(problem) => {
            eprintln!("{problem}\n\n{USAGE}");
            return ExitCode::from(2);
        }
    };
    match run(options).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(problem) => {
            eprintln!("{problem}");
            ExitCode::FAILURE
        }
    }
}

async fn run(options: Options) -> Result<(), String> {
    let generated = options.token.is_none();
    let log = EventLog::open(&options.db, options.token)
        .map_err(|e| format!("Cannot open {}: {e}", options.db.display()))?;
    let listener = tokio::net::TcpListener::bind(&options.listen)
        .await
        .map_err(|e| format!("Cannot listen on {}: {e}", options.listen))?;
    println!("Listening on {}, data in {}", options.listen, options.db.display());
    if generated {
        println!("Token: {}", log.token());
    }
    serve(listener, Arc::new(log), stop_signal()).await.map_err(|e| e.to_string())?;
    println!("Stopped.");
    Ok(())
}

async fn stop_signal() {
    #[cfg(unix)]
    {
        use tokio::signal::unix::{signal, SignalKind};
        if let Ok(mut terminate) = signal(SignalKind::terminate()) {
            tokio::select! {
                _ = tokio::signal::ctrl_c() => {}
                _ = terminate.recv() => {}
            }
            return;
        }
    }
    let _ = tokio::signal::ctrl_c().await;
}

#[cfg(test)]
mod tests {
    use super::*;

    fn options(args: &[&str], env: Option<&str>) -> Result<Option<Options>, String> {
        parse(args.iter().map(|a| a.to_string()), env.map(Into::into))
    }

    #[test]
    fn reads_options() {
        let o = options(&["--db", "a.db", "--listen=127.0.0.1:1", "--token", "t"], Some("env")).unwrap().unwrap();
        assert_eq!((o.db.to_str(), o.listen.as_str(), o.token.as_deref()), (Some("a.db"), "127.0.0.1:1", Some("t")));
        let o = options(&[], Some("env")).unwrap().unwrap();
        assert_eq!((o.listen.as_str(), o.token.as_deref()), ("0.0.0.0:4780", Some("env")));
        assert!(options(&["--help"], None).unwrap().is_none());
        assert!(options(&["--db"], None).is_err());
        assert!(options(&["--nope", "x"], None).is_err());
    }
}
