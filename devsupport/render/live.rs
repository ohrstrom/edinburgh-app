// Scene for render.sh: every tab with a live ensemble, muted and without the cache of the user.
// For the SPI sections more than 8 minutes are needed (EDI_WAIT=500), as the carousel is slow.
let addr = std::env::var("EDI_ADDR").unwrap_or("edi-proxy-ch-1.digris.net:8855".into());
let wait = std::env::var("EDI_WAIT").map_or(15, |s| s.parse().unwrap());
let config = edinburgh_app_core::backend::Config { autoplay: None, use_jack: false, cache: None };
let backend = Backend::spawn(config, || {}).unwrap();
backend.send(Command::Volume(0.0));
backend.send(Command::Connect(addr));
std::thread::sleep(Duration::from_secs(wait));
let first = backend.state().components().iter().find(|c| c.is_audio()).map(|c| c.id);
backend.send(Command::Play(first.expect("no audio service received")));
std::thread::sleep(Duration::from_secs(3));

let (wide, narrow) = ([1400.0, 860.0], [880.0, 520.0]);
let (dark, light) = (egui::Theme::Dark, egui::Theme::Light);
let tabs = [(Tab::Service, "service"), (Tab::Ensemble, "ensemble"), (Tab::Audio, "audio"), (Tab::Signalling, "signalling"), (Tab::Spi, "spi")];
for (tab, name) in tabs {
    shot(&backend, View { tab, ..Default::default() }, wide, dark, name, 30, |_| {});
}
let pages = [(Page::Directory, "directory"), (Page::Recorder, "recorder"), (Page::Log, "log")];
for (page, name) in pages {
    shot(&backend, View { page, ..Default::default() }, wide, dark, name, 6, |_| {});
}
shot(&backend, View::default(), wide, light, "light", 30, |_| {});
shot(&backend, View::default(), narrow, dark, "narrow", 30, |_| {});
