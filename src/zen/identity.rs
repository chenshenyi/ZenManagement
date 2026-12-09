//! 書的識別碼（跟 Zen 相同，見 Zen 的 `docs/formats.md`「書的識別碼」）：檔案大小（8 位元組 little-endian）
//! 接著檔案開頭最多 64 KiB，算 64 位元 FNV-1a，寫成 16 個小寫十六進位字元。

use std::fs::File;
use std::io::{self, Read as _};
use std::path::Path;

const HEAD_BYTES: u64 = 64 * 1024;
const OFFSET_BASIS: u64 = 0xcbf2_9ce4_8422_2325;
const PRIME: u64 = 0x0000_0100_0000_01b3;

fn fnv1a(hash: u64, bytes: &[u8]) -> u64 {
    bytes.iter().fold(hash, |hash, byte| (hash ^ u64::from(*byte)).wrapping_mul(PRIME))
}

/// 還沒寫成檔的內容的識別碼（跟寫成檔後 `of_file` 算的一樣）
pub fn of_bytes(bytes: &[u8]) -> String {
    let size = u64::try_from(bytes.len()).unwrap_or(u64::MAX);
    let head = bytes.get(..usize::try_from(HEAD_BYTES).unwrap_or(usize::MAX)).unwrap_or(bytes);
    format!("{:016x}", fnv1a(fnv1a(OFFSET_BASIS, &size.to_le_bytes()), head))
}

pub fn of_file(path: &Path) -> io::Result<String> {
    let file = File::open(path)?;
    let size = file.metadata()?.len();
    let mut head = Vec::new();
    file.take(HEAD_BYTES).read_to_end(&mut head)?;
    Ok(format!("{:016x}", fnv1a(fnv1a(OFFSET_BASIS, &size.to_le_bytes()), &head)))
}

#[cfg(test)]
mod tests {
    use std::fs;

    use super::*;

    #[test]
    fn file_and_bytes_agree_and_only_the_head_counts() {
        let directory = tempfile::tempdir().unwrap();
        let path = directory.path().join("書.pdf");
        let mut bytes = vec![7_u8; 100_000];
        fs::write(&path, &bytes).unwrap();
        let id = of_file(&path).unwrap();
        assert_eq!(id, of_bytes(&bytes));
        assert_eq!(id.len(), 16);
        bytes[90_000] = 8;
        assert_eq!(of_bytes(&bytes), id, "64 KiB 之後的內容不影響");
        bytes.push(0);
        assert_ne!(of_bytes(&bytes), id, "大小不同就不同");
        assert_eq!(of_bytes(b""), "a8c7f832281a39c5", "跟 Zen 的測試值相同");
    }
}
