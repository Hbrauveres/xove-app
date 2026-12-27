//! What Windows and the browsers call the program.
#[test]
fn the_program_says_its_name() {
    let wide = |text: &str| -> Vec<u8> { text.encode_utf16().flat_map(u16::to_le_bytes).collect() };
    let program = std::fs::read(env!("CARGO_BIN_EXE_xove")).unwrap();
    let name = wide("FileDescription\0");
    let at = program.windows(name.len()).position(|part| part == name);
    let after = &program[at.expect("a description") + name.len()..][..16];
    let said = wide("Xovê\0");
    assert!(after.windows(said.len()).any(|part| part == said));
}
