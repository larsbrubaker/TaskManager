//! Interpret locally reported sockets without resolving names or contacting peers.
//! Keep the four original columns intact for replay of older recordings.
use super::{Report, Row};
use std::net::{IpAddr, Ipv4Addr};

#[derive(Clone, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub struct Info {
    pub user: String,
    pub descriptor: String,
    pub family: String,
}

pub fn owner(row: &Row) -> (&str, Option<u32>) {
    row[0]
        .rsplit_once(" · ")
        .and_then(|(name, pid)| Some((name, Some(pid.parse().ok()?))))
        .unwrap_or((&row[0], None))
}

pub fn endpoints(row: &Row) -> (&str, &str) {
    if row[1] == "UNIX" {
        return (&row[3], "—");
    }
    let (local, remote) = row[3].split_once(" -> ").unwrap_or((&row[3], "—"));
    let remote = match remote {
        "*:*" | "0.0.0.0:*" | "[::]:*" | "[0.0.0.0]:0" | "[::]:0" | "" => "—",
        peer => peer,
    };
    (local, remote)
}

fn host(endpoint: &str) -> Option<IpAddr> {
    let (addr, port) = endpoint.rsplit_once(':')?;
    if port != "*" {
        port.parse::<u16>().ok()?;
    }
    addr.trim_matches(['[', ']'])
        .split('%')
        .next()?
        .parse()
        .ok()
}

pub fn family(report: &Report, i: usize) -> &str {
    if let Some(info) = report.sockets.get(i).filter(|v| !v.family.is_empty()) {
        return &info.family;
    }
    let row = &report.rows[i];
    if row[1] == "UNIX" {
        return "Unix";
    }
    let (local, remote) = endpoints(row);
    match host(local).or_else(|| host(remote)) {
        Some(IpAddr::V4(_)) => "IPv4",
        Some(IpAddr::V6(_)) => "IPv6",
        None => "—",
    }
}

fn public_v4(ip: Ipv4Addr) -> bool {
    let [a, b, c, _] = ip.octets();
    !(ip.is_private()
        || ip.is_loopback()
        || ip.is_link_local()
        || ip.is_documentation()
        || a == 0
        || a >= 224
        || (a == 100 && (64..128).contains(&b))
        || (a == 198 && matches!(b, 18 | 19))
        || (a == 192 && matches!((b, c), (0, 0) | (88, 99))))
}

/// A public peer is a numeric remote unicast address outside local and
/// reserved ranges. A wildcard bind alone says nothing about reachability.
pub fn public_peer(row: &Row) -> bool {
    match host(endpoints(row).1) {
        Some(IpAddr::V4(ip)) => public_v4(ip),
        Some(IpAddr::V6(ip)) => {
            if let Some(v4) = ip.to_ipv4_mapped() {
                return public_v4(v4);
            }
            let [a, b, ..] = ip.segments();
            (0x2000..=0x3fff).contains(&a)
                && !(a == 0x2001 && (b == 0xdb8 || b < 0x200))
                && a != 0x2002
                && !(a == 0x3fff && b < 0x1000)
        }
        None => false,
    }
}
pub fn matches(row: &Row, filter: usize) -> bool {
    match filter {
        1 => row[2].eq_ignore_ascii_case("established"),
        2 => row[2].eq_ignore_ascii_case("listen") || row[2].eq_ignore_ascii_case("listening"),
        3 => public_peer(row),
        4 => row[1] == "UDP",
        5 => row[1] == "UNIX",
        _ => true,
    }
}

/// lsof field output uses one field per line. Process records own the
/// following file records. Never carry a descriptor or endpoint into the next file.
pub fn mac_report(text: &str) -> Report {
    #[derive(Default)]
    struct Process<'a> {
        name: &'a str,
        pid: &'a str,
        user: &'a str,
    }
    #[derive(Default)]
    struct File<'a> {
        fd: &'a str,
        family: &'a str,
        proto: &'a str,
        name: &'a str,
        state: &'a str,
    }
    fn push(out: &mut Report, p: &Process<'_>, file: File<'_>) {
        if p.pid.parse::<u32>().is_err() || file.fd.is_empty() {
            return;
        }
        let ipc = file.family.eq_ignore_ascii_case("unix");
        let (protocol, state, name) = if ipc {
            // Only named IPC. Do not retain kernel pointers from anonymous sockets.
            if !file.name.starts_with('/') {
                return;
            }
            ("UNIX", "—", file.name.to_owned())
        } else {
            if !matches!(file.proto, "TCP" | "UDP") || file.name.is_empty() {
                return;
            }
            let state = match file.state {
                "" if file.proto == "UDP" => "Bound",
                "" => "—",
                s => s,
            };
            (file.proto, state, file.name.replace("->", " -> "))
        };
        out.rows.push([
            format!("{} · {}", p.name.replace("\\x20", " "), p.pid),
            protocol.into(),
            state.into(),
            name,
        ]);
        out.sockets.push(Info {
            family: if ipc { "Unix" } else { file.family }.into(),
            descriptor: file.fd.into(),
            user: p.user.into(),
        });
    }
    let mut report = Report {
        note: "Visible internet sockets and named local sockets".into(),
        ..Default::default()
    };
    let mut p = Process::default();
    let mut file = File::default();
    for line in text.lines() {
        let Some((tag, value)) = line.split_at_checked(1) else {
            continue;
        };
        if matches!(tag, "p" | "f") {
            push(&mut report, &p, std::mem::take(&mut file));
        }
        match tag {
            "p" => {
                p = Process {
                    pid: value,
                    ..Default::default()
                }
            }
            "c" => p.name = value,
            "L" => p.user = value,
            "f" => file.fd = value,
            "t" => file.family = value,
            "P" => file.proto = value,
            "n" => file.name = value,
            "T" => {
                if let Some(state) = value.strip_prefix("ST=") {
                    file.state = state
                }
            }
            _ => {}
        }
    }
    push(&mut report, &p, file);
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn public_scope_uses_only_remote_unicast() {
        let check = |peer: &str| {
            public_peer(&[
                "app".into(),
                "TCP".into(),
                "Established".into(),
                format!("*:35 -> {peer}"),
            ])
        };
        for addr in [
            "*:0",
            "10.2.0.1:80",
            "127.0.0.1:1",
            "100.65.0.1:1",
            "[::1]:80",
            "[fe80::1%en0]:5353",
            "[::ffff:192.168.1.1]:80",
            "[2001:db8::3]:9",
            "[ff02::1]:1",
            "203.0.113.2:9",
            "malformed",
        ] {
            assert!(!check(addr), "{addr}");
        }
        for addr in [
            "1.1.1.1:443",
            "[::ffff:1.1.1.1]:443",
            "[2606:4700:4700::1111]:443",
        ] {
            assert!(check(addr))
        }
    }
    #[test]
    fn file_and_process_fields_do_not_bleed() {
        assert!(mac_report("COMMAND PID USER").rows.is_empty());
        let report=mac_report("p19\ncAudio Helper\nLme\nf3\ntIPv4\nPTCP\nn*:8080\nTST=LISTEN\nf5\ntIPv6\nPUDP\nn*:212\np37\ncTest\nf7\ntunix\nn/tmp/a b.sock\nf8\ntunix\nn->0xdead\n");
        assert_eq!(report.rows.len(), 3);
        assert_eq!(report.rows[0][2], "LISTEN");
        assert_eq!(report.rows[1][2], "Bound");
        assert_eq!(owner(&report.rows[0]), ("Audio Helper", Some(19)));
        assert_eq!(family(&report, 1), "IPv6");
        assert_eq!(report.sockets[1].user, "me");
        assert!(report.sockets[2].user.is_empty());
        assert_eq!(endpoints(&report.rows[2]), ("/tmp/a b.sock", "—"));
    }
}
