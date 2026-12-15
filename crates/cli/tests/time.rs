//! ADR 0106: std.time against an independent oracle, GNU `date`, over
//! thousands of seeded random times across the whole range a `Time`
//! holds: RFC 3339 text, UTC fields and weekdays both ways, offsets read
//! by `parse`, and the clocks against the system's. What can't be checked
//! against `date` (refusals, durations' text) is tests/golden/std_time.fc;
//! what Instant refuses is tests/golden/err_std_time.fc.
use std::{fs, path::PathBuf, process::Command};

struct Dir(PathBuf);
impl Drop for Dir {
    fn drop(&mut self) { let _ = fs::remove_dir_all(&self.0); }
}

fn temp(name: &str) -> Dir {
    let dir = std::env::temp_dir().join(format!("fastc-time-{name}-{}", std::process::id()));
    fs::create_dir_all(&dir).unwrap();
    Dir(dir)
}

/// The program's standard output, after it ran successfully.
fn run(dir: &Dir, name: &str, source: &str) -> String {
    let src = dir.0.join(format!("{name}.fc"));
    fs::write(&src, source).unwrap();
    let exe = dir.0.join(name);
    let out = Command::new(env!("CARGO_BIN_EXE_fastc")).arg("build").arg(&src).arg("-o").arg(&exe)
        .env("FASTC_CACHE", dir.0.join("cache")).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    let out = Command::new(&exe).output().unwrap();
    assert!(out.status.success(), "{out:?}");
    String::from_utf8(out.stdout).unwrap()
}

/// GNU `date -u` on each line of `input`, or None when GNU `date` isn't
/// installed (BSD `date` has no `-f` and reads other formats).
fn gnu_date(dir: &Dir, input: &str, format: &str) -> Option<Vec<String>> {
    let version = Command::new("date").arg("--version").output().ok()?;
    if !String::from_utf8_lossy(&version.stdout).contains("GNU") {
        return None;
    }
    let file = dir.0.join("dates");
    fs::write(&file, input).unwrap();
    let out = Command::new("date").env("TZ", "UTC").arg("-u").arg("-f").arg(&file).arg(format).output().unwrap();
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    Some(String::from_utf8(out.stdout).unwrap().lines().map(str::to_string).collect())
}

/// Seeded xorshift64*, so a failure names a value that fails again.
struct Rng(u64);
impl Rng {
    fn next(&mut self) -> u64 {
        self.0 ^= self.0 >> 12;
        self.0 ^= self.0 << 25;
        self.0 ^= self.0 >> 27;
        self.0.wrapping_mul(0x2545F4914F6CDD1D)
    }
}

/// Random nanosecond counts over the whole range, then the edges and
/// the days around 1970, 2000, leap days and centuries.
fn samples() -> Vec<i64> {
    let mut rng = Rng(0x0104710420261215);
    let mut v: Vec<i64> = (0..4000).map(|_| rng.next() as i64).collect();
    v.extend((0..1000).map(|_| (rng.next() % 4_000_000_000) as i64 * 1_000_000_000 - 2_000_000_000_000_000_000));
    v.extend([i64::MIN, i64::MAX, 0, -1, 1, -1_000_000_000, 951_782_400_000_000_000, 951_868_799_999_999_999,
        -2_208_988_800_000_000_000, 4_107_542_400_000_000_000, 946_684_799_999_999_999, 1_797_360_238_123_456_789]);
    v
}

#[test]
fn text_fields_and_weekdays_match_gnu_date_across_the_whole_range() {
    let dir = temp("oracle");
    let values = samples();
    let list = values.iter().map(|n| if *n == i64::MIN { "-9223372036854775807 - 1".to_string() } else { n.to_string() })
        .collect::<Vec<_>>().join(", ");
    let source = format!(r#"import std.time.{{Time, parse}}

fn main() {{
    for n in [{list}] {{
        t = Time(unix_nanos: n)
        text = t.rfc3339()
        back = parse(text) catch Time(unix_nanos: 0)
        f = t.utc()
        print("{{text}} {{back == t}} {{f.year}} {{f.month}} {{f.day}} {{f.hour}} {{f.minute}} {{f.second}} {{t.weekday()}} {{t.unix_seconds()}}")
    }}
}}
"#);
    let out = run(&dir, "oracle", &source);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), values.len());
    // `date` reads whole seconds since 1970, rounded down as Time does.
    let input: String = values.iter().map(|n| format!("@{}\n", n.div_euclid(1_000_000_000))).collect();
    let Some(want) = gnu_date(&dir, &input, "+%Y-%m-%dT%H:%M:%S %Y %-m %-d %-H %-M %-S %A %s") else {
        eprintln!("skipped: GNU date isn't installed");
        return;
    };
    for ((n, got), want) in values.iter().zip(&lines).zip(&want) {
        let fields: Vec<&str> = got.split(' ').collect();
        let (text, round_trip, rest) = (fields[0], fields[1], fields[2..].join(" "));
        let ns = n.rem_euclid(1_000_000_000);
        let fraction = match ns {
            0 => String::new(),
            _ if ns % 1_000_000 == 0 => format!(".{:03}", ns / 1_000_000),
            _ if ns % 1_000 == 0 => format!(".{:06}", ns / 1_000),
            _ => format!(".{ns:09}"),
        };
        let (date_text, date_rest) = want.split_once(' ').unwrap();
        assert_eq!(text, format!("{date_text}{fraction}Z"), "unix_nanos {n}");
        assert_eq!(rest, date_rest, "unix_nanos {n}");
        assert_eq!(round_trip, "true", "parse(rfc3339(t)) != t for unix_nanos {n}");
    }
}

#[test]
fn parse_reads_offsets_as_gnu_date_does() {
    let dir = temp("offsets");
    let mut rng = Rng(0x0ff5e72026);
    let mut texts = Vec::new();
    for _ in 0..2000 {
        let year = 1700 + rng.next() % 560;
        let month = 1 + rng.next() % 12;
        let day = 1 + rng.next() % 28;
        let (h, m, s) = (rng.next() % 24, rng.next() % 60, rng.next() % 60);
        let offset = match rng.next() % 3 {
            0 => "Z".to_string(),
            1 => format!("+{:02}:{:02}", rng.next() % 24, rng.next() % 60),
            _ => format!("-{:02}:{:02}", rng.next() % 24, rng.next() % 60),
        };
        texts.push(format!("{year:04}-{month:02}-{day:02}T{h:02}:{m:02}:{s:02}{offset}"));
    }
    let list = texts.iter().map(|t| format!("\"{t}\"")).collect::<Vec<_>>().join(", ");
    let source = format!(r#"import std.time.{{parse}}

fn main() {{
    for text in [{list}] {{
        t = parse(text) catch e => panic("{{text}}: {{e}}")
        print(t.unix_seconds())
    }}
}}
"#);
    let out = run(&dir, "offsets", &source);
    let input: String = texts.iter().map(|t| format!("{t}\n")).collect();
    let Some(want) = gnu_date(&dir, &input, "+%s") else {
        eprintln!("skipped: GNU date isn't installed");
        return;
    };
    for ((text, got), want) in texts.iter().zip(out.lines()).zip(&want) {
        assert_eq!(got, want, "{text}");
    }
}

#[test]
fn the_clocks_agree_with_the_system_and_measure_a_sleep() {
    let dir = temp("clocks");
    let before = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos() as i64;
    let out = run(&dir, "clocks", r#"import std.time.{now, monotonic, elapsed, sleep, milliseconds}

fn main() {
    wall = now()
    start = monotonic()
    sleep(milliseconds(50))
    print(wall.unix_nanos, elapsed(start).nanos)
}
"#);
    let after = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).unwrap().as_nanos() as i64;
    let mut parts = out.split_whitespace().map(|s| s.parse::<i64>().unwrap());
    let (wall, slept) = (parts.next().unwrap(), parts.next().unwrap());
    assert!(before <= wall && wall <= after, "now() {wall} isn't between {before} and {after}");
    assert!((50_000_000..5_000_000_000).contains(&slept), "slept {slept} ns for 50 ms");
}
