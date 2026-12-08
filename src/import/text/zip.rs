//! 只放不壓縮項目（stored）的 ZIP：寫的時候本地檔頭就有 CRC-32 與大小（沒有 data descriptor）、沒有 extra field、
//! 不用 ZIP64；讀回來時確認這些都成立（Zen 文字 EPUB 的第 1 節）。

/// 本地檔頭、中央目錄、目錄結尾的簽名
const LOCAL: u32 = 0x0403_4b50;
const CENTRAL: u32 = 0x0201_4b50;
const END: u32 = 0x0605_4b50;
/// 解開需要的版本（1.0：stored）
const VERSION: u16 = 10;
/// MS-DOS 的日期：1980-01-01（時間固定，同樣的內容寫出同樣的檔）
const DOS_DATE: u16 = 0x0021;
const LOCAL_HEADER: usize = 30;
const CENTRAL_HEADER: usize = 46;
const END_RECORD: usize = 22;
/// general purpose flag 的 data descriptor 位元
const DATA_DESCRIPTOR: u16 = 1 << 3;

/// CRC-32（IEEE，ZIP 用的那個）
pub fn crc32(data: &[u8]) -> u32 {
    let mut crc = u32::MAX;
    for byte in data {
        crc ^= u32::from(*byte);
        for _ in 0..8 {
            crc = if crc & 1 == 1 { (crc >> 1) ^ 0xEDB8_8320 } else { crc >> 1 };
        }
    }
    !crc
}

fn push16(output: &mut Vec<u8>, value: u16) {
    output.extend_from_slice(&value.to_le_bytes());
}

fn push32(output: &mut Vec<u8>, value: u32) {
    output.extend_from_slice(&value.to_le_bytes());
}

fn small<T: TryFrom<usize>>(value: usize, what: &str) -> Result<T, String> {
    T::try_from(value).map_err(|_overflow| format!("{what} 太大（{value}），不用 ZIP64"))
}

/// 依序寫入 (路徑, 內容)
pub fn write(entries: &[(String, Vec<u8>)]) -> Result<Vec<u8>, String> {
    let mut output = Vec::new();
    let mut central = Vec::new();
    for (name, data) in entries {
        let offset: u32 = small(output.len(), "ZIP")?;
        let (size, length): (u32, u16) = (small(data.len(), name)?, small(name.len(), name)?);
        let crc = crc32(data);
        for (header, signature) in [(&mut output, LOCAL), (&mut central, CENTRAL)] {
            push32(header, signature);
            if signature == CENTRAL {
                push16(header, VERSION);
            }
            for value in [VERSION, 0, 0, 0, DOS_DATE] {
                push16(header, value);
            }
            for value in [crc, size, size] {
                push32(header, value);
            }
            push16(header, length);
            push16(header, 0);
            if signature == CENTRAL {
                for value in [0, 0, 0] {
                    push16(header, value);
                }
                push32(header, 0);
                push32(header, offset);
            }
            header.extend_from_slice(name.as_bytes());
        }
        output.extend_from_slice(data);
    }
    let (start, count): (u32, u16) = (small(output.len(), "ZIP")?, small(entries.len(), "項目數")?);
    let central_size: u32 = small(central.len(), "中央目錄")?;
    output.extend_from_slice(&central);
    push32(&mut output, END);
    for value in [0, 0, count, count] {
        push16(&mut output, value);
    }
    push32(&mut output, central_size);
    push32(&mut output, start);
    push16(&mut output, 0);
    Ok(output)
}

fn read16(data: &[u8], at: usize) -> Result<u16, String> {
    data.get(at..at + 2).and_then(|bytes| bytes.try_into().ok()).map(u16::from_le_bytes).ok_or_else(truncated)
}

fn read32(data: &[u8], at: usize) -> Result<u32, String> {
    data.get(at..at + 4).and_then(|bytes| bytes.try_into().ok()).map(u32::from_le_bytes).ok_or_else(truncated)
}

fn truncated() -> String {
    "ZIP 不完整".to_owned()
}

fn index(value: u32) -> Result<usize, String> {
    usize::try_from(value).map_err(|_overflow| truncated())
}

/// 讀回所有項目（中央目錄的順序）；有壓縮、data descriptor、extra field 或 CRC 不符時是錯誤
pub fn read(data: &[u8]) -> Result<Vec<(String, Vec<u8>)>, String> {
    let end = data.len().checked_sub(END_RECORD).ok_or_else(truncated)?;
    if read32(data, end)? != END {
        return Err("找不到 ZIP 的目錄結尾（或結尾有註解）".to_owned());
    }
    let count = read16(data, end + 10)?;
    let mut at = index(read32(data, end + 16)?)?;
    let mut entries = Vec::new();
    for _ in 0..count {
        if read32(data, at)? != CENTRAL {
            return Err("中央目錄壞了".to_owned());
        }
        let length = usize::from(read16(data, at + 28)?);
        let extra = usize::from(read16(data, at + 30)?) + usize::from(read16(data, at + 32)?);
        let name_bytes = data.get(at + CENTRAL_HEADER..at + CENTRAL_HEADER + length).ok_or_else(truncated)?;
        let name = String::from_utf8(name_bytes.to_vec()).map_err(|error| format!("路徑不是 UTF-8：{error}"))?;
        let local = index(read32(data, at + 42)?)?;
        at += CENTRAL_HEADER + length + extra;
        if read32(data, local)? != LOCAL {
            return Err(format!("{name} 的本地檔頭壞了"));
        }
        if read16(data, local + 6)? & DATA_DESCRIPTOR != 0 {
            return Err(format!("{name} 用了 data descriptor"));
        }
        if read16(data, local + 8)? != 0 {
            return Err(format!("{name} 有壓縮"));
        }
        if read16(data, local + 28)? != 0 {
            return Err(format!("{name} 有 extra field"));
        }
        let (crc, size) = (read32(data, local + 14)?, index(read32(data, local + 22)?)?);
        let start = local + LOCAL_HEADER + usize::from(read16(data, local + 26)?);
        let content = data.get(start..start + size).ok_or_else(truncated)?;
        if crc32(content) != crc {
            return Err(format!("{name} 的 CRC-32 不符"));
        }
        entries.push((name, content.to_vec()));
    }
    Ok(entries)
}
