use komaros_core::permissions::AccessLevel;
use serde::{Deserialize, Serialize};

#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Category {
    InformationGathering,
    Web,
    Network,
    Wireless,
    ReverseEngineering,
    Forensics,
    Password,
    Fuzzing,
    Vulnerability,
    System,
}

impl Category {
    pub fn id(self) -> &'static str {
        match self {
            Category::InformationGathering => "information-gathering",
            Category::Web => "web",
            Category::Network => "network",
            Category::Wireless => "wireless",
            Category::ReverseEngineering => "reverse-engineering",
            Category::Forensics => "forensics",
            Category::Password => "password",
            Category::Fuzzing => "fuzzing",
            Category::Vulnerability => "vulnerability",
            Category::System => "system",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Category::InformationGathering => "Information Gathering",
            Category::Web => "Web Security",
            Category::Network => "Network Analysis",
            Category::Wireless => "Wireless Security",
            Category::ReverseEngineering => "Reverse Engineering",
            Category::Forensics => "Forensics",
            Category::Password => "Password Auditing",
            Category::Fuzzing => "Fuzzing",
            Category::Vulnerability => "Vulnerability Assessment",
            Category::System => "System Utilities",
        }
    }

    /// Official Kali metapackage for this group, when one exists.
    pub fn kali_metapackage(self) -> Option<&'static str> {
        Some(match self {
            Category::InformationGathering => "kali-tools-information-gathering",
            Category::Web => "kali-tools-web",
            Category::Network => "kali-tools-sniffing-spoofing",
            Category::Wireless => "kali-tools-wireless",
            Category::ReverseEngineering => "kali-tools-reverse-engineering",
            Category::Forensics => "kali-tools-forensics",
            Category::Password => "kali-tools-passwords",
            Category::Fuzzing => "kali-tools-fuzzing",
            Category::Vulnerability => "kali-tools-vulnerability",
            Category::System => return None,
        })
    }
}

#[derive(Debug, Clone, Copy)]
pub struct Packages {
    pub apt: &'static str,
    pub dnf: &'static str,
    pub pacman: &'static str,
}

#[derive(Debug, Clone, Copy)]
pub struct ArgSpec {
    pub name: &'static str,
    pub description: &'static str,
    pub required: bool,
    pub example: &'static str,
}

#[derive(Debug, Clone, Copy)]
pub struct ToolSpec {
    pub id: &'static str,
    pub name: &'static str,
    pub category: Category,
    pub description: &'static str,
    pub binary: &'static str,
    pub level: AccessLevel,
    pub packages: Packages,
    pub args: &'static [ArgSpec],
    pub examples: &'static [&'static str],
    pub output: &'static str,
}

const NO_ARGS: &[ArgSpec] = &[];
const TARGET: &[ArgSpec] = &[ArgSpec {
    name: "target",
    description: "host, URL or network in scope and owned by the operator",
    required: true,
    example: "192.168.1.10",
}];

macro_rules! tool {
    ($id:expr, $name:expr, $cat:expr, $desc:expr, $bin:expr, $level:expr, $apt:expr, $dnf:expr, $pac:expr, args => $args:expr, examples => $ex:expr, output => $out:expr) => {
        ToolSpec {
            id: $id,
            name: $name,
            category: $cat,
            description: $desc,
            binary: $bin,
            level: $level,
            packages: Packages {
                apt: $apt,
                dnf: $dnf,
                pacman: $pac,
            },
            args: $args,
            examples: $ex,
            output: $out,
        }
    };
}

/// Catalog of supported tools. Availability is always verified against the
/// host; this table only describes how to use and install a tool.
pub static CATALOG: &[ToolSpec] = &[
    tool!("nmap", "Nmap", Category::InformationGathering,
        "Port and service discovery on hosts you own or are authorised to test.",
        "nmap", AccessLevel::User, "nmap", "nmap", "nmap",
        args => &[ArgSpec{name:"target",description:"host or CIDR in scope",required:true,example:"192.168.1.0/24"},
                  ArgSpec{name:"flags",description:"extra nmap flags",required:false,example:"-sV -T4"}],
        examples => &["nmap -sV -T4 192.168.1.10", "nmap -sn 192.168.1.0/24"],
        output => "text"),
    tool!("whois", "Whois", Category::InformationGathering,
        "Domain registration data.",
        "whois", AccessLevel::User, "whois", "whois", "whois",
        args => TARGET, examples => &["whois example.com"], output => "text"),
    tool!("dig", "dig", Category::InformationGathering,
        "DNS queries (A, MX, TXT, AXFR).",
        "dig", AccessLevel::User, "dnsutils", "bind-utils", "bind",
        args => &[ArgSpec{name:"query",description:"name and type",required:true,example:"example.com MX"}],
        examples => &["dig example.com MX +short"], output => "text"),
    tool!("amass", "Amass", Category::InformationGathering,
        "Subdomain enumeration and attack-surface mapping.",
        "amass", AccessLevel::User, "amass", "amass", "amass",
        args => &[ArgSpec{name:"domain",description:"domain in scope",required:true,example:"example.com"}],
        examples => &["amass enum -d example.com"], output => "text"),
    tool!("theharvester", "theHarvester", Category::InformationGathering,
        "Public OSINT collection for a domain.",
        "theHarvester", AccessLevel::User, "theharvester", "theharvester", "theharvester",
        args => &[ArgSpec{name:"domain",description:"domain",required:true,example:"example.com"}],
        examples => &["theHarvester -d example.com -b duckduckgo"], output => "text"),
    tool!("nikto", "Nikto", Category::Web,
        "Web server scanner for common misconfigurations.",
        "nikto", AccessLevel::User, "nikto", "nikto", "nikto",
        args => &[ArgSpec{name:"host",description:"URL of your own server",required:true,example:"http://localhost:8080"}],
        examples => &["nikto -h http://localhost:8080"], output => "text"),
    tool!("gobuster", "Gobuster", Category::Web,
        "Directory and DNS brute forcing.",
        "gobuster", AccessLevel::User, "gobuster", "gobuster", "gobuster",
        args => &[ArgSpec{name:"url",description:"base URL",required:true,example:"http://localhost:8080"},
                  ArgSpec{name:"wordlist",description:"path to wordlist",required:true,example:"/usr/share/wordlists/dirb/common.txt"}],
        examples => &["gobuster dir -u http://localhost:8080 -w /usr/share/wordlists/dirb/common.txt"], output => "text"),
    tool!("ffuf", "ffuf", Category::Web,
        "Fast web fuzzer for directories and parameters.",
        "ffuf", AccessLevel::User, "ffuf", "ffuf", "ffuf",
        args => &[ArgSpec{name:"url",description:"URL with FUZZ marker",required:true,example:"http://localhost/FUZZ"},
                  ArgSpec{name:"wordlist",description:"wordlist path",required:true,example:"/usr/share/wordlists/dirb/common.txt"}],
        examples => &["ffuf -u http://localhost/FUZZ -w wordlist.txt"], output => "json"),
    tool!("sqlmap", "sqlmap", Category::Web,
        "SQL injection testing against your own applications.",
        "sqlmap", AccessLevel::Admin, "sqlmap", "sqlmap", "sqlmap",
        args => &[ArgSpec{name:"url",description:"target URL with a parameter",required:true,example:"http://localhost/item?id=1"}],
        examples => &["sqlmap -u 'http://localhost/item?id=1' --batch --level 1"], output => "text"),
    tool!("zap", "OWASP ZAP", Category::Web,
        "Web application proxy and scanner.",
        "zaproxy", AccessLevel::User, "zaproxy", "zaproxy", "zaproxy",
        args => NO_ARGS, examples => &["zaproxy -cmd -quickurl http://localhost:8080"], output => "html"),
    tool!("tcpdump", "tcpdump", Category::Network,
        "Packet capture on interfaces you control.",
        "tcpdump", AccessLevel::Root, "tcpdump", "tcpdump", "tcpdump",
        args => &[ArgSpec{name:"interface",description:"interface name",required:true,example:"eth0"},
                  ArgSpec{name:"filter",description:"BPF filter",required:false,example:"port 443"}],
        examples => &["tcpdump -i eth0 -c 100 port 443"], output => "text"),
    tool!("tshark", "tshark", Category::Network,
        "Wireshark's CLI dissector.",
        "tshark", AccessLevel::Root, "tshark", "wireshark-cli", "wireshark-cli",
        args => &[ArgSpec{name:"interface",description:"interface",required:true,example:"eth0"}],
        examples => &["tshark -i eth0 -c 20"], output => "text"),
    tool!("netcat", "Netcat", Category::Network,
        "TCP/UDP connections and listeners.",
        "nc", AccessLevel::User, "netcat-openbsd", "nmap-ncat", "openbsd-netcat",
        args => &[ArgSpec{name:"host",description:"host",required:true,example:"127.0.0.1"},
                  ArgSpec{name:"port",description:"port",required:true,example:"8080"}],
        examples => &["nc -vz 127.0.0.1 8080"], output => "text"),
    tool!("bettercap", "Bettercap", Category::Network,
        "Network recon and MITM testing in authorised labs.",
        "bettercap", AccessLevel::Admin, "bettercap", "bettercap", "bettercap",
        args => NO_ARGS, examples => &["bettercap -iface eth0"], output => "text"),
    tool!("aircrack", "Aircrack-ng", Category::Wireless,
        "Wireless security auditing on your own networks.",
        "aircrack-ng", AccessLevel::Root, "aircrack-ng", "aircrack-ng", "aircrack-ng",
        args => &[ArgSpec{name:"capture",description:"capture file",required:true,example:"capture.cap"}],
        examples => &["aircrack-ng capture.cap"], output => "text"),
    tool!("kismet", "Kismet", Category::Wireless,
        "Wireless detector, sniffer and IDS.",
        "kismet", AccessLevel::Root, "kismet", "kismet", "kismet",
        args => NO_ARGS, examples => &["kismet -c wlan0"], output => "text"),
    tool!("wifite", "Wifite", Category::Wireless,
        "Automated wireless auditing against owned access points.",
        "wifite", AccessLevel::Root, "wifite", "wifite", "wifite",
        args => NO_ARGS, examples => &["wifite --kill"], output => "text"),
    tool!("ghidra", "Ghidra", Category::ReverseEngineering,
        "Software reverse engineering suite (GUI).",
        "ghidra", AccessLevel::User, "ghidra", "ghidra", "ghidra",
        args => NO_ARGS, examples => &["ghidra"], output => "gui"),
    tool!("r2", "radare2", Category::ReverseEngineering,
        "Reverse engineering framework and disassembler.",
        "r2", AccessLevel::User, "radare2", "radare2", "radare2",
        args => &[ArgSpec{name:"file",description:"binary to analyse",required:true,example:"./target/debug/komaros"}],
        examples => &["r2 -A ./binary -c 'afl'"], output => "text"),
    tool!("gdb", "GDB", Category::ReverseEngineering,
        "Debugger for native binaries.",
        "gdb", AccessLevel::User, "gdb", "gdb", "gdb",
        args => &[ArgSpec{name:"file",description:"binary",required:true,example:"./a.out"}],
        examples => &["gdb -batch -ex run ./a.out"], output => "text"),
    tool!("binwalk", "Binwalk", Category::Forensics,
        "Firmware and binary analysis.",
        "binwalk", AccessLevel::User, "binwalk", "binwalk", "binwalk",
        args => &[ArgSpec{name:"file",description:"file to inspect",required:true,example:"firmware.bin"}],
        examples => &["binwalk firmware.bin"], output => "text"),
    tool!("strings", "strings", Category::Forensics,
        "Printable strings from a binary.",
        "strings", AccessLevel::User, "binutils", "binutils", "binutils",
        args => &[ArgSpec{name:"file",description:"file",required:true,example:"./binary"}],
        examples => &["strings -n 8 ./binary"], output => "text"),
    tool!("fls", "Sleuth Kit (fls)", Category::Forensics,
        "File system listing from disk images.",
        "fls", AccessLevel::User, "sleuthkit", "sleuthkit", "sleuthkit",
        args => &[ArgSpec{name:"image",description:"disk image",required:true,example:"disk.img"}],
        examples => &["fls -r disk.img"], output => "text"),
    tool!("volatility", "Volatility 3", Category::Forensics,
        "Memory forensics framework.",
        "vol", AccessLevel::User, "volatility3", "volatility3", "volatility3",
        args => &[ArgSpec{name:"image",description:"memory image",required:true,example:"memory.raw"}],
        examples => &["vol -f memory.raw windows.info"], output => "text"),
    tool!("testdisk", "TestDisk", Category::Forensics,
        "Partition recovery (interactive).",
        "testdisk", AccessLevel::Root, "testdisk", "testdisk", "testdisk",
        args => NO_ARGS, examples => &["testdisk"], output => "gui"),
    tool!("foremost", "Foremost", Category::Forensics,
        "File carving from disk images.",
        "foremost", AccessLevel::User, "foremost", "foremost", "foremost",
        args => &[ArgSpec{name:"image",description:"image",required:true,example:"disk.img"}],
        examples => &["foremost -i disk.img -o out"], output => "text"),
    tool!("john", "John the Ripper", Category::Password,
        "Password auditing against hashes you are allowed to test.",
        "john", AccessLevel::Admin, "john", "john", "john",
        args => &[ArgSpec{name:"hashfile",description:"hash file",required:true,example:"hashes.txt"}],
        examples => &["john --wordlist=rockyou.txt hashes.txt"], output => "text"),
    tool!("hashcat", "Hashcat", Category::Password,
        "GPU-accelerated hash auditing.",
        "hashcat", AccessLevel::Admin, "hashcat", "hashcat", "hashcat",
        args => &[ArgSpec{name:"hashfile",description:"hash file",required:true,example:"hashes.txt"},
                  ArgSpec{name:"wordlist",description:"wordlist",required:true,example:"rockyou.txt"}],
        examples => &["hashcat -m 0 hashes.txt rockyou.txt"], output => "text"),
    tool!("hydra", "Hydra", Category::Password,
        "Credential testing against services you own.",
        "hydra", AccessLevel::Admin, "hydra", "hydra", "hydra",
        args => &[ArgSpec{name:"target",description:"host",required:true,example:"127.0.0.1"},
                  ArgSpec{name:"service",description:"service",required:true,example:"ssh"}],
        examples => &["hydra -l user -P wordlist.txt ssh://127.0.0.1"], output => "text"),
    tool!("afl", "AFL++", Category::Fuzzing,
        "Coverage-guided fuzzing.",
        "afl-fuzz", AccessLevel::Admin, "afl++", "afl++", "afl++",
        args => &[ArgSpec{name:"binary",description:"instrumented binary",required:true,example:"./target"}],
        examples => &["afl-fuzz -i in -o out ./target @@"], output => "text"),
    tool!("boofuzz", "Boofuzz", Category::Fuzzing,
        "Protocol fuzzing framework (Python).",
        "boofuzz", AccessLevel::User, "python3-boofuzz", "python3-boofuzz", "python-boofuzz",
        args => NO_ARGS, examples => &["python3 -m boofuzz"], output => "text"),
    tool!("nuclei", "Nuclei", Category::Vulnerability,
        "Template-based vulnerability checks.",
        "nuclei", AccessLevel::User, "nuclei", "nuclei", "nuclei",
        args => &[ArgSpec{name:"target",description:"URL in scope",required:true,example:"http://localhost:8080"}],
        examples => &["nuclei -u http://localhost:8080 -severity low,medium"], output => "json"),
    tool!("lynis", "Lynis", Category::Vulnerability,
        "Host hardening audit.",
        "lynis", AccessLevel::Admin, "lynis", "lynis", "lynis",
        args => NO_ARGS, examples => &["lynis audit system"], output => "text"),
    tool!("gvm", "Greenbone/OpenVAS", Category::Vulnerability,
        "Full vulnerability management (server + scanner).",
        "gvm-cli", AccessLevel::Admin, "gvm", "gvm", "gvm",
        args => NO_ARGS, examples => &["gvm-cli --gmp-username admin socket --socketpath /run/gvmd/gvmd.sock"], output => "xml"),
    tool!("lsof", "lsof", Category::System,
        "List open files and sockets.",
        "lsof", AccessLevel::User, "lsof", "lsof", "lsof",
        args => &[ArgSpec{name:"filter",description:"optional filter",required:false,example:"-i :8080"}],
        examples => &["lsof -i :8080"], output => "text"),
    tool!("strace", "strace", Category::System,
        "Trace system calls of a process.",
        "strace", AccessLevel::Admin, "strace", "strace", "strace",
        args => &[ArgSpec{name:"program",description:"program to trace",required:true,example:"ls"}],
        examples => &["strace -f -e trace=file ls"], output => "text"),
    tool!("systemctl", "systemctl", Category::System,
        "Inspect and control systemd units.",
        "systemctl", AccessLevel::Admin, "systemd", "systemd", "systemd",
        args => &[ArgSpec{name:"verb",description:"status|list-units|...",required:true,example:"status"}],
        examples => &["systemctl status komarosd --no-pager"], output => "text"),
];

pub fn by_id(id: &str) -> Option<&'static ToolSpec> {
    CATALOG.iter().find(|t| t.id == id)
}

pub fn by_category(category: Category) -> Vec<&'static ToolSpec> {
    CATALOG.iter().filter(|t| t.category == category).collect()
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Profile {
    pub id: &'static str,
    pub label: &'static str,
    pub description: &'static str,
    pub tools: Vec<&'static str>,
    pub metapackages: Vec<&'static str>,
}

/// Installable tool profiles. `minimal` is safe on any machine; the others map
/// to Kali metapackages on Debian-based systems and to individual packages
/// elsewhere.
pub fn profiles() -> Vec<Profile> {
    vec![
        Profile {
            id: "minimal",
            label: "Minimal",
            description: "Diagnostics only: no offensive tooling.",
            tools: vec!["lsof", "strace", "systemctl", "strings", "dig"],
            metapackages: vec![],
        },
        Profile {
            id: "network",
            label: "Network",
            description: "Packet capture and network inspection.",
            tools: vec![
                "nmap",
                "tcpdump",
                "tshark",
                "netcat",
                "bettercap",
                "dig",
                "whois",
            ],
            metapackages: vec![
                "kali-tools-information-gathering",
                "kali-tools-sniffing-spoofing",
            ],
        },
        Profile {
            id: "web",
            label: "Web Security",
            description: "Web assessment tooling for applications you own.",
            tools: vec!["nikto", "gobuster", "ffuf", "zap", "sqlmap", "nuclei"],
            metapackages: vec!["kali-tools-web"],
        },
        Profile {
            id: "forensics",
            label: "Forensics",
            description: "Disk and memory forensics.",
            tools: vec![
                "binwalk",
                "strings",
                "fls",
                "volatility",
                "testdisk",
                "foremost",
            ],
            metapackages: vec!["kali-tools-forensics"],
        },
        Profile {
            id: "reverse",
            label: "Reverse Engineering",
            description: "Disassembly and debugging.",
            tools: vec!["ghidra", "r2", "gdb", "binwalk", "strings"],
            metapackages: vec!["kali-tools-reverse-engineering"],
        },
        Profile {
            id: "wireless",
            label: "Wireless",
            description: "Wireless auditing on your own networks.",
            tools: vec!["aircrack", "kismet", "wifite"],
            metapackages: vec!["kali-tools-wireless"],
        },
        Profile {
            id: "full",
            label: "Full Toolkit",
            description: "All supported categories; large download.",
            tools: CATALOG.iter().map(|t| t.id).collect(),
            metapackages: vec![
                "kali-tools-information-gathering",
                "kali-tools-vulnerability",
                "kali-tools-web",
                "kali-tools-passwords",
                "kali-tools-wireless",
                "kali-tools-reverse-engineering",
                "kali-tools-sniffing-spoofing",
                "kali-tools-forensics",
                "kali-tools-fuzzing",
                "kali-tools-reporting",
                "kali-tools-hardware",
                "kali-tools-crypto-stego",
                "kali-tools-voip",
            ],
        },
    ]
}

pub fn profile(id: &str) -> Option<Profile> {
    profiles().into_iter().find(|p| p.id == id)
}

/// All Kali metapackages that KomarOS knows how to install, with a short label.
pub fn kali_categories() -> Vec<serde_json::Value> {
    const EXTRA: &[(&str, &str)] = &[
        ("kali-tools-database", "Database assessment"),
        ("kali-tools-gpu", "GPU tooling"),
        ("kali-tools-reporting", "Reporting"),
        ("kali-tools-hardware", "Hardware hacking"),
        ("kali-tools-crypto-stego", "Cryptography and steganography"),
        ("kali-tools-voip", "VoIP"),
        ("kali-linux-headless", "Headless install"),
        ("kali-linux-default", "Default desktop set"),
    ];
    let mut out: Vec<serde_json::Value> = CATALOG
        .iter()
        .map(|t| t.category)
        .collect::<std::collections::BTreeSet<_>>()
        .into_iter()
        .filter_map(|c| {
            c.kali_metapackage().map(|m| {
                serde_json::json!({
                    "metapackage": m,
                    "label": c.label(),
                    "category": c.id(),
                    "tools": by_category(c).iter().map(|t| t.id).collect::<Vec<_>>(),
                    "available_in_catalog": true,
                })
            })
        })
        .collect();
    for (pkg, label) in EXTRA {
        out.push(serde_json::json!({
            "metapackage": pkg,
            "label": label,
            "category": "extra",
            "tools": [],
            "available_in_catalog": false,
        }));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn catalog_is_consistent() {
        let mut ids = std::collections::BTreeSet::new();
        for t in CATALOG {
            assert!(ids.insert(t.id), "duplicate tool id {}", t.id);
            assert!(!t.binary.is_empty());
            assert!(!t.packages.apt.is_empty());
            for arg in t.args {
                assert!(!arg.name.is_empty());
            }
        }
        assert!(CATALOG.len() >= 30);
    }

    #[test]
    fn every_tool_belongs_to_a_profile() {
        for t in CATALOG {
            assert!(
                profiles().iter().any(|p| p.tools.contains(&t.id)),
                "{} is not in any profile",
                t.id
            );
        }
    }

    #[test]
    fn lookups_work() {
        assert_eq!(
            by_id("nmap").unwrap().category,
            Category::InformationGathering
        );
        assert!(by_id("nope").is_none());
        assert!(by_category(Category::Web).iter().any(|t| t.id == "nikto"));
        assert!(profile("full").unwrap().tools.len() >= CATALOG.len());
    }

    #[test]
    fn dangerous_tools_require_elevation() {
        for id in ["tcpdump", "hashcat", "hydra", "aircrack"] {
            assert!(by_id(id).unwrap().level >= AccessLevel::Admin, "{id}");
        }
    }

    #[test]
    fn kali_categories_are_unique() {
        let cats = kali_categories();
        let mut seen = std::collections::BTreeSet::new();
        for c in &cats {
            let m = c["metapackage"].as_str().unwrap();
            assert!(seen.insert(m.to_string()), "duplicate metapackage {m}");
        }
        assert!(cats.len() >= 10);
    }
}
