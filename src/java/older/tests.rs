use super::*;
use std::collections::BTreeMap;

/// Turn what the test bots recorded (a folder of tools/javabot.py's: one file for each packet)
/// into the packets of older versions, for tools/older/Decode.java to read with the games' own
/// code: FLINT_RECORDING=<folder> FLINT_TURNED=<folder> [FLINT_PROTOCOLS=778,777], --ignored.
#[test]
#[ignore = "needs recordings"]
fn turn_recordings() {
    let (from, to) = (std::env::var("FLINT_RECORDING").unwrap(), std::env::var("FLINT_TURNED").unwrap());
    let only = std::env::var("FLINT_PROTOCOLS").unwrap_or_default();
    let mut files: Vec<_> = std::fs::read_dir(from).unwrap().map(|f| f.unwrap().path()).filter(|p| p.extension().is_some_and(|e| e == "bin")).collect();
    files.sort();
    for protocol in protocols().filter(|p| if only.is_empty() { *p >= OLDEST } else { only.split(',').any(|o| o == p.to_string()) }) {
        let mut o = Older::new(protocol).unwrap();
        let mut out = Vec::new();
        let mut wrong: BTreeMap<(String, &str), (usize, String)> = BTreeMap::new();
        let mut time = std::time::Duration::ZERO;
        for f in &files {
            let name = f.file_stem().unwrap().to_str().unwrap().to_string();
            let mut parts = name.split('_').skip(1);
            let (phase, id) = (parts.next().unwrap(), i32::from_str_radix(parts.next().unwrap(), 16).unwrap());
            let phase = match phase {
                "login" => Phase::Login,
                "config" => Phase::Configuration,
                _ => Phase::Play,
            };
            assert_eq!(o.out, phase, "{name}");
            let data = std::fs::read(f).unwrap();
            let at = std::time::Instant::now();
            let l = o.turned_out(id, &data);
            time += at.elapsed();
            let l = l.unwrap_or_else(|e| {
                let n = wrong.entry((format!("{phase:?} {id}"), e.0)).or_insert((0, name));
                n.0 += 1;
                std::mem::take(&mut o.more)
            });
            for b in l {
                out.push(phase as u8);
                out.extend_from_slice(&(b.len() as u32).to_be_bytes());
                out.extend_from_slice(&b);
            }
        }
        println!("{protocol}: {} packets, {} bytes, {time:?}", files.len(), out.len());
        for ((id, e), (n, first)) in wrong {
            println!("  {id}: {e} ({n} times, first {first})");
        }
        std::fs::write(format!("{to}/{protocol}.bin"), out).unwrap();
    }
}
