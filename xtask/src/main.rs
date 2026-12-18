mod files;
mod source;

use std::path::Path;

use anyhow::Result;
use clap::Parser;

#[derive(Parser)]
#[command(name = "cargo xtask", about = "Package the Pixhelf source tree")]
enum Task {
    /// Archive the current source tree without galleries, credentials or build output.
    Source(source::Options),
}

fn main() -> Result<()> {
    let root = Path::new(env!("CARGO_MANIFEST_DIR"))
        .parent()
        .expect("project directory");
    match Task::parse() {
        Task::Source(options) => source::run(root, options),
    }
}
