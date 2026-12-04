//! Reads the file list of an NTFS volume straight from its master file
//! table with `FSCTL_ENUM_USN_DATA`: about a second for a million files,
//! instead of walking every folder. Opening a volume needs administrator
//! rights, so callers fall back to a folder walk when this fails.

use lunar_core::ntfs::MftRecord;
use windows::core::HSTRING;
use windows::Win32::Foundation::{CloseHandle, ERROR_HANDLE_EOF, GENERIC_READ, HANDLE};
use windows::Win32::Storage::FileSystem::{
    CreateFileW, GetVolumeInformationW, FILE_FLAGS_AND_ATTRIBUTES, FILE_SHARE_READ, FILE_SHARE_WRITE, OPEN_EXISTING,
};
use windows::Win32::System::Ioctl::{FSCTL_ENUM_USN_DATA, MFT_ENUM_DATA_V0};
use windows::Win32::System::IO::DeviceIoControl;

struct Volume(HANDLE);

impl Drop for Volume {
    fn drop(&mut self) {
        unsafe {
            let _ = CloseHandle(self.0);
        }
    }
}

/// True when `drive` (like `"C:"`) is formatted NTFS.
pub fn is_ntfs(drive: &str) -> bool {
    let root = HSTRING::from(format!("{}\\", drive.trim_end_matches('\\')));
    let mut fs = [0u16; 32];
    let ok = unsafe { GetVolumeInformationW(&root, None, None, None, None, Some(&mut fs)) }.is_ok();
    ok && String::from_utf16_lossy(&fs).trim_end_matches('\0').eq_ignore_ascii_case("NTFS")
}

/// Every file and folder record of `drive` (like `"C:"`).
pub fn scan(drive: &str) -> windows::core::Result<Vec<MftRecord>> {
    let path = HSTRING::from(format!("\\\\.\\{}", drive.trim_end_matches('\\')));
    let handle = unsafe {
        CreateFileW(
            &path,
            GENERIC_READ.0,
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            None,
            OPEN_EXISTING,
            FILE_FLAGS_AND_ATTRIBUTES(0),
            None,
        )?
    };
    let volume = Volume(handle);
    let mut input = MFT_ENUM_DATA_V0 { StartFileReferenceNumber: 0, LowUsn: 0, HighUsn: i64::MAX };
    let mut buf = vec![0u8; 1 << 20];
    let mut out = Vec::with_capacity(1 << 18);
    loop {
        let mut returned = 0u32;
        let result = unsafe {
            DeviceIoControl(
                volume.0,
                FSCTL_ENUM_USN_DATA,
                Some(&input as *const _ as *const _),
                size_of::<MFT_ENUM_DATA_V0>() as u32,
                Some(buf.as_mut_ptr() as *mut _),
                buf.len() as u32,
                Some(&mut returned),
                None,
            )
        };
        if let Err(e) = result {
            if e.code() == ERROR_HANDLE_EOF.to_hresult() {
                break;
            }
            return Err(e);
        }
        let data = &buf[..returned as usize];
        if data.len() < 8 {
            break;
        }
        input.StartFileReferenceNumber = u64::from_le_bytes(data[..8].try_into().unwrap_or_default());
        parse_records(&data[8..], &mut out);
    }
    Ok(out)
}

/// Parses a run of `USN_RECORD_V2` structures.
fn parse_records(mut data: &[u8], out: &mut Vec<MftRecord>) {
    let u16_at = |d: &[u8], o: usize| u16::from_le_bytes([d[o], d[o + 1]]);
    let u32_at = |d: &[u8], o: usize| u32::from_le_bytes(d[o..o + 4].try_into().unwrap_or_default());
    let u64_at = |d: &[u8], o: usize| u64::from_le_bytes(d[o..o + 8].try_into().unwrap_or_default());
    while data.len() >= 60 {
        let len = u32_at(data, 0) as usize;
        if len < 60 || len > data.len() {
            break;
        }
        let rec = &data[..len];
        // Only version 2 records carry 64-bit references (NTFS).
        if u16_at(rec, 4) == 2 {
            let name_len = u16_at(rec, 56) as usize;
            let name_off = u16_at(rec, 58) as usize;
            if name_off + name_len <= len {
                let units: Vec<u16> = rec[name_off..name_off + name_len]
                    .chunks_exact(2)
                    .map(|c| u16::from_le_bytes([c[0], c[1]]))
                    .collect();
                out.push(MftRecord {
                    frn: u64_at(rec, 8),
                    parent: u64_at(rec, 16),
                    name: String::from_utf16_lossy(&units),
                    attributes: u32_at(rec, 52),
                });
            }
        }
        data = &data[len..];
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn record(frn: u64, parent: u64, attrs: u32, name: &str) -> Vec<u8> {
        let units: Vec<u16> = name.encode_utf16().collect();
        let len = (60 + units.len() * 2).div_ceil(8) * 8;
        let mut r = vec![0u8; len];
        r[0..4].copy_from_slice(&(len as u32).to_le_bytes());
        r[4..6].copy_from_slice(&2u16.to_le_bytes());
        r[8..16].copy_from_slice(&frn.to_le_bytes());
        r[16..24].copy_from_slice(&parent.to_le_bytes());
        r[52..56].copy_from_slice(&attrs.to_le_bytes());
        r[56..58].copy_from_slice(&((units.len() * 2) as u16).to_le_bytes());
        r[58..60].copy_from_slice(&60u16.to_le_bytes());
        for (i, u) in units.iter().enumerate() {
            r[60 + i * 2..62 + i * 2].copy_from_slice(&u.to_le_bytes());
        }
        r
    }

    #[test]
    fn parses_v2_records() {
        let mut data = record(42, 5, 0x10, "Documentos");
        data.extend(record(43, 42, 0x20, "relatório.pdf"));
        let mut out = Vec::new();
        parse_records(&data, &mut out);
        assert_eq!(out.len(), 2);
        assert_eq!(out[1].name, "relatório.pdf");
        assert_eq!(out[1].parent, 42);
        assert!(out[0].is_dir());
    }
}
