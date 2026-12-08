//! Filewinch's per-OS glue, kept pure where it can be so every OS's rules are tested on any OS:
//!
//! - [`dirs`]: where settings, sites, known hosts and caches live (from an injected environment).
//! - [`names`]: which file names Windows refuses, and the substitution downloads use for them.
//! - [`launch`]: opening a URL in the browser, revealing a file, and opening a file in the
//!   default app or the person's external editor.
//! - [`volumes`]: the disks and shares mounted now, for the pane's location menu.

pub mod dirs;
pub mod launch;
pub mod names;
pub mod volumes;
#[cfg(test)]
mod tests;

/// The desktop OS a rule is for. [`Os::CURRENT`] is the one this build runs on; tests pass
/// the others explicitly.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Os {
    Mac,
    Windows,
    /// Linux and other freedesktop systems (XDG folders, `xdg-open`).
    Linux,
}

impl Os {
    #[cfg(target_os = "macos")]
    pub const CURRENT: Os = Os::Mac;
    #[cfg(windows)]
    pub const CURRENT: Os = Os::Windows;
    #[cfg(not(any(target_os = "macos", windows)))]
    pub const CURRENT: Os = Os::Linux;

    /// What the app calls this computer in pane titles and menus ("Download to This Mac").
    pub fn this_computer(self) -> &'static str {
        match self {
            Os::Mac => "This Mac",
            Os::Windows | Os::Linux => "This Computer",
        }
    }

    /// Where saved passwords go, for hints like "Stored in your Keychain".
    pub fn secret_store(self) -> &'static str {
        match self {
            Os::Mac => "your Keychain",
            Os::Windows => "Windows Credential Manager",
            Os::Linux => "your keyring",
        }
    }

    /// The file manager, for "Show in Finder" and messages.
    pub fn file_manager(self) -> &'static str {
        match self {
            Os::Mac => "Finder",
            Os::Windows => "File Explorer",
            Os::Linux => "Files",
        }
    }
}

/// The app id on every OS: macOS bundle identifier, Wayland app id / X11 WM class,
/// Windows AppUserModelID, and the secret store's service name.
pub const APP_ID: &str = "app.xpdt.filewinch";

/// Whether this process runs from an MSIX package (the Microsoft Store build). Windows then
/// gives it the package's AppUserModelID and installs it read-only under
/// `C:\Program Files\WindowsApps`. Always false off Windows.
pub fn is_packaged() -> bool {
    package_family_name().is_some()
}

/// The MSIX package family name (`<Identity Name>_<publisher hash>`) when this process runs from
/// a package, else `None` (always `None` off Windows). [`dirs::Dirs::current`] uses it to put
/// the cache in the package's own `LocalCache` folder.
pub fn package_family_name() -> Option<String> {
    #[cfg(windows)]
    {
        use windows_sys::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_SUCCESS};
        use windows_sys::Win32::Storage::Packaging::Appx::GetCurrentPackageFamilyName;
        let mut len = 0u32;
        // SAFETY: a zero length with a null buffer only asks for the size (in UTF-16 units,
        // the NUL included); APPMODEL_ERROR_NO_PACKAGE means no package.
        if unsafe { GetCurrentPackageFamilyName(&mut len, std::ptr::null_mut()) } != ERROR_INSUFFICIENT_BUFFER || len == 0 {
            return None;
        }
        let mut buf = vec![0u16; len as usize];
        // SAFETY: `buf` holds `len` UTF-16 units, as `len` says.
        if unsafe { GetCurrentPackageFamilyName(&mut len, buf.as_mut_ptr()) } != ERROR_SUCCESS {
            return None;
        }
        let end = buf.iter().position(|&c| c == 0).unwrap_or(buf.len());
        let name = String::from_utf16(&buf[..end]).ok()?;
        (!name.is_empty()).then_some(name)
    }
    #[cfg(not(windows))]
    None
}

/// Tells Windows this process is [`APP_ID`], so the taskbar groups its windows under the
/// Start Menu shortcut's icon. Elsewhere does nothing (Rune sets the Wayland app id). Packaged
/// ([`is_packaged`]) it does nothing too: the package's own id is the one pins and the Start
/// Menu tile use, and overriding it splits the taskbar group.
pub fn register_app_id() {
    #[cfg(windows)]
    if !is_packaged() {
        let wide: Vec<u16> = APP_ID.encode_utf16().chain(Some(0)).collect();
        // SAFETY: `wide` is NUL-terminated and outlives the call.
        unsafe {
            windows_sys::Win32::UI::Shell::SetCurrentProcessExplicitAppUserModelID(wide.as_ptr());
        }
    }
}
