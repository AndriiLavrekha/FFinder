fn main() {
    let outcome = ffinder_cli::run(std::env::args());

    if !outcome.stdout.is_empty() {
        print!("{}", outcome.stdout);
    }
    if !outcome.stderr.is_empty() {
        eprint!("{}", outcome.stderr);
    }

    std::process::exit(outcome.exit_code);
}
