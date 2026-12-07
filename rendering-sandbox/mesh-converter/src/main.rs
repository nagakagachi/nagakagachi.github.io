mod cli;
mod service;
fn main() {
    if let Err(error) = cli::run() {
        eprintln!("エラー: {error}");
        std::process::exit(1);
    }
}
