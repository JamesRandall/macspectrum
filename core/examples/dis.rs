fn main() {
    let a: Vec<String> = std::env::args().collect();
    let d = std::fs::read(&a[1]).unwrap();
    let (mut at, end) = (usize::from_str_radix(&a[2], 16).unwrap(), usize::from_str_radix(&a[3], 16).unwrap());
    while at < end {
        let i = sinclair_core::disasm::disassemble(at as u16, &|x| d.get(x as usize).copied().unwrap_or(255), &|_| None);
        println!("{at:04X} {:<12} {}", i.bytes.iter().map(|b| format!("{b:02X}")).collect::<String>(), i.text);
        at += i.bytes.len();
    }
}
