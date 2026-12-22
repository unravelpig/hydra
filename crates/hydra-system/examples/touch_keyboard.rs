//! Opens and closes the system's touch keyboard over a window of its own,
//! each way in turn, printing where it is: to see what a Windows version
//! does. Nothing elsewhere.

#[cfg(windows)]
fn main() {
    use std::time::{Duration, Instant};

    use hydra_system::touch_keyboard::{Ask, ask, hide, top};
    use windows::Win32::UI::WindowsAndMessaging::*;
    use windows::core::w;

    // SAFETY: a plain window of the system's own class, pumped below.
    let window = unsafe {
        let _ = windows::Win32::System::Com::CoInitializeEx(
            None,
            windows::Win32::System::Com::COINIT_APARTMENTTHREADED,
        );
        CreateWindowExW(
            WINDOW_EX_STYLE(0),
            w!("EDIT"),
            w!("touch keyboard"),
            WS_OVERLAPPEDWINDOW | WS_VISIBLE,
            0,
            0,
            1000,
            500,
            None,
            None,
            None,
            None,
        )
        .expect("a window")
    };
    // SAFETY: the window just made.
    let _ = unsafe { SetForegroundWindow(window) };
    let id = window.0 as isize;
    let pump = |ms: u64| {
        let start = Instant::now();
        while start.elapsed() < Duration::from_millis(ms) {
            let mut message = MSG::default();
            // SAFETY: the usual message loop.
            unsafe {
                while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                    let _ = TranslateMessage(&message);
                    DispatchMessageW(&message);
                }
            }
            std::thread::sleep(Duration::from_millis(10));
        }
    };
    // every change of its place over `ms`
    let watch = |ms: u64| {
        let start = Instant::now();
        let mut seen: Vec<(u128, Option<i32>)> = Vec::new();
        while start.elapsed() < Duration::from_millis(ms) {
            let now = top(id);
            if seen.last().is_none_or(|(_, last)| *last != now) {
                seen.push((start.elapsed().as_millis(), now));
            }
            pump(50);
        }
        format!("{seen:?}")
    };
    // `<seconds>`: how long each round waits with the keyboard open, for
    // keys to be pressed on it
    let wait = std::env::args()
        .nth(1)
        .and_then(|a| a.parse::<u64>().ok())
        .unwrap_or(1);
    use hydra_system::touch_keyboard::{close_host, start_host};
    // SAFETY: the window just made.
    let focus = || unsafe {
        let _ = windows::Win32::UI::Input::KeyboardAndMouse::SetFocus(Some(window));
    };
    // `h`: the pane's hide, `s<ms>`: start the host and wait, `c`: close it
    let orders: [&[&str]; 6] = [
        &["h"],
        &["c"],
        &["s200", "c"],
        &["s600", "c"],
        &["h", "s600", "c"],
        &["h", "s200", "c", "s600", "c"],
    ];
    pump(500);
    for order in orders {
        focus();
        for how in [Ask::Show, Ask::Host, Ask::Host] {
            if top(id).is_some() {
                break;
            }
            println!("{how:?}: {:?} {}", ask(id, how), watch(1300));
        }
        println!("ready");
        pump(wait * 1000);
        // SAFETY: no arguments.
        let front = unsafe { GetForegroundWindow() } == window;
        println!("{order:?} open: {:?}, in front: {front}", top(id));
        for step in order {
            match step.split_at(1) {
                ("h", _) => println!("  hide {:?} {}", hide(id), watch(400)),
                ("c", _) => println!("  close {:?} {}", close_host(), watch(1200)),
                (_, ms) => {
                    start_host();
                    println!("  start {}", watch(ms.parse().unwrap_or(500)));
                }
            }
        }
        // tidy for the next round
        for _ in 0..3 {
            if top(id).is_some() {
                start_host();
                pump(1500);
                println!("  (tidy {} {})", close_host(), watch(1000));
            }
        }
    }
}

#[cfg(not(windows))]
fn main() {}
