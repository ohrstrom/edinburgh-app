#!/bin/bash
# Pictures of the UI without a window: runs a scene (the body of a test) in a copy of the app.
#
#   devsupport/render/render.sh [devsupport/render/live.rs]
#
# The copy and its build are in target/render, the pictures in target/render/pictures.
# It is a copy, so that the app does not depend on egui_kittest and wgpu.
set -euo pipefail
here=$(cd "$(dirname "$0")" && pwd)
root=$(cd "$here/../.." && pwd)
scene=$(cd "$(dirname "${1:-$here/live.rs}")" && pwd)/$(basename "${1:-$here/live.rs}")
work=$root/target/render
mkdir -p "$work/app" "$work/pictures"
rsync -a --delete --exclude target --exclude ref --exclude .git "$root/" "$work/app/"
python3 - "$root" "$work" "$scene" <<'PY'
import os, re, sys
root, work, scene = sys.argv[1:]
path = f"{work}/app/Cargo.toml"
text = open(path).read()
# paths out of the repository (a local dablib)
text = re.sub(r'path = "(\.\./[^"]*)"', lambda m: f'path = "{os.path.normpath(os.path.join(root, m[1]))}"', text)
text = text.replace("[dev-dependencies]\n", '[dev-dependencies]\negui_kittest = { version = "0.38", features = ["wgpu", "snapshot"] }\nimage = "0.25"\n')
open(path, "w").write(text)
path = f"{work}/app/src/app.rs"
text = open(path).read()
end = text.rindex("}")
helper = '''
    /// Saves NAME.png. `act` gets the harness after `steps` frames, e.g. to send events.
    #[allow(dead_code)]
    fn shot(backend: &Backend, view: View, size: [f32; 2], theme: egui::Theme, name: &str, steps: usize, act: impl FnOnce(&mut egui_kittest::Harness<'_, View>)) {
        let mut ready = false;
        let mut harness = egui_kittest::Harness::builder().with_size(size).build_ui_state(|ui, view: &mut View| {
            // fonts are available from the next frame on
            if !std::mem::replace(&mut ready, true) { theme::setup(ui.ctx()); return; }
            let mut commands = Vec::new();
            show(ui, &mut backend.state(), &backend.recording(), view, &mut commands);
            for command in commands { backend.send(command); }
        }, view);
        harness.ctx.set_theme(theme);
        let run = |harness: &mut egui_kittest::Harness<'_, View>, steps| for _ in 0..steps { harness.step(); std::thread::sleep(Duration::from_millis(30)); };
        run(&mut harness, steps);
        act(&mut harness);
        run(&mut harness, 8);
        harness.render().unwrap().save(format!("PICTURES/{name}.png")).unwrap();
    }

    #[test]
    fn render_scene() {
'''.replace("PICTURES", f"{work}/pictures")
open(path, "w").write(text[:end] + helper + open(scene).read() + "\n    }\n}\n")
PY
cd "$work/app"
CARGO_TARGET_DIR="$work/target" cargo test render_scene -- --nocapture </dev/null
echo "Pictures: $work/pictures"
