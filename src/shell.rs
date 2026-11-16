//! Petites actions Shell Windows : application associée, ouvrir un fichier ou un dossier.

use std::path::Path;
use windows::core::{w, HSTRING, PCWSTR, PWSTR};
use windows::Win32::UI::Shell::{
    AssocQueryStringW, ShellExecuteW, ASSOCF_NONE, ASSOCSTR, ASSOCSTR_EXECUTABLE, ASSOCSTR_FRIENDLYAPPNAME,
};
use windows::Win32::UI::WindowsAndMessaging::SW_SHOWNORMAL;

fn assoc(ext: &str, what: ASSOCSTR) -> Option<String> {
    let mut buf = [0u16; 512];
    let mut len = buf.len() as u32;
    let res = unsafe {
        AssocQueryStringW(
            ASSOCF_NONE,
            what,
            &HSTRING::from(format!(".{ext}")),
            PCWSTR::null(),
            Some(PWSTR(buf.as_mut_ptr())),
            &mut len,
        )
    };
    if res.is_err() {
        return None;
    }
    let s = String::from_utf16_lossy(&buf[..(len as usize).saturating_sub(1)]);
    (!s.is_empty()).then_some(s)
}

/// Nom d'usage de l'application associée à l'extension (ex. « Bloc-notes »), si une vraie
/// application est associée (Windows répond « Sélectionner une application » sinon).
pub fn app_name_for(ext: &str) -> Option<String> {
    if ext.is_empty() {
        return None;
    }
    let exe = assoc(ext, ASSOCSTR_EXECUTABLE)?.to_ascii_lowercase();
    if exe.ends_with("openwith.exe") {
        return None;
    }
    assoc(ext, ASSOCSTR_FRIENDLYAPPNAME)
}

fn exec(verb: PCWSTR, path: &Path) {
    let p = HSTRING::from(path.to_string_lossy().as_ref());
    unsafe {
        ShellExecuteW(None, verb, &p, PCWSTR::null(), PCWSTR::null(), SW_SHOWNORMAL);
    }
}

/// Ouvre avec l'application par défaut (ou ouvre le dossier).
pub fn open(path: &Path) {
    exec(w!("open"), path);
}

/// Boîte « Ouvrir avec… » quand aucune application n'est associée.
pub fn open_with_dialog(path: &Path) {
    exec(w!("openas"), path);
}
