//! Command line and logging.

use clap::{CommandFactory, FromArgMatches, Parser};
use clap_num::maybe_hex;
use tracing_subscriber::EnvFilter;
use tracing_subscriber::prelude::*;

use crate::backend::{Config, Target};
use crate::logs::logs;

/// Introspect and play DAB+ ensembles received as EDI
#[derive(Parser, Debug)]
#[command(version, long_about = None, about = "Introspect and play DAB+ ensembles from EDI")]
struct Args {
    /// EDI host:port to connect to on startup [optional]
    #[arg(long, short)]
    addr: Option<String>,

    /// Subchannel ID to play [optional]
    #[arg(long, short, conflicts_with = "sid", requires = "addr")]
    scid: Option<u8>,

    /// Service ID to play, decimal or HEX [optional]
    #[arg(long, short = 'S', value_parser = maybe_hex::<u32>, requires = "addr")]
    sid: Option<u32>,

    /// Use Jack output. Device name is: cpal_client_out
    #[cfg(all(feature = "jack", target_os = "linux"))]
    #[arg(long, short, default_value_t = false)]
    jack: bool,

    /// Verbose logging
    #[arg(long, short = 'v')]
    verbose: bool,
}

#[derive(Clone, Debug)]
pub struct Startup {
    pub config: Config,
    /// Connect to this address right away.
    pub addr: Option<String>,
}

/// Parse the command line and set up logging. Exits on invalid arguments.
pub fn init(name: &'static str) -> Startup {
    let matches = Args::command().name(name).get_matches();
    let args = Args::from_arg_matches(&matches).unwrap_or_else(|e| e.exit());

    init_logging(args.verbose);

    #[cfg(all(feature = "jack", target_os = "linux"))]
    let use_jack = args.jack;
    #[cfg(not(all(feature = "jack", target_os = "linux")))]
    let use_jack = false;

    Startup {
        config: Config {
            autoplay: args.sid.map(Target::Sid).or(args.scid.map(Target::Scid)),
            use_jack,
            cache: None,
        },
        addr: args.addr,
    }
}

/// Log to the terminal and to `logs`. The terminal shows details with `verbose`, the filter can be
/// replaced by RUST_LOG. `logs` always has the details of our own crates.
pub fn init_logging(verbose: bool) {
    let filter = EnvFilter::try_from_default_env().unwrap_or_else(|_| {
        // the name matches all crates starting with it
        EnvFilter::new(if verbose {
            "info,wgpu=warn,edinburgh_app=debug"
        } else {
            "info,wgpu=warn"
        })
    });
    let terminal = tracing_subscriber::fmt::layer()
        .with_level(verbose)
        .with_target(verbose)
        .without_time()
        .with_filter(filter);
    let details = EnvFilter::new("info,wgpu=warn,dablib=debug,edinburgh_app=debug");
    tracing_subscriber::registry()
        .with(terminal)
        .with(logs().clone().with_filter(details))
        .init();

    // a crash of the backend leaves the window open: show the reason there
    let default = std::panic::take_hook();
    std::panic::set_hook(Box::new(move |info| {
        default(info);
        tracing::error!("{info}");
    }));
}
