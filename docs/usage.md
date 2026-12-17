# Usage

- The top bar has the pages (Receiver, Directory, Recorder, Log), the search and the connection. A red dot
  at "Recorder" means that it is recording.
- Search (Ctrl / Cmd + K) finds services by label or SId and ensembles by label, EId or address: in the
  current ensemble, in the results of the last scan of the directory and in the saved connections.
  Up / Down and Enter, or a click, play the service, after connecting to its ensemble if needed.
  With `host:port` it offers to connect. Without a text it shows the recent connections.
- Click a service to show it, double click it or use its button to play it. The service shown
  and the one playing are independent.
- Player: shows the playing service, a click on it goes back to its page. The level meter has the
  peak (bright), RMS (dimmed around it) and peak hold (line and value) in dBFS, measured before the volume
  control. The fields at its end light up when full scale is exceeded, a click resets them.
- The filter above the list (Ctrl / Cmd + F) finds services by label or SId. Enter selects the first
  match, Escape clears it. Data services, e.g. SPI, are in a group of their own below.
- Up / Down: select a service of those listed, Enter: play, Escape: stop.
- Connections: the button at the top right has the address and those used recently. In the Directory they
  can be named, starred and set to start with a service. There are options to reconnect automatically after a loss of the
  connection (also if no data is received for 5 s), and to connect on start.
- Receiver: the services, and tabs for the selected service (DL, DL+, SLS, PAD usage), ensemble, audio,
  signalling and SPI. The line at the bottom has the ensemble, the margin, the number of
  EDI packets and of FIBs with CRC errors (red if there are any) and the receive rate. The margin is how
  early the frames arrive before their time of transmission: the lowest of the last 5 s, negative if late,
  and only as accurate as the clock of the computer. Many streams only have relative timestamps, then it is
  not known.
- Ensemble: the capacity bar shows which of the 864 CUs each sub-channel uses. CUs assigned twice or
  beyond the end are red, sub-channels without a service amber. Click a block to select its service,
  double click to play it. Below are all services as tiles, with slide, DL, PAD rate and level, or as
  a table (PAD in kbit/s, average of 10 s). The programme type (PTY) is in the table and on the page of
  the service, which also tells if it is dynamic, i.e. follows the items within a programme.
- Audio: loudness (EBU R128), true peak, stereo correlation, spectrum in twelfth octaves and
  spectrogram of the service heard.
- Signalling: announcements. At the top those going on, with the sub-channel that carries them and the
  services they interrupt, or (red) why receivers ignore them. Below the types and clusters that each
  service supports, and whether the ensemble allows alarms. Then emergency warnings (EWS): whether the
  ensemble takes part, and alerts with level, area and where they are carried. Tests are marked as such.
  The table of the FIC has how often each FIG is repeated. It is amber if an entry, e.g. the label of a
  service, takes more than 10 % longer than nominal on average: move the mouse over it to see which.
- Recorder: see below.
- SPI > Services: names, descriptions, links, logos and bearers from the service information, for the
  service selected in the list. Logos have the size received, amber if another one was announced.
  Audio services of the ensemble that are not described are listed, as are labels that differ.
- SPI > Schedule: the programmes by day, in the local time signalled for them, with the one on air.
- SPI > Objects: everything in the carousel, also what is only announced yet (dimmed). Objects that are
  invalid (red) or not as announced (amber) come first. Click one to see it as image, text or hex dump.
  A carousel can take several minutes to be received completely.
- Service > PAD: what the PAD is used for. Faults of the encoder in the last 2 minutes are listed in red,
  e.g. X-PAD with a wrong length or CRC errors. The explanation appears when the mouse is over one.
- Service > History: slides and dynamic labels received earlier, for every service of the ensemble,
  not only the one playing. Click a slide to enlarge it.
- Log: the latest messages by level, also those of the decoders. "Copy" copies the list shown.
- Version: at the right of the line at the bottom. A click shows if it is up to date. When there is a newer one
  it says "Update to …": on macOS it can be installed right there, the app then restarts. This ends what is
  playing and deletes the recordings. On Linux and Windows, or if the app was started from the disk image, it
  opens the download page. GitHub is asked for the releases at start and once a day, which can be switched
  off there. Release candidates are only offered to those who run one.
- Directory: add scan targets as `host:port` or `host:first-last` and scan them on request.
  The connected ensemble is shown right there, as in the Ensemble tab, also if no scan found it. The others
  open with a click and look the same, without levels and PAD: double click a service to connect and play it.
  After a restart they only have a list of services until the next scan or connection. Targets and results are stored with the settings.

## Recorder

Records all audio services of the ensemble at the same time, for the last hour by default. It is off
until started with "Record". The checkbox of a service excludes it.

- One lane per service on a common time axis: dynamic labels, peak (dim) and RMS (bright). Silences
  are marked, level and duration are adjustable, and listed under "Silences".
- The squares above a lane show when a dynamic label (purple) or a slide (turquoise, dim if it is the same
  one again) was received completely. Move the mouse over one to see the slide, or the text with its DL+
  tags. Click a slide to enlarge it, or a label to play from there. When zoomed out, not all are shown.
- Click into a lane to play from there. Click the name of another service to hear it at the same
  moment. The player then has buttons to skip 10 s and to return to the live audio.
- Pinch or Ctrl / Cmd + wheel zooms, dragging or scrolling sideways moves. "Follow" returns to the
  latest audio.
- Recordings can be played after disconnecting, but are only temporary: they are deleted when the
  program ends. A service with 72 kbit/s needs about 32 MB per hour.

## Files

Settings are stored by eframe: `~/Library/Application Support/edinburgh-gui` on macOS,
`~/.local/share/edinburgh-gui` on Linux. Logos and history are in the cache directory,
`~/Library/Caches/edinburgh-gui` or `~/.cache/edinburgh-gui`, which can be deleted while the
program is not running. Recordings are there too, in `recordings`.

## Logging

`-v` for details, `RUST_LOG` overrides the filter. Logs go to stdout. The Log page is independent
of both: it always has the debug messages of the GUI and of `dablib`.
