//! Other programs' installers, for the updates a handheld takes without
//! leaving Hydra (graphics drivers): the download with its progress, who
//! signed it, and the installer itself, which asks for its own permission.

use std::path::Path;

/// PowerShell, without a console flashing.
#[cfg(windows)]
pub fn powershell(script: &str) -> std::process::Command {
    use std::os::windows::process::CommandExt;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    let mut command = hydra_core::process::command("powershell.exe");
    command
        .args(["-NoProfile", "-NonInteractive", "-ExecutionPolicy", "Bypass", "-Command"])
        .arg(format!(
            "[Console]::OutputEncoding = [Text.Encoding]::UTF8; {script}"
        ))
        .creation_flags(CREATE_NO_WINDOW);
    command
}

/// Downloads `url` to `file`, telling how far it is (0 to 1).
pub fn download(
    url: &str,
    size: u64,
    file: &Path,
    mut progress: impl FnMut(f32),
) -> Result<(), String> {
    use std::io::{Read, Write};
    if let Some(folder) = file.parent() {
        std::fs::create_dir_all(folder).map_err(|e| e.to_string())?;
        if let Ok(free) = fs2::available_space(folder)
            && free < size + (512 << 20)
        {
            return Err("not enough free space for the download".into());
        }
    }
    let mut response = hydra_update::client()
        .get(url)
        .send()
        .and_then(|r| r.error_for_status())
        .map_err(|e| e.to_string())?;
    let total = response.content_length().unwrap_or(size).max(1);
    let mut out = std::fs::File::create(file).map_err(|e| e.to_string())?;
    let mut buffer = vec![0u8; 256 * 1024];
    let (mut done, mut shown) = (0u64, 0u64);
    loop {
        let read = response.read(&mut buffer).map_err(|e| e.to_string())?;
        if read == 0 {
            break;
        }
        out.write_all(&buffer[..read]).map_err(|e| e.to_string())?;
        done += read as u64;
        let percent = done * 100 / total;
        if percent != shown {
            shown = percent;
            progress((percent as f32 / 100.).min(1.));
        }
    }
    if done < total {
        return Err("the download was cut short".into());
    }
    Ok(())
}

/// `file` has a valid signature of `publisher`.
#[cfg(windows)]
pub fn signed_by(file: &Path, publisher: &str) -> Result<(), String> {
    let output = powershell(
        "$s = Get-AuthenticodeSignature -LiteralPath $env:HYDRA_SETUP; \"$($s.Status)|$($s.SignerCertificate.Subject)\"",
    )
    .env("HYDRA_SETUP", file)
    .output()
    .map_err(|e| e.to_string())?;
    let text = String::from_utf8_lossy(&output.stdout).trim().to_string();
    match text.split_once('|') {
        Some(("Valid", subject)) if subject.contains(&format!("O={publisher}")) => Ok(()),
        _ => Err(format!("the installer is not signed by {publisher} ({text})")),
    }
}

/// Opens the installer and waits for it to end.
#[cfg(windows)]
pub fn run(file: &Path) -> Result<(), String> {
    // through the shell: a program that asks for administrator permission
    // cannot be started directly
    let status = powershell("Start-Process -FilePath $env:HYDRA_SETUP -Wait")
        .env("HYDRA_SETUP", file)
        .status()
        .map_err(|e| e.to_string())?;
    if status.success() {
        Ok(())
    } else {
        Err("the installer was not opened".into())
    }
}

#[cfg(not(windows))]
pub fn signed_by(_: &Path, _: &str) -> Result<(), String> {
    Err("Windows only".into())
}

#[cfg(not(windows))]
pub fn run(_: &Path) -> Result<(), String> {
    Err("Windows only".into())
}

/// Redraws Big Picture from a worker.
pub fn redraw() {
    crate::ui_thread::invoke(|cx| {
        if let Some(root) = crate::big_picture::root() {
            root.update(cx, |_, cx| cx.notify());
        }
    });
}

/// "32.0.101.9261" after "32.0.101.9150": number by number, a missing one
/// is 0.
pub fn newer(latest: &str, installed: &str) -> bool {
    let numbers = |version: &str| -> Vec<u64> {
        version
            .split(|c: char| !c.is_ascii_digit())
            .filter(|part| !part.is_empty())
            .map(|part| part.parse().unwrap_or(0))
            .collect()
    };
    let (mut a, mut b) = (numbers(latest), numbers(installed));
    let length = a.len().max(b.len());
    a.resize(length, 0);
    b.resize(length, 0);
    a > b
}

#[cfg(test)]
mod tests {
    use super::newer;

    #[test]
    fn versions() {
        assert!(newer("32.0.101.9261", "32.0.101.9150"));
        assert!(newer("1.0.10", "1.0.9.6"));
        assert!(!newer("1.0.9", "1.0.9.0"));
        assert!(!newer("32.0.101.9150", "32.0.101.9150"));
    }
}
