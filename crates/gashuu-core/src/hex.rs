/// Encode each byte as two lowercase hexadecimal characters.
pub fn lower_hex(bytes: &[u8]) -> String {
    use std::fmt::Write;
    let mut hex = String::with_capacity(bytes.len() * 2);
    for byte in bytes {
        write!(hex, "{byte:02x}").expect("writing to a string");
    }
    hex
}

#[cfg(test)]
mod tests {
    #[test]
    fn encodes_lowercase_hex_with_leading_zeroes() {
        assert_eq!(super::lower_hex(&[0, 0xab, 0xff]), "00abff");
    }
}
