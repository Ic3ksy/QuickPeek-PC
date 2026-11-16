//! Processus résident : hook clavier global (Espace dans l'Explorateur) -> lance le viewer.
//! Il ne fait rien d'autre : pas de fenêtre, pas de rendu, quelques Mo de RAM.

use crate::explorer;
use std::process::{Child, Command};
use std::sync::mpsc::{channel, Sender};
use std::sync::OnceLock;
use windows::core::w;
use windows::Win32::Foundation::{GetLastError, ERROR_ALREADY_EXISTS, HWND, LPARAM, LRESULT, WPARAM};
use windows::Win32::System::Com::{CoInitializeEx, COINIT_MULTITHREADED};
use windows::Win32::System::Threading::CreateMutexW;
use windows::Win32::UI::Input::KeyboardAndMouse::{
    GetAsyncKeyState, VK_CONTROL, VK_LWIN, VK_MENU, VK_RWIN, VK_SHIFT, VK_SPACE,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AllowSetForegroundWindow, CallNextHookEx, DispatchMessageW, GetClassNameW, GetForegroundWindow,
    GetGUIThreadInfo, GetMessageW, GetWindowThreadProcessId, SetWindowsHookExW, TranslateMessage,
    GUITHREADINFO, KBDLLHOOKSTRUCT, MSG, WH_KEYBOARD_LL, WM_KEYDOWN,
};

static TX: OnceLock<Sender<(isize, isize)>> = OnceLock::new();

fn class_of(h: HWND) -> String {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut buf) } as usize;
    String::from_utf16_lossy(&buf[..n])
}

fn down(vk: u16) -> bool {
    unsafe { GetAsyncKeyState(vk as i32) < 0 }
}

/// Si Espace doit ouvrir l'aperçu (Explorateur au premier plan, focus ailleurs que dans une zone
/// de saisie : renommage, recherche), renvoie le contrôle qui a le focus. Il sert à identifier
/// l'onglet actif quand la fenêtre en compte plusieurs.
fn should_trigger(fg: HWND) -> Option<isize> {
    let fg_class = class_of(fg);
    let desktop = explorer::is_desktop_class(&fg_class);
    if fg_class != "CabinetWClass" && !desktop {
        return None;
    }
    if down(VK_CONTROL.0) || down(VK_MENU.0) || down(VK_SHIFT.0) || down(VK_LWIN.0) || down(VK_RWIN.0) {
        return None;
    }
    let mut info = GUITHREADINFO { cbSize: std::mem::size_of::<GUITHREADINFO>() as u32, ..Default::default() };
    let tid = unsafe { GetWindowThreadProcessId(fg, None) };
    if unsafe { GetGUIThreadInfo(tid, &mut info) }.is_err() {
        return None;
    }
    let focus = class_of(info.hwndFocus);
    if focus.contains("Edit") || focus.contains("Combo") || focus.contains("Rich") {
        return None;
    }
    // Sur le Bureau, Espace ne doit être pris que lorsque la liste des icônes a le focus.
    if desktop && focus != "SysListView32" {
        return None;
    }
    Some(info.hwndFocus.0 as isize)
}

unsafe extern "system" fn hook(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    if code >= 0 && wparam.0 as u32 == WM_KEYDOWN {
        let kb = unsafe { &*(lparam.0 as *const KBDLLHOOKSTRUCT) };
        if kb.vkCode == VK_SPACE.0 as u32 {
            let fg = unsafe { GetForegroundWindow() };
            if let Some(focus) = should_trigger(fg) {
                if let Some(tx) = TX.get() {
                    let _ = tx.send((fg.0 as isize, focus));
                }
                return LRESULT(1); // Espace consommé
            }
        }
    }
    unsafe { CallNextHookEx(None, code, wparam, lparam) }
}

fn worker(rx: std::sync::mpsc::Receiver<(isize, isize)>) {
    unsafe {
        let _ = CoInitializeEx(None, COINIT_MULTITHREADED);
    }
    let exe = std::env::current_exe().expect("current_exe");
    let mut child: Option<Child> = None;
    // HWND n'est pas Send : on transporte sa valeur entière.
    while let Ok((fg, focus)) = rx.recv() {
        explorer::dbg_log(&format!("espace recu fg={fg} focus={focus}"));
        let _ = focus;
        let Some(path) = explorer::selected_path(HWND(fg as *mut _)) else {
            explorer::dbg_log("  -> aucun fichier selectionne trouve");
            continue;
        };
        explorer::dbg_log(&format!("  -> {}", path.display()));
        if let Some(mut c) = child.take() {
            let _ = c.kill();
        }
        if let Ok(c) = Command::new(&exe).arg("--view").arg(&path).spawn() {
            unsafe {
                let _ = AllowSetForegroundWindow(c.id());
            }
            child = Some(c);
        }
    }
}

pub fn run() {
    unsafe {
        let _mutex = CreateMutexW(None, false, w!("Local\\QuickPeekDaemon"));
        if GetLastError() == ERROR_ALREADY_EXISTS {
            return;
        }
        let (tx, rx) = channel();
        TX.set(tx).ok();
        std::thread::spawn(move || worker(rx));
        crate::tray::init();
        let _h = SetWindowsHookExW(WH_KEYBOARD_LL, Some(hook), None, 0).expect("hook clavier");
        let mut msg = MSG::default();
        while GetMessageW(&mut msg, None, 0, 0).as_bool() {
            let _ = TranslateMessage(&msg);
            DispatchMessageW(&msg);
        }
    }
}
