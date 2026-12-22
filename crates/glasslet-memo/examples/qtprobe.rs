//! Qt backend probe: frameless translucent window, always-on-top toggled at
//! runtime, `set_position` / position round trip. Prints what it sees.
slint::slint! {
    #[edition = "1.19"]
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
    if std::env::var_os("PROBE_PRESIZE").is_some() {
        p.window().set_size(slint::LogicalSize::new(150.0, 100.0));
    }
    p.on_key(|t, c| println!("key {:?} ctrl={c}", t.as_str()));
    let w = p.as_weak();
    let step = std::cell::Cell::new(0);
    let t = slint::Timer::default();
    t.start(
        slint::TimerMode::Repeated,
        std::time::Duration::from_millis(1500),
        move || {
            let p = w.unwrap();
            let n = step.get();
            step.set(n + 1);
            let pos = p.window().position();
            eprintln!(
                "x11_id={:?} exists={}",
                glasslet_shell::native::x11_id(p.window()),
                glasslet_shell::native::exists(p.window())
            );
            let sz = p.window().size();
            println!(
                "step {n}: visible={} pos=({},{}) size=({},{}) scale={} top={}",
                p.window().is_visible(),
                pos.x,
                pos.y,
                sz.width,
                sz.height,
                p.window().scale_factor(),
                p.get_top()
            );
            match n {
                0 => p
                    .window()
                    .set_position(slint::PhysicalPosition::new(123, 77)),
                2 if std::env::var_os("PROBE_PRESIZE").is_some() => {
                    p.window().set_size(slint::LogicalSize::new(260.0, 90.0));
                }
                1 => p.set_top(true),
                3 => p.set_top(false),
                30 => std::process::exit(0),
                _ => {}
            }
        },
    );
    p.run().unwrap();
}
