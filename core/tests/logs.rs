//! A process of its own, as the logger is global.

use dablib::dab::DabSource;
use edinburgh_app_core::cli;
use edinburgh_app_core::logs::logs;
use edinburgh_app_core::testing::packets;
use tracing::Level;

#[test]
fn shows_messages_of_dablib_and_panics() {
    cli::init_logging(false);

    // the CRC of the first FIB is wrong
    let mut packet = packets(0x4001, &[]).remove(0);
    packet[10 + 8 + 6] ^= 1;
    let runtime = tokio::runtime::Builder::new_current_thread()
        .build()
        .unwrap();
    runtime.block_on(DabSource::new(None, None, None).feed(&packet));
    let _ = std::thread::spawn(|| panic!("on purpose")).join();

    let list = logs().entries(Level::WARN);
    assert!(
        list.iter()
            .any(|e| e.target == "dablib::dab::fic" && e.message.contains("CRC mismatch"))
    );
    assert!(
        list.iter()
            .any(|e| e.level == Level::ERROR && e.message.contains("on purpose"))
    );
}
