use std::process::ExitCode;

use olivin_agent_api::{Agents, default_run_dir};
use olivin_cli::{Surroundings, run};

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let code = run(
        &args,
        &Surroundings::current(),
        &Agents::default_file(),
        &default_run_dir(),
        &mut std::io::stdin(),
        &mut std::io::stdout(),
        &mut std::io::stderr(),
    );
    ExitCode::from(match code {
        0 => 0,
        2 => 2,
        _ => 1,
    })
}
