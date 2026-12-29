//! Two plain windows to drag files from one into the other: dragging out|in x
#[cfg(not(windows))]
fn main() {}

#[cfg(windows)]
fn main() {
    real::main()
}

#[cfg(windows)]
mod real {
    use havan_shell::drag::*;
    use havan_shell::{effect, Effect, Picture};
    use std::path::PathBuf;
    use std::rc::Rc;
    use windows::core::w;
    use windows::Win32::Foundation::*;
    use windows::Win32::UI::WindowsAndMessaging::*;

    struct Log;
    impl Harbor for Log {
        fn enter(&self, files: &[PathBuf], x: i32, y: i32) {
            println!("enter {files:?} {x} {y}");
        }
        fn over(&self, x: i32, _: i32, ctrl: bool, shift: bool, allowed: &[Effect]) -> Effect {
            // the left half is on the same disk
            effect(ctrl, shift, allowed, x < 100)
        }
        fn leave(&self) {
            println!("leave");
        }
        fn dropped(&self, files: Vec<PathBuf>, effect: Effect, x: i32, y: i32) {
            let there: Vec<_> = files.iter().map(|f| std::fs::read_to_string(f).unwrap_or_default()).collect();
            println!("dropped {files:?} {effect:?} {x} {y} {there:?}");
        }
    }

    unsafe extern "system" fn procedure(window: HWND, message: u32, w: WPARAM, l: LPARAM) -> LRESULT {
        unsafe {
            if message == WM_LBUTTONDOWN {
                let file = std::env::temp_dir().join("з архіву.txt");
                std::fs::write(&file, "").unwrap();
                let late = file.clone();
                let picture = Picture { width: 60, height: 20, rgba: [255, 180, 0, 200].repeat(1200) };
                let done = drag(
                    window.0 as isize,
                    Outgoing {
                        files: vec![file],
                        picture: Some((picture, 5, 5)),
                        can_move: false,
                        prepare: Some(Box::new(move || {
                            println!("prepare");
                            std::fs::write(late, "справжній вміст").is_ok()
                        })),
                    },
                );
                println!("done {done:?}");
            }
            if message == WM_RBUTTONDOWN {
                let file = std::env::temp_dir().join("з архіву.txt");
                std::fs::write(&file, "").unwrap();
                println!("menu {:?}", havan_shell::system_menu(window.0 as isize, &[file.clone()], 160, 160));
                println!("properties {:?}", havan_shell::properties(window.0 as isize, &file));
            }
            DefWindowProcW(window, message, w, l)
        }
    }

    pub fn main() {
        let args: Vec<String> = std::env::args().collect();
        unsafe {
            let class = WNDCLASSW { lpfnWndProc: Some(procedure), lpszClassName: w!("probe"), ..Default::default() };
            RegisterClassW(&class);
            let window = CreateWindowExW(Default::default(), w!("probe"), w!("probe"), WS_POPUP | WS_VISIBLE, args[2].parse().unwrap(), 100, 200, 200, None, None, None, None).unwrap();
            let kept = accept(window.0 as isize, Rc::new(Log));
            println!("{} targets", kept.len());
            let mut message = MSG::default();
            while GetMessageW(&mut message, None, 0, 0).as_bool() {
                DispatchMessageW(&message);
            }
        }
    }
}
