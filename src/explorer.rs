//! Récupère le premier fichier sélectionné dans la fenêtre Explorateur au premier plan.

use std::path::PathBuf;
use windows::core::Interface;
use windows::Win32::Foundation::HWND;
use windows::Win32::System::Com::{CoCreateInstance, CoTaskMemFree, IServiceProvider, CLSCTX_ALL};
use windows::Win32::System::Variant::VARIANT;
use windows::Win32::UI::Shell::{
    IFolderView, IShellBrowser, IShellItemArray, IShellWindows, IWebBrowserApp, ShellWindows,
    SID_STopLevelBrowser, SIGDN_FILESYSPATH, SVGIO_SELECTION,
};

/// À appeler depuis un thread où COM est initialisé.
pub fn selected_path(foreground: HWND) -> Option<PathBuf> {
    unsafe {
        let windows: IShellWindows = CoCreateInstance(&ShellWindows, None, CLSCTX_ALL).ok()?;
        let count = windows.Count().ok()?;
        for i in 0..count {
            let Ok(disp) = windows.Item(&VARIANT::from(i)) else { continue };
            let Ok(browser) = disp.cast::<IWebBrowserApp>() else { continue };
            let Ok(h) = browser.HWND() else { continue };
            if h.0 as isize != foreground.0 as isize {
                continue;
            }
            let sp: IServiceProvider = browser.cast().ok()?;
            let sb: IShellBrowser = sp.QueryService(&SID_STopLevelBrowser).ok()?;
            let view = sb.QueryActiveShellView().ok()?;
            let fv: IFolderView = view.cast().ok()?;
            let items: IShellItemArray = fv.Items(SVGIO_SELECTION).ok()?;
            if items.GetCount().ok()? == 0 {
                return None;
            }
            let item = items.GetItemAt(0).ok()?;
            let name = item.GetDisplayName(SIGDN_FILESYSPATH).ok()?;
            let path = name.to_string().ok().map(PathBuf::from);
            CoTaskMemFree(Some(name.0 as *const _));
            return path;
        }
        None
    }
}
