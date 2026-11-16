//! Récupère le premier fichier sélectionné dans l'onglet actif de la fenêtre Explorateur au premier plan.
//!
//! Avec les onglets de Windows 11, tous les onglets d'une fenêtre partagent le même HWND de premier
//! niveau : IShellWindows les liste tous avec ce HWND, et l'accès à la fenêtre de chaque vue est
//! refusé depuis un autre processus. L'onglet actif est celui dont le nom (LocationName) ouvre le
//! titre de la fenêtre (« Téléchargements et 2 autres onglets : Explorateur de fichiers »).

use std::path::PathBuf;
use windows::core::Interface;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, IServiceProvider, CLSCTX_ALL};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::{
    IFolderView, IShellBrowser, IShellItemArray, IShellWindows, IWebBrowserApp, ShellWindows, CSIDL_DESKTOP,
    SID_STopLevelBrowser, SIGDN_FILESYSPATH, SVGIO_SELECTION, SWC_DESKTOP, SWFO_NEEDDISPATCH,
};
use windows::Win32::UI::WindowsAndMessaging::{GetAncestor, GetClassNameW, GetWindowTextW, GA_ROOT};

/// Journal de diagnostic, actif seulement si le fichier `%TEMP%\quickpeek-debug.log` existe déjà.
pub fn dbg_log(s: &str) {
    use std::io::Write;
    if let Ok(mut f) = std::fs::OpenOptions::new().append(true).open(std::env::temp_dir().join("quickpeek-debug.log")) {
        let _ = writeln!(f, "{s}");
    }
}

fn window_title(h: HWND) -> String {
    let mut buf = [0u16; 512];
    let n = unsafe { GetWindowTextW(h, &mut buf) }.max(0) as usize;
    String::from_utf16_lossy(&buf[..n])
}

pub fn class_name(h: HWND) -> String {
    let mut buf = [0u16; 64];
    let n = unsafe { GetClassNameW(h, &mut buf) }.max(0) as usize;
    String::from_utf16_lossy(&buf[..n])
}

/// Diagnostic en ligne de commande : `quickpeek --probe <hwnd en décimal>`.
pub fn probe(foreground: HWND) {
    let r = selected_path(foreground);
    dbg_log(&format!("probe -> {r:?}"));
}

/// À appeler depuis un thread où COM est initialisé.
pub fn selected_path(foreground: HWND) -> Option<PathBuf> {
    unsafe {
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
        if is_desktop_class(&class_name(foreground)) {
            return desktop_selected_path(&windows);
        }
        let count = windows.Count().ok()?;

        // Candidats : un par onglet de la fenêtre au premier plan, avec le nom de l'onglet.
        let mut tabs: Vec<(IFolderView, String)> = Vec::new();
        for i in 0..count {
            let Ok(disp) = windows.Item(&VARIANT::from(i)) else { continue };
            let Ok(browser) = disp.cast::<IWebBrowserApp>() else { continue };
            let Ok(h) = browser.HWND() else { continue };
            // Selon la version, le HWND est celui de la fenêtre principale ou celui de l'onglet.
            let h = HWND(h.0 as *mut _);
            if h != foreground && GetAncestor(h, GA_ROOT) != foreground {
                continue;
            }
            let Ok(sp) = browser.cast::<IServiceProvider>() else { continue };
            let Ok(sb) = sp.QueryService::<IShellBrowser>(&SID_STopLevelBrowser) else { continue };
            let Ok(view) = sb.QueryActiveShellView() else { continue };
            let Ok(fv) = view.cast::<IFolderView>() else { continue };
            let name = browser.LocationName().map(|s| s.to_string()).unwrap_or_default();
            tabs.push((fv, name));
        }

        // Onglet actif : le nom le plus long qui est un préfixe du titre de la fenêtre ; à défaut le premier.
        let title = window_title(foreground);
        let idx = tabs
            .iter()
            .enumerate()
            .filter(|(_, (_, name))| !name.is_empty() && title.starts_with(name.as_str()))
            .max_by_key(|(_, (_, name))| name.chars().count())
            .map(|(i, _)| i)
            .or(if tabs.is_empty() { None } else { Some(0) })?;
        dbg_log(&format!(
            "titre='{title}' onglets={:?} -> choisi #{idx}",
            tabs.iter().map(|(_, n)| n.as_str()).collect::<Vec<_>>()
        ));

        first_selected(&tabs[idx].0)
    }
}

/// Premier élément sélectionné dans une vue (chemin du système de fichiers).
unsafe fn first_selected(fv: &IFolderView) -> Option<PathBuf> {
    unsafe {
        let items: IShellItemArray = fv.Items(SVGIO_SELECTION).map_err(|e| dbg_log(&format!("  Items: {e}"))).ok()?;
        let n = items.GetCount().map_err(|e| dbg_log(&format!("  GetCount: {e}"))).ok()?;
        dbg_log(&format!("  selection: {n} element(s)"));
        if n == 0 {
            return None;
        }
        let item = items.GetItemAt(0).ok()?;
        let name = item.GetDisplayName(SIGDN_FILESYSPATH).map_err(|e| dbg_log(&format!("  GetDisplayName: {e}"))).ok()?;
        let path = name.to_string().ok().map(PathBuf::from);
        CoTaskMemFree(Some(name.0 as *const _));
        path
    }
}

/// Le Bureau n'est pas une fenêtre d'Explorateur : sa vue s'obtient par FindWindowSW(CSIDL_DESKTOP).
fn desktop_selected_path(windows: &IShellWindows) -> Option<PathBuf> {
    unsafe {
        let mut hwnd = 0i32;
        let disp = windows
            .FindWindowSW(
                &VARIANT::from(CSIDL_DESKTOP as i32),
                &VARIANT::default(),
                SWC_DESKTOP,
                &mut hwnd,
                SWFO_NEEDDISPATCH,
            )
            .map_err(|e| dbg_log(&format!("  bureau: FindWindowSW: {e}")))
            .ok()?;
        let sp = disp.cast::<IServiceProvider>().map_err(|e| dbg_log(&format!("  bureau: IServiceProvider: {e}"))).ok()?;
        let sb = sp
            .QueryService::<IShellBrowser>(&SID_STopLevelBrowser)
            .map_err(|e| dbg_log(&format!("  bureau: QueryService: {e}")))
            .ok()?;
        let view = sb.QueryActiveShellView().map_err(|e| dbg_log(&format!("  bureau: QueryActiveShellView: {e}"))).ok()?;
        let fv = view.cast::<IFolderView>().map_err(|e| dbg_log(&format!("  bureau: IFolderView: {e}"))).ok()?;
        let r = first_selected(&fv);
        dbg_log(&format!("  bureau: selection -> {r:?}"));
        r
    }
}

pub fn is_desktop_class(class: &str) -> bool {
    matches!(class, "Progman" | "WorkerW")
}
