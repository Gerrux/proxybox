//! Официальный ZIP Helium устанавливается по требованию в каталог пользователя.
//! Версия и контрольная сумма закреплены вместе, чтобы ZIP с обновившегося
//! сервера не мог незаметно подменить исполняемый файл.

use sha2::{Digest, Sha256};
use std::{
    fs::{self, File, OpenOptions},
    io::{self, Read, Write},
    path::{Component, Path, PathBuf},
    time::{Duration, Instant},
};

#[cfg(test)]
mod tests;

pub(super) const VERSION: &str = "0.23.4.1";
const PACKAGE: &str = "helium_0.23.4.1_x64-windows";
pub(super) const SIZE: u64 = 203_330_761;
const SHA256: &str = "62efd7189eb74c92493050660934dfdd51e1bd83a2343a3f3d38e5eebaacbb25";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Progress {
    Preparing,
    Downloading(u64),
    Verifying,
    Extracting,
}

fn engine_root() -> io::Result<PathBuf> {
    let local = std::env::var_os("LOCALAPPDATA")
        .filter(|path| Path::new(path).is_absolute())
        .ok_or_else(|| io::Error::new(io::ErrorKind::NotFound, "LOCALAPPDATA"))?;
    Ok(PathBuf::from(local)
        .join("proxybox")
        .join("engines")
        .join("helium"))
}

pub(super) fn installed() -> Option<PathBuf> {
    let path = engine_root().ok()?.join(VERSION);
    complete(&path).then(|| path.join("chrome.exe"))
}

pub(super) fn ensure(mut report: impl FnMut(Progress)) -> io::Result<PathBuf> {
    ensure_at(&engine_root()?, &mut report)
}

fn ensure_at(root: &Path, report: &mut impl FnMut(Progress)) -> io::Result<PathBuf> {
    report(Progress::Preparing);
    fs::create_dir_all(root)?;
    // Один загрузчик на каталог, включая два окна ProxyBox и одновременный
    // запуск разных профилей. ОС снимает блокировку даже при падении процесса.
    let lock = OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(root.join("install.lock"))?;
    lock.lock()?;
    let installed = root.join(VERSION);
    if complete(&installed) {
        return Ok(installed.join("chrome.exe"));
    }

    let staging = tempfile::tempdir_in(root)?;
    let archive = staging.path().join("helium.zip");
    download(&archive, report)?;
    report(Progress::Extracting);
    extract(&archive, staging.path())?;
    let extracted = staging.path().join(PACKAGE);
    if !complete(&extracted) {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "incomplete Helium package",
        ));
    }
    // Под прежним именем может лежать лишь неполная сборка. Каталоги
    // пользовательских профилей находятся в browser/, отдельно от engines/.
    if installed.exists() {
        fs::rename(&installed, staging.path().join("incomplete"))?;
    }
    fs::rename(extracted, &installed)?;
    Ok(installed.join("chrome.exe"))
}

fn complete(dir: &Path) -> bool {
    ["chrome.exe", "chrome.dll", "resources.pak"]
        .iter()
        .all(|name| dir.join(name).is_file())
}

fn download(path: &Path, report: &mut impl FnMut(Progress)) -> io::Result<()> {
    report(Progress::Downloading(0));
    let config = ureq::Agent::config_builder()
        .https_only(true)
        .timeout_connect(Some(Duration::from_secs(15)))
        .timeout_global(Some(Duration::from_secs(600)))
        .build();
    let agent: ureq::Agent = config.into();
    let url = format!(
        "https://github.com/imputnet/helium-windows/releases/download/{VERSION}/{PACKAGE}.zip"
    );
    let mut response = agent.get(url).call().map_err(io::Error::other)?;
    let mut reader = response.body_mut().as_reader().take(SIZE + 1);
    let mut file = File::create(path)?;
    let mut hash = Sha256::new();
    let mut count = 0;
    let mut buffer = [0; 64 * 1024];
    let mut last_update = Instant::now();
    loop {
        let read = reader.read(&mut buffer)?;
        if read == 0 {
            break;
        }
        count += read as u64;
        hash.update(&buffer[..read]);
        file.write_all(&buffer[..read])?;
        if last_update.elapsed() >= Duration::from_millis(150) {
            report(Progress::Downloading(count.min(SIZE)));
            last_update = Instant::now();
        }
    }
    report(Progress::Verifying);
    if count != SIZE || format!("{:x}", hash.finalize()) != SHA256 {
        return Err(io::Error::new(
            io::ErrorKind::InvalidData,
            "Helium archive checksum mismatch",
        ));
    }
    Ok(())
}

fn extract(path: &Path, output: &Path) -> io::Result<()> {
    let mut archive = zip::ZipArchive::new(File::open(path)?)?;
    for index in 0..archive.len() {
        let mut entry = archive.by_index(index)?;
        let relative = entry.enclosed_name().filter(|path| {
            path.starts_with(PACKAGE)
                && path.components().all(|c| matches!(c, Component::Normal(_)))
        });
        let relative = relative.filter(|_| !entry.is_symlink()).ok_or_else(|| {
            io::Error::new(
                io::ErrorKind::InvalidData,
                "invalid entry in Helium archive",
            )
        })?;
        let destination = output.join(relative);
        if entry.is_dir() {
            fs::create_dir_all(destination)?;
        } else {
            fs::create_dir_all(destination.parent().expect("entry inside package"))?;
            io::copy(&mut entry, &mut File::create_new(destination)?)?;
        }
    }
    Ok(())
}
