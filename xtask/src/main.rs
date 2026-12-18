//! `cargo xtask <command>`: codegen and build tasks.

use std::path::PathBuf;

use anyhow::Result;
use clap::{Parser, Subcommand};

#[derive(Parser)]
#[command(
    name = "xtask",
    about = "Build tasks for StarDeck, the Star Citizen Stream Deck plugin"
)]
struct Cli {
    #[command(subcommand)]
    command: Command,
}

#[derive(Subcommand)]
enum Command {
    /// Emit manifest.json, the Property Inspector's tables and the device profiles.
    Generate {
        /// Where to write. Defaults to the plugin bundle.
        #[arg(long, value_name = "DIR")]
        out: Option<PathBuf>,

        /// Leave the profiles and icon copies out; a snapshot re-bless holds them to tests instead.
        #[arg(long)]
        skip_profiles: bool,
    },

    /// Draw the key tiles named in `manifest.json` into `imgs/key/`. Run `generate` first.
    PlaceholderArt,

    /// Redraw the pre-rendered annunciator frames into `imgs/ann/`.
    AnnArt,

    /// Redraw the fallback icons into `imgs/fallback/` and the state variants into `imgs/derived/`.
    AssetArt,

    /// Draw the plugin icon, category icon and Game key from the badge in `tools/brand/`.
    BrandArt,

    /// Stage the runtime art and schemas for the Linux StreamController adapter.
    StreamControllerAssets {
        #[arg(long, value_name = "DIR")]
        out: PathBuf,
    },

    /// Generate, build the Windows binary, and pack a `.streamDeckPlugin` that updates in place.
    Package {
        /// Where to write. Defaults to `dist/StarDeck.streamDeckPlugin`.
        #[arg(long, value_name = "FILE")]
        out: Option<PathBuf>,

        /// Pack the binary already in the bundle instead of building one.
        #[arg(long, conflicts_with = "build_only")]
        skip_build: bool,

        /// Build the binary into the bundle and stop, so that it can be signed before packing.
        #[arg(long)]
        build_only: bool,
    },
}

fn main() -> Result<()> {
    match Cli::parse().command {
        Command::Generate { out, skip_profiles } => {
            xtask::generate::run_selected(&out.unwrap_or_else(xtask::plugin_dir), !skip_profiles)
        }
        Command::PlaceholderArt => {
            xtask::art::placeholder::run(&xtask::root(), &xtask::plugin_dir())
        }
        Command::AnnArt => xtask::art::annunciator::run(&xtask::root(), &xtask::plugin_dir()),
        Command::AssetArt => asset_art(),
        Command::Package {
            out,
            skip_build,
            build_only,
        } => xtask::package::run(out, skip_build, build_only),
        Command::BrandArt => xtask::brand_art::run(),
        Command::StreamControllerAssets { out } => streamcontroller_assets(&out),
    }
}

fn streamcontroller_assets(out: &std::path::Path) -> Result<()> {
    let root = xtask::root();
    for generated in xtask::generate::render()? {
        if generated.relative_path == "manifest.json"
            || generated.relative_path.starts_with("assistant/")
        {
            let path = out.join(generated.relative_path);
            if let Some(parent) = path.parent() {
                std::fs::create_dir_all(parent)?;
            }
            std::fs::write(path, generated.contents)?;
        }
    }
    xtask::art::placeholder::run(&root, out)?;
    xtask::art::annunciator::run(&root, out)?;
    xtask::assets::render_glyphs(&root, out)?;
    xtask::art::action::run(&root, &xtask::assets::plan(&root, out)?)?;
    xtask::icons::write(&root, out)?;
    Ok(())
}

fn asset_art() -> Result<()> {
    let glyphs = xtask::assets::render_glyphs(&xtask::root(), &xtask::plugin_dir())?;
    println!("rendered {glyphs} glyphs to {}", xtask::assets::GLYPH_DIR);
    let plan = xtask::assets::plan(&xtask::root(), &xtask::plugin_dir())?;
    xtask::art::action::run(&xtask::root(), &plan)
}
