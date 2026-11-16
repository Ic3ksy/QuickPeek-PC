//! Icône de zone de notification : fenêtre cachée + Shell_NotifyIcon, menu « Quitter ».
//! L'icône est dessinée en mémoire (pas de ressource embarquée).

use std::sync::atomic::{AtomicU32, Ordering};
use windows::core::{w, PCWSTR};
use windows::Win32::Foundation::{HWND, LPARAM, LRESULT, POINT, WPARAM};
use windows::Win32::System::Registry::{
    RegCloseKey, RegDeleteValueW, RegOpenKeyExW, RegQueryValueExW, RegSetValueExW, HKEY, HKEY_CURRENT_USER,
    KEY_READ, KEY_WRITE, REG_SZ,
};
use windows::Win32::System::LibraryLoader::GetModuleHandleW;
use windows::Win32::UI::Shell::{
    Shell_NotifyIconW, NIF_ICON, NIF_MESSAGE, NIF_TIP, NIM_ADD, NIM_DELETE, NOTIFYICONDATAW,
};
use windows::Win32::UI::WindowsAndMessaging::{
    AppendMenuW, CreateIcon, CreatePopupMenu, CreateWindowExW, DefWindowProcW, DestroyMenu, GetCursorPos,
    PostMessageW, PostQuitMessage, RegisterClassW, RegisterWindowMessageW, SetForegroundWindow,
    TrackPopupMenu, HICON, MF_CHECKED, MF_GRAYED, MF_STRING, MF_UNCHECKED, TPM_BOTTOMALIGN, TPM_RIGHTBUTTON, WINDOW_EX_STYLE,
    WINDOW_STYLE, WM_APP, WM_COMMAND, WM_CONTEXTMENU, WM_DESTROY, WM_NULL, WM_RBUTTONUP, WNDCLASSW,
};

const WM_TRAY: u32 = WM_APP + 1;
const ID_QUIT: usize = 1;
const ID_AUTOSTART: usize = 2;

const RUN_KEY: PCWSTR = w!("Software\\Microsoft\\Windows\\CurrentVersion\\Run");
const RUN_VALUE: PCWSTR = w!("QuickPeek");

fn with_run_key<T>(f: impl FnOnce(HKEY) -> T) -> Option<T> {
    unsafe {
        let mut key = HKEY::default();
        if RegOpenKeyExW(HKEY_CURRENT_USER, RUN_KEY, None, KEY_READ | KEY_WRITE, &mut key).is_err() {
            return None;
        }
        let r = f(key);
        let _ = RegCloseKey(key);
        Some(r)
    }
}

fn autostart_enabled() -> bool {
    with_run_key(|k| unsafe { RegQueryValueExW(k, RUN_VALUE, None, None, None, None).is_ok() }).unwrap_or(false)
}

fn set_autostart(on: bool) {
    with_run_key(|k| unsafe {
        if on {
            let Ok(exe) = std::env::current_exe() else { return };
            let value: Vec<u16> = format!("\"{}\"", exe.display()).encode_utf16().chain(Some(0)).collect();
            let bytes = std::slice::from_raw_parts(value.as_ptr() as *const u8, value.len() * 2);
            let _ = RegSetValueExW(k, RUN_VALUE, None, REG_SZ, Some(bytes));
        } else {
            let _ = RegDeleteValueW(k, RUN_VALUE);
        }
    });
}
static TASKBAR_CREATED: AtomicU32 = AtomicU32::new(0);

/// Dessine une icône 32x32 : carré arrondi bleu avec un œil.
fn make_icon() -> Option<HICON> {
    const N: i32 = 32;
    let mut bgra = vec![0u8; (N * N * 4) as usize];
    let smooth = |d: f32| (0.5 - d).clamp(0.0, 1.0); // couverture d'un bord (anti-crénelage)
    for y in 0..N {
        for x in 0..N {
            let (px, py) = (x as f32 + 0.5 - 16.0, y as f32 + 0.5 - 16.0);
            // carré arrondi
            let (qx, qy) = (px.abs() - (15.0 - 6.0), py.abs() - (15.0 - 6.0));
            let d_box = (qx.max(0.0).powi(2) + qy.max(0.0).powi(2)).sqrt() + qx.max(qy).min(0.0) - 6.0;
            let a_box = smooth(d_box);
            // œil (ellipse) et pupille
            let d_eye = ((px / 11.5).powi(2) + (py / 7.0).powi(2)).sqrt() - 1.0;
            let a_eye = smooth(d_eye * 7.0);
            let d_pup = (px * px + py * py).sqrt() - 4.6;
            let a_pup = smooth(d_pup);
            let mix = |bg: f32, fg: f32, a: f32| bg * (1.0 - a) + fg * a;
            let (mut r, mut g, mut b) = (59.0, 130.0, 246.0);
            for (a, (fr, fg_, fb)) in [(a_eye, (255.0, 255.0, 255.0)), (a_pup, (17.0, 24.0, 39.0))] {
                r = mix(r, fr, a);
                g = mix(g, fg_, a);
                b = mix(b, fb, a);
            }
            let i = ((y * N + x) * 4) as usize;
            bgra[i] = b as u8;
            bgra[i + 1] = g as u8;
            bgra[i + 2] = r as u8;
            bgra[i + 3] = (a_box * 255.0) as u8;
        }
    }
    let and_mask = vec![0u8; (N * N / 8) as usize];
    unsafe { CreateIcon(None, N, N, 1, 32, and_mask.as_ptr(), bgra.as_ptr()).ok() }
}

fn nid(hwnd: HWND) -> NOTIFYICONDATAW {
    let mut n = NOTIFYICONDATAW {
        cbSize: std::mem::size_of::<NOTIFYICONDATAW>() as u32,
        hWnd: hwnd,
        uID: 1,
        uFlags: NIF_ICON | NIF_MESSAGE | NIF_TIP,
        uCallbackMessage: WM_TRAY,
        ..Default::default()
    };
    if let Some(icon) = make_icon() {
        n.hIcon = icon;
    }
    for (i, c) in "QuickPeek - Espace dans l'Explorateur".encode_utf16().take(127).enumerate() {
        n.szTip[i] = c;
    }
    n
}

unsafe extern "system" fn wndproc(hwnd: HWND, msg: u32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
    unsafe {
        match msg {
            WM_TRAY if matches!(lparam.0 as u32 & 0xFFFF, WM_RBUTTONUP | WM_CONTEXTMENU) => {
                let mut pt = POINT::default();
                let _ = GetCursorPos(&mut pt);
                if let Ok(menu) = CreatePopupMenu() {
                    let _ = AppendMenuW(menu, MF_STRING | MF_GRAYED, 0, w!("QuickPeek"));
                    let checked = if autostart_enabled() { MF_CHECKED } else { MF_UNCHECKED };
                    let _ = AppendMenuW(menu, MF_STRING | checked, ID_AUTOSTART, w!("Démarrer avec Windows"));
                    let _ = AppendMenuW(menu, MF_STRING, ID_QUIT, w!("Quitter"));
                    let _ = SetForegroundWindow(hwnd); // nécessaire pour que le menu se ferme au clic extérieur
                    let _ = TrackPopupMenu(menu, TPM_RIGHTBUTTON | TPM_BOTTOMALIGN, pt.x, pt.y, None, hwnd, None);
                    let _ = PostMessageW(Some(hwnd), WM_NULL, WPARAM(0), LPARAM(0));
                    let _ = DestroyMenu(menu);
                }
                LRESULT(0)
            }
            WM_COMMAND if wparam.0 & 0xFFFF == ID_AUTOSTART => {
                set_autostart(!autostart_enabled());
                LRESULT(0)
            }
            WM_COMMAND if wparam.0 & 0xFFFF == ID_QUIT => {
                let _ = Shell_NotifyIconW(NIM_DELETE, &nid(hwnd));
                PostQuitMessage(0);
                LRESULT(0)
            }
            WM_DESTROY => {
                PostQuitMessage(0);
                LRESULT(0)
            }
            m if m != 0 && m == TASKBAR_CREATED.load(Ordering::Relaxed) => {
                // L'Explorateur a redémarré : on ré-ajoute l'icône.
                let _ = Shell_NotifyIconW(NIM_ADD, &nid(hwnd));
                LRESULT(0)
            }
            _ => DefWindowProcW(hwnd, msg, wparam, lparam),
        }
    }
}

pub fn init() {
    unsafe {
        let Ok(hmod) = GetModuleHandleW(PCWSTR::null()) else { return };
        let class = w!("QuickPeekTray");
        let wc = WNDCLASSW { lpfnWndProc: Some(wndproc), hInstance: hmod.into(), lpszClassName: class, ..Default::default() };
        RegisterClassW(&wc);
        TASKBAR_CREATED.store(RegisterWindowMessageW(w!("TaskbarCreated")), Ordering::Relaxed);
        // Fenêtre jamais affichée mais de premier niveau, pour recevoir « TaskbarCreated ».
        let Ok(hwnd) = CreateWindowExW(
            WINDOW_EX_STYLE(0),
            class,
            w!("QuickPeek"),
            WINDOW_STYLE(0),
            0,
            0,
            0,
            0,
            None,
            None,
            Some(hmod.into()),
            None,
        ) else {
            return;
        };
        let _ = Shell_NotifyIconW(NIM_ADD, &nid(hwnd));
    }
}
