//! Qt backend probe: frameless translucent window, always-on-top toggled at
//! runtime, set_position / position round trip. Prints what it sees.
slint::slint! {
    export component Probe inherits Window {
        in-out property <bool> top: false;
        callback key(string, bool);
        forward-focus: fs;
        fs := FocusScope { key-pressed(e) => { root.key(e.text, e.modifiers.control); accept } }
        no-frame: true;
        always-on-top: top;
        background: transparent;
        width: 200px; height: 120px;
        Rectangle { border-radius: 20px; background: #ffffff40; Text { text: top ? "top" : "normal"; color: white; } }
    }
}
fn main() {
    let p = Probe::new().unwrap();
    p.on_key(|t, c| println!("key {:?} ctrl={c}", t.as_str()));
    let w = p.as_weak();
    let step = std::cell::Cell::new(0);
    let t = slint::Timer::default();
    t.start(slint::TimerMode::Repeated, std::time::Duration::from_millis(1500), move || {
        let p = w.unwrap();
        let n = step.get(); step.set(n + 1);
        let pos = p.window().position();
        println!("step {n}: visible={} pos=({},{}) top={}", p.window().is_visible(), pos.x, pos.y, p.get_top());
        match n {
            0 => p.window().set_position(slint::PhysicalPosition::new(123, 77)),
            1 => p.set_top(true),
            3 => p.set_top(false),
            30 => std::process::exit(0),
            _ => {}
        }
    });
    p.run().unwrap();
}
