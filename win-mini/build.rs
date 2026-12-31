// Build an ICON group from the ICO directory using LLVM's COFF assembler.
// The standalone Windows GNU Rust toolchain doesn't ship windres.
use std::{env, fmt::Write, fs, path::PathBuf};
fn main() {
    println!("cargo:rerun-if-changed=assets/YUNYING.ico");
    let ico = fs::read("assets/YUNYING.ico").unwrap();
    let count = u16::from_le_bytes([ico[4], ico[5]]) as usize;
    let mut asm=String::from(".section .rsrc,\"dr\"\n.p2align 2\nroot:\n.zero 14\n.short 2\n.long 3,0x80000000+icons-root,14,0x80000000+groups-root\nicons:\n.zero 14\n");
    writeln!(asm, ".short {count}").unwrap();
    for id in 1..=count {
        writeln!(asm, ".long {id},0x80000000+lang{id}-root").unwrap();
    }
    asm.push_str("groups:\n.zero 14\n.short 1\n.long 1,0x80000000+lang0-root\n");
    let mut group = ico[..6].to_vec();
    let mut images = vec![];
    for (i, entry) in ico[6..].chunks_exact(16).take(count).enumerate() {
        group.extend_from_slice(&entry[..12]);
        group.extend_from_slice(&((i + 1) as u16).to_le_bytes());
        let offset = u32::from_le_bytes(entry[12..].try_into().unwrap()) as usize;
        let len = u32::from_le_bytes(entry[8..12].try_into().unwrap()) as usize;
        images.push(&ico[offset..offset + len]);
    }
    images.insert(0, &group);
    for (i, data) in images.iter().enumerate() {
        writeln!(asm,"lang{i}:\n.zero 14\n.short 1\n.long 0,entry{i}-root\nentry{i}:\n.rva data{i}\n.long {},0,0",data.len()).unwrap();
    }
    for (i, data) in images.iter().enumerate() {
        writeln!(asm, ".p2align 2\ndata{i}:").unwrap();
        for bytes in data.chunks(32) {
            writeln!(
                asm,
                ".byte {}",
                bytes
                    .iter()
                    .map(u8::to_string)
                    .collect::<Vec<_>>()
                    .join(",")
            )
            .unwrap();
        }
    }
    fs::write(
        PathBuf::from(env::var_os("OUT_DIR").unwrap()).join("icon.s"),
        asm,
    )
    .unwrap();
}
