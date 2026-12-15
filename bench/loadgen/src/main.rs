use clap::Parser;

#[derive(Parser)]
#[command(about = "Programs that put a known load on a terminal")]
struct Cli {
    #[command(flatten)]
    args: loadgen::Args,
}

fn main() {
    loadgen::run(Cli::parse().args);
}
