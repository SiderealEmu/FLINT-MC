//! What this machine is: its processor, the cores and the memory Flint may use.

/// The processor's cores that Flint may use: a container's limit and the cores a process is
/// held to count.
pub fn cores() -> usize {
    std::thread::available_parallelism().map_or(1, |n| n.get())
}

/// The memory Flint may use, in MB: all the machine has, or a container's limit. None, if the
/// system does not say.
pub fn memory_mb() -> Option<u64> {
    let all = installed()?;
    Some(limit().map_or(all, |l| l.min(all)) >> 20)
}

/// What the processor calls itself.
pub fn processor() -> String {
    let name = name().unwrap_or_default();
    // (Without what stands around the name, and what would not fit in a line.)
    let name: String = name.split_whitespace().collect::<Vec<_>>().join(" ").replace("(R)", "").replace("(TM)", "");
    let name: String = name.chars().filter(|c| !c.is_control()).take(80).collect();
    if name.is_empty() { format!("{} processor", std::env::consts::ARCH) } else { name }
}

/// The operating system and its version, by the names Java has for them ("Windows 11", "Mac OS X").
/// Of Linux it is the kernel's number alone: what follows it can be anything its maker likes.
pub fn system() -> (String, String) {
    let (name, version) = running().unwrap_or_else(|| (std::env::consts::OS.into(), String::new()));
    let number: String = version.chars().take_while(|c| c.is_ascii_digit() || *c == '.').collect();
    (name, number.trim_end_matches('.').to_string())
}

#[cfg(target_os = "linux")]
fn running() -> Option<(String, String)> {
    Some(("Linux".into(), std::fs::read_to_string("/proc/sys/kernel/osrelease").unwrap_or_default()))
}

#[cfg(target_os = "macos")]
fn running() -> Option<(String, String)> {
    let mut text = [0u8; 64];
    let len = asked(c"kern.osproductversion", &mut text).unwrap_or(0);
    Some(("Mac OS X".into(), String::from_utf8_lossy(&text[..len]).into_owned()))
}

#[cfg(windows)]
fn running() -> Option<(String, String)> {
    /// OSVERSIONINFOEXW.
    #[repr(C)]
    struct Version {
        length: u32,
        major: u32,
        minor: u32,
        build: u32,
        platform: u32,
        pack: [u16; 128],
        pack_number: [u16; 2],
        suite: u16,
        product: u8,
        reserved: u8,
    }
    #[link(name = "ntdll")]
    unsafe extern "system" {
        fn RtlGetVersion(v: *mut Version) -> i32;
    }
    let mut v = Version { length: size_of::<Version>() as u32, major: 0, minor: 0, build: 0, platform: 0, pack: [0; 128], pack_number: [0; 2], suite: 0, product: 0, reserved: 0 };
    // SAFETY: `v` is what the function fills in, and says how long it is.
    if unsafe { RtlGetVersion(&mut v) } != 0 {
        return None;
    }
    // (1: a workstation. Both kinds call themselves 10.0; the build tells which it is.)
    let name = match (v.product == 1, v.build) {
        (true, 22000..) => "Windows 11",
        (true, _) => "Windows 10",
        (false, 26100..) => "Windows Server 2025",
        (false, 20348..) => "Windows Server 2022",
        (false, 17763..) => "Windows Server 2019",
        (false, _) => "Windows Server 2016",
    };
    Some((name.into(), format!("{}.{}", v.major, v.minor)))
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn running() -> Option<(String, String)> {
    None
}

#[cfg(target_os = "linux")]
fn installed() -> Option<u64> {
    let info = std::fs::read_to_string("/proc/meminfo").ok()?;
    let line = info.lines().find_map(|l| l.strip_prefix("MemTotal:"))?;
    Some(line.split_whitespace().next()?.parse::<u64>().ok()? << 10)
}

/// The least that the control groups this process is in allow it (Docker's `--memory`, systemd's
/// `MemoryMax`, a hosting company's plan).
#[cfg(target_os = "linux")]
fn limit() -> Option<u64> {
    let groups = std::fs::read_to_string("/proc/self/cgroup").ok()?;
    limit_in(std::path::Path::new("/sys/fs/cgroup"), &groups)
}

/// The same, from what `/proc/self/cgroup` says and the folder the groups are in.
#[cfg(any(target_os = "linux", test))]
fn limit_in(root: &std::path::Path, groups: &str) -> Option<u64> {
    let mut least: Option<u64> = None;
    for line in groups.lines() {
        // "0::/path" (version 2), or "7:memory:/path".
        let mut parts = line.splitn(3, ':').skip(1);
        let (kinds, path) = (parts.next()?, parts.next()?);
        let (base, file) = match kinds {
            "" => (root.to_path_buf(), "memory.max"),
            k if k.split(',').any(|k| k == "memory") => (root.join("memory"), "memory.limit_in_bytes"),
            _ => continue,
        };
        // Every group around it has a say. (In a container the path may be the host's, and not be
        // there: the outermost one is the container's own then.)
        for group in std::path::Path::new(path.trim_start_matches('/')).ancestors() {
            let said = std::fs::read_to_string(base.join(group).join(file)).ok();
            // ("max", or a number beyond all memory: none.)
            if let Some(n) = said.and_then(|s| s.trim().parse::<u64>().ok()) {
                least = Some(least.map_or(n, |l| l.min(n)));
            }
        }
    }
    least
}

#[cfg(not(target_os = "linux"))]
fn limit() -> Option<u64> {
    None
}

#[cfg(target_os = "macos")]
fn asked(name: &std::ffi::CStr, into: &mut [u8]) -> Option<usize> {
    let mut len = into.len();
    // SAFETY: `into` has room for `len` bytes, and the last two arguments say nothing is set.
    let ok = unsafe { libc::sysctlbyname(name.as_ptr(), into.as_mut_ptr().cast(), &mut len, std::ptr::null_mut(), 0) } == 0;
    ok.then_some(len)
}

#[cfg(target_os = "macos")]
fn installed() -> Option<u64> {
    let mut n = [0u8; 8];
    (asked(c"hw.memsize", &mut n)? == 8).then(|| u64::from_ne_bytes(n))
}

#[cfg(windows)]
fn installed() -> Option<u64> {
    /// MEMORYSTATUSEX.
    #[repr(C)]
    #[derive(Default)]
    struct Status {
        length: u32,
        load: u32,
        total: u64,
        rest: [u64; 6],
    }
    #[link(name = "kernel32")]
    unsafe extern "system" {
        fn GlobalMemoryStatusEx(s: *mut Status) -> i32;
    }
    let mut s = Status { length: size_of::<Status>() as u32, ..Default::default() };
    // SAFETY: `s` is what the function fills in, and says how long it is.
    (unsafe { GlobalMemoryStatusEx(&mut s) } != 0).then_some(s.total)
}

#[cfg(not(any(target_os = "linux", target_os = "macos", windows)))]
fn installed() -> Option<u64> {
    None
}

#[cfg(target_os = "linux")]
fn name() -> Option<String> {
    let info = std::fs::read_to_string("/proc/cpuinfo").unwrap_or_default();
    let of = |key: &str| info.lines().find_map(|l| l.split_once(':').filter(|(k, _)| k.trim() == key).map(|(_, v)| v.trim().to_string()));
    // (ARM boards say what they are elsewhere: "Raspberry Pi 5 Model B Rev 1.0".)
    let board = || std::fs::read_to_string("/proc/device-tree/model").ok().map(|s| s.trim_end_matches('\0').to_string());
    of("model name").or_else(board).or_else(|| of("CPU part").map(|p| format!("ARM processor {p}")))
}

#[cfg(target_os = "macos")]
fn name() -> Option<String> {
    let mut text = [0u8; 256];
    let len = asked(c"machdep.cpu.brand_string", &mut text)?;
    Some(String::from_utf8_lossy(&text[..len]).trim_end_matches('\0').to_string())
}

#[cfg(not(any(target_os = "linux", target_os = "macos")))]
fn name() -> Option<String> {
    #[cfg(target_arch = "x86_64")]
    {
        use std::arch::x86_64::__cpuid;
        // (Every 64-bit processor there is has these, and the first says so.)
        #[allow(unused_unsafe)]
        let ask = |leaf| unsafe { __cpuid(leaf) };
        if ask(0x8000_0000).eax >= 0x8000_0004 {
            let text: Vec<u8> = (0x8000_0002..=0x8000_0004u32).map(ask).flat_map(|r| [r.eax, r.ebx, r.ecx, r.edx]).flat_map(u32::to_le_bytes).collect();
            return Some(String::from_utf8_lossy(&text).trim_matches(['\0', ' ']).to_string());
        }
    }
    std::env::var("PROCESSOR_IDENTIFIER").ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn this_machine_says_what_it_is() {
        assert!(cores() >= 1);
        assert!(memory_mb().is_some_and(|m| m > 100), "{:?}", memory_mb());
        assert!(!processor().is_empty());
        let (name, version) = system();
        assert!(!name.is_empty() && version.starts_with(|c: char| c.is_ascii_digit()), "{name} {version}");
        assert!(version.chars().all(|c| c.is_ascii_digit() || c == '.'), "{version}");
    }

    #[test]
    fn limits_of_containers_are_found() {
        let root = std::env::temp_dir().join(format!("flint-groups-{}", std::process::id()));
        let put = |path: &str, text: &str| {
            let file = root.join(path);
            std::fs::create_dir_all(file.parent().unwrap()).unwrap();
            std::fs::write(file, text).unwrap();
        };
        assert_eq!(limit_in(&root, "0::/\n"), None);
        // Version 2: the least of the group and those around it.
        put("a/b/memory.max", "max\n");
        put("a/memory.max", "1073741824\n");
        assert_eq!(limit_in(&root, "0::/a/b\n"), Some(1 << 30));
        // Version 1, in a container that does not see the host's path.
        put("memory/memory.limit_in_bytes", "536870912\n");
        assert_eq!(limit_in(&root, "5:cpu,cpuacct:/x\n4:memory:/docker/0123\n0::/\n"), Some(512 << 20));
        std::fs::remove_dir_all(&root).unwrap();
    }
}
