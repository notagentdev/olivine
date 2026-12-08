//! Writes a synthetic vault, for trying the app on thousands of notes.
//!
//! `cargo run -p olivin-vault --example gen_vault -- <target dir> <note count> [seed]`

use std::path::PathBuf;
use std::process::ExitCode;

use olivin_vault::generate_vault;

fn main() -> ExitCode {
    let mut args = std::env::args().skip(1);
    let (Some(target), Some(count)) = (args.next(), args.next()) else {
        eprintln!("usage: gen_vault <target dir> <note count> [seed]");
        return ExitCode::FAILURE;
    };
    let Ok(count) = count.parse::<usize>() else {
        eprintln!("note count must be a number, got {count:?}");
        return ExitCode::FAILURE;
    };
    let seed = match args.next() {
        Some(text) => match text.parse::<u64>() {
            Ok(seed) => seed,
            Err(_) => {
                eprintln!("seed must be a number, got {text:?}");
                return ExitCode::FAILURE;
            }
        },
        None => 1,
    };

    match generate_vault(&PathBuf::from(&target), count, seed) {
        Ok(summary) => {
            println!("{target}: {summary}");
            ExitCode::SUCCESS
        }
        Err(error) => {
            eprintln!("{target}: {error}");
            ExitCode::FAILURE
        }
    }
}
