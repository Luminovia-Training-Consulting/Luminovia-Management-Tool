//! Random, non-sequential public reference. The unique index arbitrates
//! collisions, independently of the authenticated identity's primary key.
pub(crate) fn generate() -> Result<String, getrandom::Error> {
    let mut entropy = [0_u8; 10];
    getrandom::fill(&mut entropy)?;
    let mut id = String::with_capacity(27);
    id.push_str("LV");
    const HEX: &[u8; 16] = b"0123456789ABCDEF";
    for (position, byte) in entropy.into_iter().enumerate() {
        if position % 2 == 0 {
            id.push('-');
        }
        id.push(HEX[usize::from(byte >> 4)] as char);
        id.push(HEX[usize::from(byte & 15)] as char);
    }
    Ok(id)
}
