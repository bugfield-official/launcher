//! The player's reduced-motion preference. GPUI does not read it itself; with it set, GPUI's
//! animations show their end state at once.

/// Windows' "Animation effects" setting, off meaning the player wants less motion.
#[cfg(windows)]
pub fn reduced() -> bool {
    use windows::Win32::UI::WindowsAndMessaging::{
        SPI_GETCLIENTAREAANIMATION, SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS, SystemParametersInfoW,
    };
    use windows::core::BOOL;
    let mut animations = BOOL(1);
    let read = unsafe {
        SystemParametersInfoW(
            SPI_GETCLIENTAREAANIMATION,
            0,
            Some(std::ptr::from_mut(&mut animations).cast()),
            SYSTEM_PARAMETERS_INFO_UPDATE_FLAGS(0),
        )
    };
    read.is_ok() && !animations.as_bool()
}

/// Elsewhere no setting is read yet.
/// TODO: Goes once the launcher reads a reduced-motion setting on other systems.
#[cfg(not(windows))]
pub fn reduced() -> bool {
    false
}
