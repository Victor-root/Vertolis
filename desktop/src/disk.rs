use std::fs::File;
use std::io::Write;
use std::os::windows::io::AsRawHandle;
use std::path::Path;
use std::ptr::null;
use std::ptr::null_mut;

use anyhow::Context;
use anyhow::Result;
use anyhow::bail;
use windows_sys::Win32::System::IO::DeviceIoControl;
use windows_sys::Win32::System::Ioctl::FSCTL_SET_SPARSE;

const SECTOR: u64 = 512;

/// Creates the disk that holds the apps and their data, unless it already exists.
///
/// The file is sparse: it takes space on the computer only as Android fills it.
pub fn create_data_disk(path: &Path, table: &Path) -> Result<()> {
    if path.exists() {
        return Ok(());
    }
    let table = std::fs::read(table).with_context(|| format!("cannot read {}", table.display()))?;
    let size = disk_size(&table)?;
    let partial = path.with_extension("partial");
    let mut disk = File::create(&partial).with_context(|| format!("cannot create {}", partial.display()))?;
    make_sparse(&disk)?;
    disk.set_len(size)?;
    disk.write_all(&table)?;
    disk.sync_all()?;
    drop(disk);
    std::fs::rename(&partial, path)?;
    Ok(())
}

/// Reads the size of the disk from its GPT header, which names the last sector.
fn disk_size(table: &[u8]) -> Result<u64> {
    let Some(header) = table.get(SECTOR as usize..2 * SECTOR as usize) else {
        bail!("the partition table is too short");
    };
    if !header.starts_with(b"EFI PART") {
        bail!("the partition table has no GPT header");
    }
    let last_sector = u64::from_le_bytes(header[32..40].try_into()?);
    Ok((last_sector + 1) * SECTOR)
}

fn make_sparse(file: &File) -> Result<()> {
    let mut returned = 0;
    // SAFETY: the handle belongs to `file`, the control code takes no buffer and `returned` outlives
    // the call, which is synchronous because the file was not opened for overlapped access.
    let done = unsafe {
        DeviceIoControl(
            file.as_raw_handle(),
            FSCTL_SET_SPARSE,
            null(),
            0,
            null_mut(),
            0,
            &mut returned,
            null_mut(),
        )
    };
    if done == 0 {
        return Err(std::io::Error::last_os_error()).context("the drive cannot hold a sparse file");
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn size_comes_from_the_last_sector() {
        let mut table = vec![0; 1024];
        table[512..520].copy_from_slice(b"EFI PART");
        table[544..552].copy_from_slice(&2047u64.to_le_bytes());
        assert_eq!(disk_size(&table).unwrap(), 1 << 20);
    }

    #[test]
    fn other_files_are_refused() {
        assert!(disk_size(&[0; 1024]).is_err());
        assert!(disk_size(&[]).is_err());
    }
}
