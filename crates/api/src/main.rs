//! Server entry point.
//!
//! `api [--config PATH]` runs the server (default `config.toml`, or the path in
//! `AGENTIC_AD_CONFIG`). `api hash-key` hashes a key read from stdin;
//! `api gen-key` prints a new random key and its hash.

use agentic_ad_api::{auth, build_router, state_from_config, Config};
use std::{
    io::{Read, Write},
    path::PathBuf,
    process::ExitCode,
};
use tracing_subscriber::EnvFilter;
use uuid::Uuid;

#[tokio::main]
async fn main() -> ExitCode {
    tracing_subscriber::fmt()
        .with_env_filter(
            EnvFilter::try_from_default_env().unwrap_or_else(|_| EnvFilter::new("info")),
        )
        .init();
    let args: Vec<String> = std::env::args().skip(1).collect();
    match args.first().map(String::as_str) {
        Some("hash-key") => hash_key(),
        Some("gen-key") => gen_key(),
        _ => serve(&args).await,
    }
}

fn print_line(text: &str) -> ExitCode {
    match writeln!(std::io::stdout(), "{text}") {
        Ok(()) => ExitCode::SUCCESS,
        Err(_) => ExitCode::FAILURE,
    }
}

fn hash_key() -> ExitCode {
    let mut input = String::new();
    if std::io::stdin().read_to_string(&mut input).is_err() || input.trim().is_empty() {
        tracing::error!("provide the API key on stdin");
        return ExitCode::FAILURE;
    }
    print_line(&auth::to_hex(&auth::hash_key(input.trim())))
}

fn gen_key() -> ExitCode {
    // Two v4 UUIDs: 244 random bits from the operating system.
    let key = format!("aak_{}{}", Uuid::new_v4().simple(), Uuid::new_v4().simple());
    let status = print_line(&format!(
        "key (shown once, give it to the client): {key}\nsha256 (put this in config): {}",
        auth::to_hex(&auth::hash_key(&key))
    ));
    drop(key);
    status
}

async fn serve(args: &[String]) -> ExitCode {
    let path = match args {
        [flag, path] if flag == "--config" => PathBuf::from(path),
        [] => PathBuf::from(
            std::env::var("AGENTIC_AD_CONFIG").unwrap_or_else(|_| "config.toml".into()),
        ),
        _ => {
            tracing::error!("usage: api [--config PATH] | api hash-key | api gen-key");
            return ExitCode::FAILURE;
        }
    };
    match run(&path).await {
        Ok(()) => ExitCode::SUCCESS,
        Err(message) => {
            tracing::error!(error = %message, "server failed");
            ExitCode::FAILURE
        }
    }
}

async fn run(path: &std::path::Path) -> Result<(), String> {
    let config = Config::load(path).map_err(|error| error.to_string())?;
    let state = state_from_config(&config)
        .await
        .map_err(|error| error.to_string())?;
    let app = build_router(state);
    let listener = tokio::net::TcpListener::bind(&config.bind)
        .await
        .map_err(|error| format!("cannot bind {}: {error}", config.bind))?;
    tracing::info!(bind = %config.bind, "api listening");
    axum::serve(listener, app)
        .with_graceful_shutdown(async {
            let _ = tokio::signal::ctrl_c().await;
        })
        .await
        .map_err(|error| error.to_string())
}
