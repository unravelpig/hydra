//! The screen's resolution, changed for as long as a game runs. The change
//! is a temporary one (Windows undoes it when Hydra ends) and never written
//! to the system's settings.

/// The resolutions of the main screen in its own shape, the largest first.
pub fn sizes() -> Vec<(u32, u32)> {
    if let Some(demo) = demo() {
        return demo;
    }
    #[cfg(windows)]
    {
        let own = imp::registered();
        pick(imp::modes(), own)
    }
    #[cfg(not(windows))]
    {
        Vec::new()
    }
}

fn demo() -> Option<Vec<(u32, u32)>> {
    std::env::var("HYDRA_SYSTEM_DEMO")
        .is_ok_and(|v| v == "1")
        .then(|| vec![(1920, 1200), (1680, 1050), (1440, 900), (1280, 800)])
}

/// Sets the main screen's resolution, at the rate it has.
pub fn set(width: u32, height: u32) -> Result<(), String> {
    #[cfg(windows)]
    {
        imp::set(width, height)
    }
    #[cfg(not(windows))]
    {
        Err(format!("no way to set {width}x{height} here"))
    }
}

/// Back to the resolution of the system's settings.
pub fn restore() -> Result<(), String> {
    #[cfg(windows)]
    {
        imp::restore()
    }
    #[cfg(not(windows))]
    {
        Ok(())
    }
}

/// `modes` in the shape of `own`, no larger than it and no smaller than a
/// game can use, the largest first.
#[cfg_attr(not(windows), allow(dead_code))]
fn pick(modes: Vec<(u32, u32)>, own: Option<(u32, u32)>) -> Vec<(u32, u32)> {
    let Some((own_w, own_h)) = own.filter(|(w, h)| *w > 0 && *h > 0) else {
        return Vec::new();
    };
    let shape = |w: u32, h: u32| f64::from(w) / f64::from(h);
    let mut sizes: Vec<(u32, u32)> = modes
        .into_iter()
        .filter(|(w, h)| *h >= 600 && *w <= own_w && *h <= own_h)
        .filter(|(w, h)| (shape(*w, *h) / shape(own_w, own_h) - 1.).abs() < 0.02)
        .collect();
    sizes.sort_by(|a, b| b.cmp(a));
    sizes.dedup();
    sizes
}

#[cfg(windows)]
mod imp {
    use windows::Win32::Graphics::Gdi::{
        CDS_FULLSCREEN, CDS_TYPE, ChangeDisplaySettingsExW, DEVMODEW, DISP_CHANGE_SUCCESSFUL,
        DM_PELSHEIGHT, DM_PELSWIDTH, ENUM_CURRENT_SETTINGS, ENUM_DISPLAY_SETTINGS_MODE,
        ENUM_REGISTRY_SETTINGS, EnumDisplaySettingsW,
    };
    use windows::core::PCWSTR;

    fn mode(which: ENUM_DISPLAY_SETTINGS_MODE) -> Option<DEVMODEW> {
        let mut mode = DEVMODEW {
            dmSize: std::mem::size_of::<DEVMODEW>() as u16,
            ..Default::default()
        };
        // SAFETY: the main screen's mode into a struct with its size set.
        unsafe { EnumDisplaySettingsW(PCWSTR::null(), which, &mut mode) }
            .as_bool()
            .then_some(mode)
    }

    pub fn registered() -> Option<(u32, u32)> {
        mode(ENUM_REGISTRY_SETTINGS).map(|m| (m.dmPelsWidth, m.dmPelsHeight))
    }

    pub fn modes() -> Vec<(u32, u32)> {
        (0..2000)
            .map_while(|index| mode(ENUM_DISPLAY_SETTINGS_MODE(index)))
            .map(|m| (m.dmPelsWidth, m.dmPelsHeight))
            .collect()
    }

    pub fn set(width: u32, height: u32) -> Result<(), String> {
        let mut to = mode(ENUM_CURRENT_SETTINGS).ok_or("the screen's mode is not known")?;
        if (to.dmPelsWidth, to.dmPelsHeight) == (width, height) {
            return Ok(());
        }
        to.dmPelsWidth = width;
        to.dmPelsHeight = height;
        // (the rate stays the driver's choice for that size)
        to.dmFields = DM_PELSWIDTH | DM_PELSHEIGHT;
        // SAFETY: a mode of this screen, for as long as this program runs.
        let answer = unsafe {
            ChangeDisplaySettingsExW(PCWSTR::null(), Some(&to), None, CDS_FULLSCREEN, None)
        };
        if answer == DISP_CHANGE_SUCCESSFUL {
            Ok(())
        } else {
            Err(format!("{width}x{height} refused ({})", answer.0))
        }
    }

    pub fn restore() -> Result<(), String> {
        // SAFETY: no mode: the one of the system's settings.
        let answer =
            unsafe { ChangeDisplaySettingsExW(PCWSTR::null(), None, None, CDS_TYPE(0), None) };
        if answer == DISP_CHANGE_SUCCESSFUL {
            Ok(())
        } else {
            Err(format!("the screen did not go back ({})", answer.0))
        }
    }
}

#[cfg(test)]
mod tests {
    use super::pick;

    #[test]
    fn sizes_of_the_screens_shape() {
        let modes = vec![
            (1920, 1200),
            (1920, 1200),
            (1920, 1080),
            (1280, 800),
            (1440, 900),
            (640, 400),
            (2560, 1600),
        ];
        assert_eq!(
            pick(modes.clone(), Some((1920, 1200))),
            [(1920, 1200), (1440, 900), (1280, 800)]
        );
        assert!(pick(modes, None).is_empty());
    }
}
