//! Stands in for `dlltool` where no assembler is installed: turns the .def file rustc writes into
//! an import library laid out the way GNU ld expects (a head, one object per function, a tail).
//! Only needed to build with the self-contained GNU toolchain; x86-64 only.

#[derive(Default)]
struct Section {
    name: &'static str,
    data: Vec<u8>,
    flags: u32,
    /// offset, symbol, kind
    relocs: Vec<(u32, usize, u16)>,
}

#[derive(Default)]
struct Object {
    sections: Vec<Section>,
    /// name, section number (0 = somewhere else), value, storage class
    symbols: Vec<(String, i16, u32, u8)>,
}

const RVA: u16 = 3;
const REL32: u16 = 4;
const IDATA4: u32 = 0xC030_0040;
const IDATA8: u32 = 0xC040_0040;
const IDATA2: u32 = 0xC020_0040;
const TEXT: u32 = 0x6030_0020;

impl Object {
    fn section(&mut self, name: &'static str, flags: u32, data: Vec<u8>) -> usize {
        self.sections.push(Section { name, data, flags, relocs: vec![] });
        self.sections.len() - 1
    }
    fn symbol(&mut self, name: &str, section: i16, class: u8) -> usize {
        self.symbols.push((name.to_string(), section, 0, class));
        self.symbols.len() - 1
    }
    fn bytes(&self) -> Vec<u8> {
        let head = 20 + 40 * self.sections.len();
        let mut body = vec![];
        let mut table = vec![];
        for s in &self.sections {
            let raw = head + body.len();
            body.extend(&s.data);
            let rel = head + body.len();
            for (off, sym, kind) in &s.relocs {
                body.extend(off.to_le_bytes());
                body.extend((*sym as u32).to_le_bytes());
                body.extend(kind.to_le_bytes());
            }
            let mut name = s.name.as_bytes().to_vec();
            name.resize(8, 0);
            table.extend(name);
            table.extend([0u8; 8]);
            table.extend((s.data.len() as u32).to_le_bytes());
            table.extend((if s.data.is_empty() { 0 } else { raw as u32 }).to_le_bytes());
            table.extend((if s.relocs.is_empty() { 0 } else { rel as u32 }).to_le_bytes());
            table.extend(0u32.to_le_bytes());
            table.extend((s.relocs.len() as u16).to_le_bytes());
            table.extend(0u16.to_le_bytes());
            table.extend(s.flags.to_le_bytes());
        }
        let mut o = vec![];
        o.extend(0x8664u16.to_le_bytes());
        o.extend((self.sections.len() as u16).to_le_bytes());
        o.extend(0u32.to_le_bytes());
        o.extend(((head + body.len()) as u32).to_le_bytes());
        o.extend((self.symbols.len() as u32).to_le_bytes());
        o.extend([0u8; 4]);
        o.extend(table);
        o.extend(body);
        let mut strings = vec![];
        for (name, section, value, class) in &self.symbols {
            if name.len() <= 8 {
                let mut n = name.as_bytes().to_vec();
                n.resize(8, 0);
                o.extend(n);
            } else {
                o.extend(0u32.to_le_bytes());
                o.extend((4 + strings.len() as u32).to_le_bytes());
                strings.extend(name.as_bytes());
                strings.push(0);
            }
            o.extend(value.to_le_bytes());
            o.extend(section.to_le_bytes());
            o.extend(0u16.to_le_bytes());
            o.extend([*class, 0]);
        }
        o.extend((4 + strings.len() as u32).to_le_bytes());
        o.extend(strings);
        o
    }
    fn exported(&self) -> impl Iterator<Item = &str> {
        self.symbols.iter().filter(|s| s.1 > 0 && s.3 == 2).map(|s| s.0.as_str())
    }
}

fn entry(name: &str) -> String {
    let mut v = name.to_string();
    v.truncate(16);
    format!("{v:<16}")
}

fn member(name: &str, size: usize) -> Vec<u8> {
    format!("{}{:<12}{:<6}{:<6}{:<8}{:<10}`\n", entry(name), 0, 0, 0, 644, size).into_bytes()
}

fn archive(objects: &[(String, Object)]) -> Vec<u8> {
    let mut names = String::new();
    let mut refs = vec![];
    for (n, _) in objects {
        refs.push(format!("/{}", names.len()));
        names += &format!("{n}/\n");
    }
    if names.len() % 2 == 1 {
        names.push('\n');
    }
    let blobs: Vec<Vec<u8>> = objects.iter().map(|o| o.1.bytes()).collect();
    let count: usize = objects.iter().map(|o| o.1.exported().count()).sum();
    let text: usize = objects.iter().flat_map(|o| o.1.exported()).map(|s| s.len() + 1).sum();
    let mut index_len = 4 + 4 * count + text;
    index_len += index_len % 2;
    let mut at = 8 + 60 + index_len + 60 + names.len();
    let (mut offs, mut syms) = (vec![], vec![]);
    for ((_, o), b) in objects.iter().zip(&blobs) {
        for s in o.exported() {
            offs.extend((at as u32).to_be_bytes());
            syms.extend(s.as_bytes());
            syms.push(0);
        }
        at += 60 + b.len() + b.len() % 2;
    }
    let mut out = b"!<arch>\n".to_vec();
    out.extend(member("/", index_len));
    let mut index = (count as u32).to_be_bytes().to_vec();
    index.extend(offs);
    index.extend(syms);
    index.resize(index_len, 0);
    out.extend(index);
    out.extend(member("//", names.len()));
    out.extend(names.as_bytes());
    for (r, b) in refs.iter().zip(&blobs) {
        out.extend(member(r, b.len()));
        out.extend(b);
        if b.len() % 2 == 1 {
            out.push(b'\n');
        }
    }
    out
}

fn main() {
    let args: Vec<String> = std::env::args().collect();
    let after = |f: &str| args.iter().position(|a| a == f).and_then(|i| args.get(i + 1)).cloned();
    let need = |f: &str| after(f).unwrap_or_else(|| panic!("{f} is missing"));
    let (def, dll, out) = (need("-d"), need("-D"), need("-l"));
    let prefix = after("--temp-prefix").unwrap_or_else(|| dll.clone());
    let text = std::fs::read_to_string(&def).expect("def");
    // Every library needs its own head, also when two crates import from the same DLL.
    let mut hash = 0xcbf2_9ce4_8422_2325u64;
    for b in text.bytes().chain(out.bytes()).chain(dll.bytes()) {
        hash = (hash ^ b as u64).wrapping_mul(0x0100_0000_01b3);
    }
    let id: String = format!("{dll}_{hash:016x}").chars().map(|c| if c.is_ascii_alphanumeric() { c } else { '_' }).collect();
    let (head_sym, name_sym) = (format!("_head_{id}"), format!("{id}_iname"));

    let mut head = Object::default();
    let d = head.section(".idata$2", IDATA4, vec![0; 20]);
    head.section(".idata$5", IDATA8, vec![]);
    head.section(".idata$4", IDATA8, vec![]);
    let first = head.symbol(".idata$5", 2, 3);
    let lookup = head.symbol(".idata$4", 3, 3);
    head.symbol(&head_sym, 1, 2);
    let name = head.symbol(&name_sym, 0, 2);
    head.sections[d].relocs = vec![(0, lookup, RVA), (12, name, RVA), (16, first, RVA)];
    let mut objects = vec![(format!("{prefix}h.o"), head)];

    let lines = text.lines().map(str::trim).filter(|l| !l.is_empty() && *l != "EXPORTS" && !l.starts_with("LIBRARY"));
    for (k, l) in lines.enumerate() {
        let mut p = l.split_whitespace();
        let spec = p.next().unwrap_or_default().replace('"', "");
        // "symbol = name_in_dll" or just "symbol"
        let rest: Vec<&str> = p.collect();
        let (sym, real) = match rest.first() {
            Some(&"=") => (spec.clone(), rest[1].replace('"', "")),
            _ => spec.split_once('=').map(|(a, b)| (a.to_string(), b.to_string())).unwrap_or((spec.clone(), spec.clone())),
        };
        let ordinal = rest.iter().find_map(|r| r.strip_prefix('@')).and_then(|n| n.parse::<u16>().ok());
        let by_number = rest.contains(&"NONAME").then_some(ordinal).flatten();
        let mut o = Object::default();
        let code = (!rest.contains(&"DATA")).then(|| o.section(".text", TEXT, vec![0xFF, 0x25, 0, 0, 0, 0, 0x90, 0x90]));
        let link = o.section(".idata$7", IDATA4, vec![0; 4]);
        let thunk = by_number.map_or(vec![0; 8], |n| ((1u64 << 63) | n as u64).to_le_bytes().to_vec());
        let iat = o.section(".idata$5", IDATA8, thunk.clone());
        let ilt = o.section(".idata$4", IDATA8, thunk);
        let head = o.symbol(&head_sym, 0, 2);
        o.sections[link].relocs.push((0, head, RVA));
        let imp = o.symbol(&format!("__imp_{sym}"), iat as i16 + 1, 2);
        if let Some(c) = code {
            o.symbol(&sym, c as i16 + 1, 2);
            o.sections[c].relocs.push((2, imp, REL32));
        }
        if by_number.is_none() {
            let mut hint = 0u16.to_le_bytes().to_vec();
            hint.extend(real.as_bytes());
            hint.push(0);
            if hint.len() % 2 == 1 {
                hint.push(0);
            }
            let names = o.section(".idata$6", IDATA2, hint);
            let s = o.symbol(".idata$6", names as i16 + 1, 3);
            o.sections[iat].relocs.push((0, s, RVA));
            o.sections[ilt].relocs.push((0, s, RVA));
        }
        objects.push((format!("{prefix}s{k:05}.o"), o));
    }

    let mut tail = Object::default();
    tail.section(".idata$4", IDATA8, vec![0; 8]);
    tail.section(".idata$5", IDATA8, vec![0; 8]);
    let mut n = dll.as_bytes().to_vec();
    n.push(0);
    while n.len() % 4 != 0 {
        n.push(0);
    }
    let s = tail.section(".idata$7", IDATA4, n);
    tail.symbol(&name_sym, s as i16 + 1, 2);
    objects.push((format!("{prefix}t.o"), tail));
    std::fs::write(&out, archive(&objects)).expect("write");
}
