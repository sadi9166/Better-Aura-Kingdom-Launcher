//! Drive type detection (SSD vs rotational HDD) so bulk PKG reads can avoid random seeking on HDDs.

use std::path::Path;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum DriveKind {
    Ssd,
    Hdd,
    Unknown,
}

/// True when the backing storage benefits from reading one PKG file at a time sequentially.
pub fn sequential_pkg_io(kind: DriveKind) -> bool {
    kind == DriveKind::Hdd
}

#[cfg(windows)]
pub fn detect_drive(path: &Path) -> DriveKind {
    use std::ffi::c_void;
    use std::os::windows::ffi::OsStrExt;

    const FILE_SHARE_READ: u32 = 1;
    const FILE_SHARE_WRITE: u32 = 2;
    const OPEN_EXISTING: u32 = 3;
    const IOCTL_STORAGE_QUERY_PROPERTY: u32 = 0x002D_1400;
    const STORAGE_DEVICE_SEEK_PENALTY_PROPERTY: u32 = 7;
    const PROPERTY_STANDARD_QUERY: u32 = 0;

    #[repr(C)]
    struct StoragePropertyQuery {
        property_id: u32,
        query_type: u32,
        additional_parameters: [u8; 4],
    }

    #[repr(C)]
    struct DeviceSeekPenaltyDescriptor {
        version: u32,
        size: u32,
        incurs_seek_penalty: u8,
    }

    extern "system" {
        fn CreateFileW(
            file_name: *const u16,
            desired_access: u32,
            share_mode: u32,
            security_attributes: *const c_void,
            creation_disposition: u32,
            flags_and_attributes: u32,
            template_file: *mut c_void,
        ) -> *mut c_void;
        fn DeviceIoControl(
            device: *mut c_void,
            io_control_code: u32,
            in_buffer: *const c_void,
            in_buffer_size: u32,
            out_buffer: *mut c_void,
            out_buffer_size: u32,
            bytes_returned: *mut u32,
            overlapped: *mut c_void,
        ) -> i32;
        fn CloseHandle(handle: *mut c_void) -> i32;
    }

    let Ok(abs) = std::path::absolute(path) else {
        return DriveKind::Unknown;
    };
    let s = abs.to_string_lossy();
    let trimmed = s.strip_prefix(r"\\?\").unwrap_or(&s);
    let bytes = trimmed.as_bytes();
    if bytes.len() < 2 || !bytes[0].is_ascii_alphabetic() || bytes[1] != b':' {
        return DriveKind::Unknown;
    }
    let drive_letter = bytes[0].to_ascii_uppercase() as char;
    let vol = format!(r"\\.\{drive_letter}:");
    let wide: Vec<u16> = std::ffi::OsStr::new(&vol).encode_wide().chain(Some(0)).collect();

    unsafe {
        let handle = CreateFileW(
            wide.as_ptr(),
            0, // metadata-only query: works without admin rights
            FILE_SHARE_READ | FILE_SHARE_WRITE,
            std::ptr::null(),
            OPEN_EXISTING,
            0,
            std::ptr::null_mut(),
        );
        if handle.is_null() || handle == (-1isize) as *mut c_void {
            return DriveKind::Unknown;
        }
        let query = StoragePropertyQuery {
            property_id: STORAGE_DEVICE_SEEK_PENALTY_PROPERTY,
            query_type: PROPERTY_STANDARD_QUERY,
            additional_parameters: [0; 4],
        };
        let mut desc = DeviceSeekPenaltyDescriptor { version: 0, size: 0, incurs_seek_penalty: 0 };
        let mut returned = 0u32;
        let ok = DeviceIoControl(
            handle,
            IOCTL_STORAGE_QUERY_PROPERTY,
            (&query as *const StoragePropertyQuery).cast(),
            std::mem::size_of::<StoragePropertyQuery>() as u32,
            (&mut desc as *mut DeviceSeekPenaltyDescriptor).cast(),
            std::mem::size_of::<DeviceSeekPenaltyDescriptor>() as u32,
            &mut returned,
            std::ptr::null_mut(),
        );
        CloseHandle(handle);
        if ok == 0 || returned < std::mem::size_of::<DeviceSeekPenaltyDescriptor>() as u32 {
            return DriveKind::Unknown;
        }
        if desc.incurs_seek_penalty != 0 {
            DriveKind::Hdd
        } else {
            DriveKind::Ssd
        }
    }
}

#[cfg(not(windows))]
pub fn detect_drive(_path: &Path) -> DriveKind {
    DriveKind::Unknown
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn sequential_policy() {
        assert!(sequential_pkg_io(DriveKind::Hdd));
        assert!(!sequential_pkg_io(DriveKind::Ssd));
        assert!(!sequential_pkg_io(DriveKind::Unknown));
    }

    #[test]
    fn detect_drive_handles_missing_path() {
        let _ = detect_drive(Path::new(r"Z:\definitely\does\not\exist"));
    }
}
