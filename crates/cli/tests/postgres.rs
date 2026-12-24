//! ADR 0084 PG1: std.postgres over libpq. One private PostgreSQL server
//! is started for these tests, with TLS on 127.0.0.1 (a CA and a
//! `localhost` certificate made with openssl) and a Unix socket, and a
//! role for each login method: SCRAM-SHA-256, md5 and a plain password.
//! The connection policy (verify-full TLS, SCRAM only, `insecure_local`
//! for this machine only) is checked against the real server, and no
//! output may repeat a password. It needs PostgreSQL's server programs
//! (`pg_config --bindir`), libpq's headers and openssl: without them the
//! tests fail, saying what is missing, rather than pass unchecked.
//! ADR 0100 U4's `uuid` columns are tested here too, on the same server.
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::process::{Command, Output, Stdio};
use std::sync::OnceLock;
use std::time::{Duration, Instant};

const PASSWORD: &str = "s3cret-Pa55-word";

struct Server {
    dir: PathBuf,
    port: u16,
    /// The watchdog running the server: it stops the server and removes
    /// its folder once this process has ended, so it is never waited on.
    _watchdog: std::process::Child,
}

fn run_ok(cmd: &mut Command) -> Output {
    let out = cmd.output().unwrap_or_else(|e| panic!("can't run {cmd:?}: {e}"));
    assert!(out.status.success(), "{cmd:?} failed:\n{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    out
}

fn root() -> bool {
    Command::new("id").arg("-u").output().is_ok_and(|o| String::from_utf8_lossy(&o.stdout).trim() == "0")
}

/// A command run as the server's owner: `postgres` when the tests run as
/// root, which PostgreSQL refuses to run as.
fn as_owner(program: &Path) -> Command {
    if root() {
        let mut c = Command::new("runuser");
        c.args(["-u", "postgres", "--"]).arg(program);
        c
    } else {
        Command::new(program)
    }
}

fn server() -> &'static Server {
    static SERVER: OnceLock<Server> = OnceLock::new();
    SERVER.get_or_init(start)
}

fn start() -> Server {
    let bin = Command::new("pg_config").arg("--bindir").output().ok().filter(|o| o.status.success())
        .map(|o| PathBuf::from(String::from_utf8_lossy(&o.stdout).trim()))
        .expect("std.postgres's tests need PostgreSQL's server programs: install postgresql and libpq-dev (pg_config wasn't found)");
    assert!(bin.join("initdb").exists(), "std.postgres's tests need PostgreSQL's server programs: {} has no initdb", bin.display());
    let dir = std::env::temp_dir().join(format!("fastc-postgres-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    let port = TcpListener::bind("127.0.0.1:0").unwrap().local_addr().unwrap().port();

    // A CA, and a certificate for localhost and 127.0.0.1 it signs.
    let ssl = |args: &[&str]| run_ok(Command::new("openssl").current_dir(&dir).args(args));
    ssl(&["req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "2", "-subj", "/CN=fastc test CA", "-keyout", "ca.key", "-out", "ca.crt"]);
    ssl(&["req", "-x509", "-newkey", "rsa:2048", "-nodes", "-days", "2", "-subj", "/CN=other CA", "-keyout", "other.key", "-out", "other.crt"]);
    ssl(&["req", "-newkey", "rsa:2048", "-nodes", "-subj", "/CN=localhost", "-keyout", "server.key", "-out", "server.csr"]);
    std::fs::write(dir.join("san.ext"), "subjectAltName=DNS:localhost,IP:127.0.0.1\n").unwrap();
    ssl(&["x509", "-req", "-in", "server.csr", "-CA", "ca.crt", "-CAkey", "ca.key", "-CAcreateserial", "-days", "2", "-extfile", "san.ext", "-out", "server.crt"]);

    let data = dir.join("data");
    if root() {
        run_ok(Command::new("chown").arg("-R").arg("postgres").arg(&dir));
    }
    run_ok(Command::new("chmod").arg("711").arg(&dir));
    run_ok(Command::new("chmod").arg("600").arg(dir.join("server.key")));
    run_ok(as_owner(&bin.join("initdb")).arg("-D").arg(&data).args(["-U", "admin", "--auth=trust", "-E", "UTF8"]));
    let conf = format!("listen_addresses = '127.0.0.1'\nport = {port}\nunix_socket_directories = '{d}'\nssl = on\nssl_cert_file = '{d}/server.crt'\nssl_key_file = '{d}/server.key'\n",
        d = dir.display());
    let mut c = std::fs::read_to_string(data.join("postgresql.conf")).unwrap();
    c.push_str(&conf);
    std::fs::write(data.join("postgresql.conf"), c).unwrap();
    std::fs::write(data.join("pg_hba.conf"), "local all admin trust
local all scram scram-sha-256
hostssl all scram 127.0.0.1/32 scram-sha-256
hostssl all md5 127.0.0.1/32 md5
hostssl all plain 127.0.0.1/32 password
").unwrap();

    // The server, stopped by a watchdog when this test process ends.
    let watch = format!("{} -D '{}' & p=$!; while [ -d /proc/{} ]; do sleep 0.2; done; kill -INT $p; wait $p; rm -rf '{}'",
        bin.join("postgres").display(), data.display(), std::process::id(), dir.display());
    let mut sh = if root() {
        let mut c = Command::new("runuser");
        c.args(["-u", "postgres", "--", "sh", "-c", &watch]);
        c
    } else {
        let mut c = Command::new("sh");
        c.args(["-c", &watch]);
        c
    };
    let watchdog = sh.stdin(Stdio::null()).stdout(Stdio::null()).stderr(Stdio::null()).spawn().unwrap();
    let ready = Instant::now();
    while !Command::new(bin.join("pg_isready")).arg("-h").arg(&dir).arg("-p").arg(port.to_string()).output().is_ok_and(|o| o.status.success()) {
        assert!(ready.elapsed() < Duration::from_secs(30), "the test server didn't start");
        std::thread::sleep(Duration::from_millis(100));
    }
    let sql = format!("CREATE ROLE scram LOGIN PASSWORD '{PASSWORD}';
SET password_encryption = 'md5';
CREATE ROLE md5 LOGIN PASSWORD '{PASSWORD}';
RESET password_encryption;
CREATE ROLE plain LOGIN PASSWORD '{PASSWORD}';
");
    run_ok(Command::new(bin.join("psql")).arg("-h").arg(&dir).arg("-p").arg(port.to_string())
        .args(["-U", "admin", "-d", "postgres", "-v", "ON_ERROR_STOP=1", "-q", "-c", &sql, "-c", "CREATE DATABASE shelf OWNER scram"]));
    Server { dir, port, _watchdog: watchdog }
}

impl Server {
    /// A URL over TLS to 127.0.0.1 as `user`, trusting `ca`.
    fn tls(&self, user: &str, ca: &str, extra: &str) -> String {
        format!("postgresql://{user}:{PASSWORD}@localhost:{}/shelf?sslrootcert={}{extra}", self.port, self.dir.join(ca).display())
    }

    /// The server's Unix socket, as `user`.
    fn socket(&self, user: &str) -> String {
        format!("host={} port={} user={user} password={PASSWORD} dbname=shelf", self.dir.display(), self.port)
    }
}

const MANIFEST: &str = "[package]\nname = \"shelf\"\n\n[database.main]\nengine = \"postgres\"\n";

/// Builds and runs a program connecting to `url` with `args` after it
/// and then running `work`; gives everything it printed.
fn program(name: &str, url: &str, args: &str, work: &str) -> String {
    program_with(name, url, args, "SqlError", work)
}

fn program_with(name: &str, url: &str, args: &str, sql: &str, work: &str) -> String {
    program_importing(name, url, args, sql, "", work)
}

/// As `program_with`, with more import lines before `work`.
fn program_importing(name: &str, url: &str, args: &str, sql: &str, imports: &str, work: &str) -> String {
    program_in(name, url, args, sql, imports, work, &[])
}

/// As `program_importing`, run with the environment variables `env`.
fn program_in(name: &str, url: &str, args: &str, sql: &str, imports: &str, work: &str, env: &[(&str, &str)]) -> String {
    let app = format!(r#"import std.postgres.{{Db, connect}}
import std.sql.{{{sql}}}
{imports}import std.secret.{{Secret}}
import std.fs.{{read_text}}

fn main() {{
    url = read_text("url.txt") catch _e {{
        print("no url")
        return
    }}
    db = connect(Secret(value: url.trim()){args}) catch e {{
        print("refused: {{e}}")
        return
    }}
    work(db) catch e => print("failed: {{e}}")
}}

{work}
"#);
    let dir = std::env::temp_dir().join(format!("fastc-postgres-app-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("fastc.toml"), MANIFEST).unwrap();
    std::fs::write(dir.join("app.fc"), app).unwrap();
    std::fs::write(dir.join("url.txt"), url).unwrap();
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_fastc"));
    cmd.env_remove("FASTC_STRICT");
    for var in ["PGHOST", "PGHOSTADDR", "PGPORT", "PGSERVICE", "PGSERVICEFILE", "PGPASSFILE", "PGPASSWORD", "PGSSLMODE", "PGREQUIREAUTH",
        "PGCHANNELBINDING", "PGGSSENCMODE", "PGSSLMINPROTOCOLVERSION", "PGUSER", "PGDATABASE"] {
        cmd.env_remove(var);
    }
    for (k, v) in env {
        cmd.env(k, v);
    }
    let out = cmd.current_dir(&dir).args(["run", "app.fc"]).output().unwrap();
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(out.status.success(), "{name}: {text}");
    assert!(!text.contains(PASSWORD), "{name}: the output repeats the password:\n{text}");
    let _ = std::fs::remove_dir_all(&dir);
    text
}

const PING: &str = "fn work(db: Db) fails SqlError {
    n: int = db.one(sql { SELECT 41 + 1 })?
    print(\"answer {n}\")
}";

#[test]
fn scram_over_verified_tls_connects() {
    let s = server();
    let out = program("scram", &s.tls("scram", "ca.crt", ""), "", PING);
    assert_eq!(out.trim(), "answer 42");
    // sslmode=verify-full written out is the same.
    let out = program("scram-written", &s.tls("scram", "ca.crt", "&sslmode=verify-full"), "", PING);
    assert_eq!(out.trim(), "answer 42");
}

#[test]
fn md5_and_plain_passwords_are_refused() {
    let s = server();
    for user in ["md5", "plain"] {
        let out = program(&format!("login-{user}"), &s.tls(user, "ca.crt", ""), "", PING);
        assert!(out.starts_with("refused: CantOpen"), "{user}: {out}");
        assert!(out.contains("scram-sha-256"), "{user}: {out}");
    }
}

#[test]
fn tls_that_doesnt_verify_the_server_is_refused() {
    let s = server();
    for mode in ["require", "verify-ca", "prefer", "disable"] {
        let out = program(&format!("mode-{mode}"), &s.tls("scram", "ca.crt", &format!("&sslmode={mode}")), "", PING);
        assert!(out.contains(&format!("refused: CantOpen(message: \"sslmode={mode} doesn't verify the server")), "{mode}: {out}");
    }
    // A certificate from a CA the client doesn't trust.
    let out = program("other-ca", &s.tls("scram", "other.crt", ""), "", PING);
    assert!(out.starts_with("refused: CantOpen"), "{out}");
    assert!(out.contains("certificate"), "{out}");
}

#[test]
fn the_login_policy_cant_be_loosened_in_the_url() {
    let s = server();
    let out = program("require-auth", &s.tls("scram", "ca.crt", "&require_auth=md5"), "", PING);
    assert!(out.contains("require_auth is set by connect"), "{out}");
    let out = program("binding", &s.tls("scram", "ca.crt", "&channel_binding=disable"), "", PING);
    assert!(out.contains("channel_binding=disable is refused"), "{out}");
    let out = program("not-a-url", "postgresql://[nope", "", PING);
    assert!(out.contains("the URL isn't one libpq reads"), "{out}");
}

/// A listener on one of this machine's addresses that isn't loopback,
/// and how many connections it has had so far. A host `connect` refuses
/// must never be connected to, so these count none.
struct Elsewhere {
    listener: TcpListener,
    host: String,
    port: u16,
}

impl Elsewhere {
    fn new() -> Elsewhere {
        // The address the system would send from: no packet is sent.
        let routed = std::net::UdpSocket::bind("0.0.0.0:0").ok()
            .and_then(|u| u.connect("198.51.100.1:9").ok().and_then(|()| u.local_addr().ok()))
            .map(|a| a.ip());
        let listed = || Command::new("hostname").arg("-I").output().ok()
            .and_then(|o| String::from_utf8_lossy(&o.stdout).split_whitespace().filter_map(|w| w.parse().ok()).next());
        let ip: std::net::IpAddr = routed.filter(|ip| !ip.is_loopback() && !ip.is_unspecified()).or_else(listed)
            .filter(|ip: &std::net::IpAddr| ip.is_ipv4() && !ip.is_loopback())
            .expect("these tests need an IPv4 address on this machine that isn't loopback");
        let listener = TcpListener::bind((ip, 0)).unwrap();
        listener.set_nonblocking(true).unwrap();
        let port = listener.local_addr().unwrap().port();
        Elsewhere { listener, host: ip.to_string(), port }
    }

    fn connections(&self) -> usize {
        let mut n = 0;
        while self.listener.accept().is_ok() {
            n += 1;
        }
        n
    }
}

const NOT_LOCAL: &str = "`insecure_local` is for a Unix socket, localhost or a loopback address";

/// Prints the address the server was reached at: `socket` for a Unix
/// socket.
const WHERE: &str = "fn work(db: Db) fails SqlError {
    at: str = db.one(sql { SELECT coalesce(host(inet_server_addr()), 'socket') })?
    print(\"at {at}\")
}";

#[test]
fn insecure_local_is_for_this_machine_only() {
    let s = server();
    let out = program("socket", &s.socket("scram"), ", insecure_local: true", WHERE);
    assert_eq!(out.trim(), "at socket");
    // Without it a socket is refused: libpq never uses TLS on one.
    let out = program("socket-strict", &s.socket("scram"), "", PING);
    assert!(out.contains("a Unix socket has no TLS: pass `insecure_local: true`"), "{out}");
    let out = program("remote", &format!("postgresql://scram:{PASSWORD}@db.example.com/shelf"), ", insecure_local: true", PING);
    assert!(out.contains(NOT_LOCAL), "{out}");
    let out = program("wrong-password", &s.socket("scram").replace(PASSWORD, "wrong-guess-123"), ", insecure_local: true", PING);
    assert!(out.starts_with("refused: CantOpen") && !out.contains("wrong-guess-123"), "{out}");
    // localhost is this machine's loopback address, whatever a lookup
    // would say, and so is a loopback address written out.
    let tcp = |host: &str| format!("postgresql://scram:{PASSWORD}@{host}:{}/shelf", s.port);
    for host in ["localhost", "LocalHost", "127.0.0.1"] {
        let out = program(&format!("loopback-{host}"), &tcp(host), ", insecure_local: true", WHERE);
        assert_eq!(out.trim(), "at 127.0.0.1", "{host}");
    }
    // Any other name is looked up, so it is refused, even one that
    // usually means this machine.
    for host in ["127.1", "localhost.", "ip6-localhost"] {
        let out = program(&format!("named-{host}"), &tcp(host), ", insecure_local: true", PING);
        assert!(out.contains(NOT_LOCAL), "{host}: {out}");
    }
}

#[test]
fn insecure_local_judges_every_host_in_a_list() {
    let s = server();
    let far = Elsewhere::new();
    let dir = s.dir.display().to_string();
    let user = format!("user=scram password={PASSWORD} dbname=shelf");
    // Every host this machine: the first that answers is used.
    let out = program("list-local", &format!("host={dir},localhost port={} {user}", s.port), ", insecure_local: true", WHERE);
    assert_eq!(out.trim(), "at socket");
    let out = program("list-local-tcp", &format!("host=localhost,{dir} port={} {user}", s.port), ", insecure_local: true", WHERE);
    assert_eq!(out.trim(), "at 127.0.0.1");
    // One host elsewhere refuses the whole list before any is tried.
    let out = program("list-far", &format!("host={dir},{} port={},{} {user}", far.host, s.port, far.port), ", insecure_local: true", PING);
    assert!(out.contains(NOT_LOCAL), "{out}");
    let out = program("list-far-addr", &format!("host=localhost,localhost hostaddr=127.0.0.1,{} port={},{} {user}", far.host, s.port, far.port),
        ", insecure_local: true", PING);
    assert!(out.contains(NOT_LOCAL), "{out}");
    let out = program("addr-name", &format!("host=localhost hostaddr=localhost port={} {user}", s.port), ", insecure_local: true", PING);
    assert!(out.contains("`insecure_local` needs hostaddr to be a numeric loopback address"), "{out}");
    let out = program("list-uneven", &format!("host={dir},localhost hostaddr=127.0.0.1 port={} {user}", s.port), ", insecure_local: true", PING);
    assert!(out.contains("host and hostaddr list different numbers of hosts"), "{out}");
    let out = program("ports-uneven", &format!("host={dir},localhost,localhost port=1,2 {user}"), ", insecure_local: true", PING);
    assert!(out.contains("port lists a different number of ports"), "{out}");
    // An abstract socket is this machine too: libpq is asked, and finds
    // nothing there.
    let out = program("abstract", &format!("host=@fastc-none-{} port={} {user}", std::process::id(), s.port), ", insecure_local: true", PING);
    assert!(out.starts_with("refused: CantOpen") && !out.contains(NOT_LOCAL), "{out}");
    // Over TLS, a socket anywhere in the list is refused.
    let out = program("list-tls-socket", &format!("host=localhost,{dir} port={} {user} sslrootcert={dir}/ca.crt", s.port), "", PING);
    assert!(out.contains("a Unix socket has no TLS"), "{out}");
    assert_eq!(far.connections(), 0, "a refused host was connected to");
    // Over TLS the same host is tried, and counted: it never answers.
    let out = program("tls-far", &format!("host={} port={} {user} connect_timeout=2 sslrootcert={dir}/ca.crt", far.host, far.port), "", PING);
    assert!(out.starts_with("refused: CantOpen"), "{out}");
    assert_eq!(far.connections(), 1, "{out}");
}

#[test]
fn the_environment_cant_send_insecure_local_elsewhere() {
    let s = server();
    let far = Elsewhere::new();
    let dir = s.dir.display().to_string();
    let hostless = format!("port={} user=scram password={PASSWORD} dbname=shelf", s.port);
    let run = |name: &str, url: &str, env: &[(&str, &str)]| program_in(name, url, ", insecure_local: true", "SqlError", "", WHERE, env);
    // The host from PGHOST, and the port from PGPORT, when the URL has
    // none: a socket is local.
    let out = run("env-socket", &hostless, &[("PGHOST", &dir)]);
    assert_eq!(out.trim(), "at socket");
    let out = run("env-port", &format!("user=scram password={PASSWORD} dbname=shelf"), &[("PGHOST", &dir), ("PGPORT", &s.port.to_string())]);
    assert_eq!(out.trim(), "at socket");
    let far_port = far.port.to_string();
    let out = run("env-remote", "user=scram dbname=shelf", &[("PGHOST", &far.host), ("PGPORT", &far_port)]);
    assert!(out.contains(NOT_LOCAL), "{out}");
    let out = run("env-name", &hostless, &[("PGHOST", "db.example.com")]);
    assert!(out.contains(NOT_LOCAL), "{out}");
    // PGHOSTADDR is the address libpq connects to, whatever the host.
    let out = run("env-addr", &format!("host=localhost user=scram password={PASSWORD} dbname=shelf"),
        &[("PGHOSTADDR", &far.host), ("PGPORT", &far_port)]);
    assert!(out.contains(NOT_LOCAL), "{out}");
    // A password file gives passwords, never hosts.
    let passfile = s.dir.join(format!("pgpass-{}", std::process::id()));
    std::fs::write(&passfile, format!("*:*:*:scram:{PASSWORD}\n")).unwrap();
    run_ok(Command::new("chmod").arg("600").arg(&passfile));
    let passfile = passfile.display().to_string();
    let out = run("passfile", &format!("port={} user=scram dbname=shelf", s.port), &[("PGHOST", &dir), ("PGPASSFILE", &passfile)]);
    assert_eq!(out.trim(), "at socket");
    let out = run("passfile-far", "host=localhost user=scram dbname=shelf", &[("PGPASSFILE", &passfile), ("PGHOSTADDR", &far.host), ("PGPORT", &far_port)]);
    assert!(out.contains(NOT_LOCAL), "{out}");
    // A service file can name any host, so connect reads none; one that
    // nothing names is never read.
    let services = s.dir.join(format!("services-{}.conf", std::process::id()));
    std::fs::write(&services, format!("[shelf]\nhost={}\nport={}\n", far.host, far.port)).unwrap();
    let services = services.display().to_string();
    let service_refusal = "connect doesn't read a service file";
    let out = run("url-service", "service=shelf user=scram dbname=shelf", &[("PGSERVICEFILE", &services)]);
    assert!(out.contains(service_refusal), "{out}");
    let out = run("env-service", "user=scram dbname=shelf", &[("PGSERVICEFILE", &services), ("PGSERVICE", "shelf")]);
    assert!(out.contains(service_refusal), "{out}");
    let out = run("unnamed-service", &hostless, &[("PGHOST", &dir), ("PGSERVICEFILE", &services)]);
    assert_eq!(out.trim(), "at socket");
    let out = program_in("tls-service", &format!("{}&service=shelf", s.tls("scram", "ca.crt", "")), "", "SqlError", "", PING,
        &[("PGSERVICEFILE", &services)]);
    assert!(out.contains(service_refusal), "{out}");
    assert_eq!(far.connections(), 0, "a refused host was connected to");
}

#[test]
fn the_environment_cant_weaken_tls() {
    let s = server();
    let work = "fn work(db: Db) fails SqlError {
    tls: bool = db.one(sql { SELECT ssl FROM pg_stat_ssl WHERE pid = pg_backend_pid() })?
    print(\"tls {tls}\")
}";
    let weaker = [("PGSSLMODE", "disable"), ("PGREQUIREAUTH", "password"), ("PGCHANNELBINDING", "disable"),
        ("PGGSSENCMODE", "require"), ("PGSSLMINPROTOCOLVERSION", "TLSv1")];
    let out = program_in("env-weaker", &s.tls("scram", "ca.crt", ""), "", "SqlError", "", work, &weaker);
    assert_eq!(out.trim(), "tls true");
    // A server's certificate is still checked against the CA it names.
    let out = program_in("env-weaker-ca", &s.tls("scram", "other.crt", ""), "", "SqlError", "", work, &weaker);
    assert!(out.starts_with("refused: CantOpen") && out.contains("certificate"), "{out}");
    // A server asking for a plain password is still refused.
    let out = program_in("env-weaker-login", &s.tls("plain", "ca.crt", ""), "", "SqlError", "", work, &weaker);
    assert!(out.starts_with("refused: CantOpen") && out.contains("scram-sha-256"), "{out}");
    // PGHOST naming a socket when the URL has no host is refused too.
    let hostless = format!("port={} user=scram password={PASSWORD} dbname=shelf", s.port);
    let out = program_in("env-tls-socket", &hostless, "", "SqlError", "", work, &[("PGHOST", &s.dir.display().to_string())]);
    assert!(out.contains("a Unix socket has no TLS"), "{out}");
    let out = program("gss-required", &s.tls("scram", "ca.crt", "&gssencmode=require"), "", PING);
    assert!(out.contains("gssencmode=require is refused"), "{out}");
}

#[test]
fn text_with_a_nul_byte_is_refused_not_shortened() {
    let s = server();
    let work = r#"fn work(db: Db) fails SqlError {
    name = "admin\0x"
    n: int = db.one(sql { SELECT length($name::text) })?
    print("bound {n}")
}"#;
    let out = program("nul-text", &s.socket("scram"), ", insecure_local: true", work);
    assert_eq!(out.trim(), r#"failed: Range(name: "$1", value: "text with a NUL byte")"#);
    // Bytes are sent with their length, NUL bytes included.
    let work = r#"fn work(db: Db) fails SqlError {
    raw = "h\0i".bytes()
    n: int = db.one(sql { SELECT length($raw::bytea) })?
    print("bound {n}")
}"#;
    let out = program("nul-bytes", &s.socket("scram"), ", insecure_local: true", work);
    assert_eq!(out.trim(), "bound 3");
}

#[test]
fn statements_run_and_rows_decode() {
    let s = server();
    let work = r#"type Book(id: int, title: str, price: float?, cover: [byte]?, kept: bool, year: i16, added: str)
type Short(id: int)

fn work(db: Db) fails SqlError {
    db.exec("DROP TABLE IF EXISTS book; CREATE TABLE book (id bigint PRIMARY KEY, title text NOT NULL, price double precision, cover bytea, kept boolean NOT NULL, year smallint NOT NULL, added date NOT NULL, cost numeric)")?
    title = "Dune"
    cover = "hi".bytes()
    n = db.run(sql { INSERT INTO book VALUES (1, $title, 9.5, $cover, true, 1965, '2026-01-02', 1.25), (2, 'Emma', NULL, NULL, false, 1815, '2026-01-03', NULL) })?
    print("inserted {n}")
    b: Book = db.one(sql { SELECT id, title, price, cover, kept, year, added FROM book WHERE id = $(1) })?
    print("{b.title} {b.price} {b.cover} {b.kept} {b.year} {b.added}")
    rows: [Book] = db.all(sql { SELECT id, title, price, cover, kept, year, added FROM book ORDER BY id })?
    print("{rows.count()} {rows[1].price} {rows[1].cover}")
    missing: Short? = db.maybe(sql { SELECT id FROM book WHERE id = $(9) })?
    print("{missing}")
    changed = db.run("UPDATE book SET kept = $1 WHERE id > $2", [Int(v: 1), Int(v: 0)])?
    print("changed {changed}")
    _cost: float = db.one(sql { SELECT cost FROM book WHERE id = 1 }) catch e {
        print("cost: {e}")
        0.0
    }
    _many: Short = db.one(sql { SELECT id FROM book }) catch e {
        print("many: {e}")
        Short(id: 0)
    }
    _dup = db.run(sql { INSERT INTO book VALUES (1, 'again', NULL, NULL, false, 1, '2026-01-01', NULL) }) catch e {
        print("dup: {e}")
        0
    }
    _big = db.run(sql { UPDATE book SET year = 40000 }) catch e {
        print("big: {e}")
        0
    }
    # A data exception quotes the value it refused: never shown.
    secret = "private-value-77"
    _syntax = db.run(sql { UPDATE book SET year = $secret::smallint }) catch e {
        print("syntax: {e}")
        0
    }
    wide = "99999"
    _range = db.run(sql { UPDATE book SET year = $wide::smallint }) catch e {
        print("range: {e}")
        0
    }
}"#;
    let out = program_with("rows", &s.tls("scram", "ca.crt", ""), "", "SqlError, Value", work);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines, [
        "inserted 2",
        "Dune 9.5 [104, 105] true 1965 2026-01-02",
        "2 none none",
        "none",
        "changed 2",
        "cost: Column(name: \"cost\", message: \"is numeric, not a float\")",
        "many: TooManyRows",
        "dup: Constraint(message: \"duplicate key value violates unique constraint \\\"book_pkey\\\"\")",
        "big: Engine(code: \"22003\", message: \"smallint out of range\")",
        "syntax: Engine(code: \"22P02\", message: \"invalid input syntax for type smallint: \\\"…\\\"\")",
        "range: Engine(code: \"22003\", message: \"value \\\"…\\\" is out of range for type smallint\")",
    ], "{out}");
    assert!(!out.contains("private-value-77") && !out.contains("99999"), "{out}");
}

#[test]
fn sqlstates_map_to_the_kinds_every_engine_shares() {
    let s = server();
    let work = r#"fn raise(db: Db, code: str) {
    db.exec(trusted_raise(code)) catch e {
        print("{code}: {e}")
    }
}

fn trusted_raise(code: str) -> Sql = trusted("DO $$ BEGIN RAISE EXCEPTION 'raised %', 1 USING ERRCODE = '{code}'; END $$", "a test's fixed codes")

fn work(db: Db) fails SqlError {
    for code in ["40001", "40P01", "25006", "55P03", "23505", "P0001"] {
        raise(db, code)
    }
    a = retryable(SerializationFailure(message: "x"))
    b = retryable(Deadlock(message: "x"))
    c = retryable(Engine(code: "P0001", message: "x"))
    print("retryable {a} {b} {c}")
}"#;
    let out = program_with("sqlstate", &s.tls("scram", "ca.crt", ""), "", "SqlError, Sql, trusted, retryable", work);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines, [
        "40001: SerializationFailure(message: \"raised 1\")",
        "40P01: Deadlock(message: \"raised 1\")",
        "25006: ReadOnly(message: \"raised 1\")",
        "55P03: Busy(message: \"raised 1\")",
        "23505: Constraint(message: \"raised 1\")",
        "P0001: Engine(code: \"P0001\", message: \"raised 1\")",
        "retryable true true false",
    ], "{out}");
}

/// `fastc check` on `app` in a project with `manifest` (none when empty):
/// the diagnostics it prints.
fn check(name: &str, manifest: &str, app: &str) -> String {
    let dir = std::env::temp_dir().join(format!("fastc-postgres-check-{name}-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    if !manifest.is_empty() {
        std::fs::write(dir.join("fastc.toml"), manifest).unwrap();
    }
    std::fs::write(dir.join("app.fc"), app).unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_fastc")).current_dir(&dir).args(["check", "app.fc"]).output().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    let text = format!("{}{}", String::from_utf8_lossy(&out.stdout), String::from_utf8_lossy(&out.stderr));
    assert!(!out.status.success(), "{name}: expected errors:\n{text}");
    text
}

#[test]
fn each_engine_opens_only_its_own_databases() {
    let connect = "import std.postgres.{connect}\nimport std.secret.{Secret}\n\nfn main() {\n    _db = connect(Secret(value: \"\")) catch _ {\n        return\n    }\n}\n";
    let out = check("implicit", "", connect);
    assert!(out.contains("`connect` opens a PostgreSQL database, and the program's one database, `main`, is SQLite's: no fastc.toml declares it"), "{out}");
    assert!(out.contains("[database.main] engine = \"postgres\""), "{out}");
    let open = "import std.sqlite.{open}\n\nfn main() {\n    _db = open(\":memory:\") catch _ {\n        return\n    }\n}\n";
    let out = check("open", MANIFEST, open);
    assert!(out.contains("database `main` is a PostgreSQL database, which `open` doesn't open"), "{out}");
    assert!(out.contains("std.postgres's `connect(url)`"), "{out}");
}

#[test]
fn what_postgresql_doesnt_have_yet_is_refused_by_name() {
    let table = "import std.postgres.{Db}\n\ntype Book(id: int, title: str) table books\n\nfn main() {}\n";
    let out = check("table", MANIFEST, table);
    assert!(out.contains("a PostgreSQL database, and `table` records are SQLite's for now"), "{out}");
    let migrations = "[package]\nname = \"shelf\"\n\n[database.main]\nengine = \"postgres\"\nmigrations = \"migrations/main\"\n";
    let out = check("migrations", migrations, "fn main() {}\n");
    assert!(out.contains("a PostgreSQL database's schema is read from its catalogue"), "{out}");
}

#[test]
fn uuid_columns_bind_and_read_as_uuid_in_time_order() {
    let s = server();
    let work = r#"type Order(id: Uuid, item: str, parent: Uuid?)

fn work(db: Db) fails SqlError {
    db.exec("DROP TABLE IF EXISTS orders; CREATE TABLE orders (id uuid PRIMARY KEY, item text NOT NULL, parent uuid, code text)")?
    mut ids: [Uuid] = []
    # Made out of order in time: uuid's order is what sorts them.
    for ms in [5000, 1000, 3000] {
        u = time_v7(ms) catch v7()
        ids.push(u)
        item = "at {ms}"
        db.run(sql { INSERT INTO orders (id, item, code) VALUES ($u, $item, $(u.to_str())) })?
    }
    parent: Uuid? = ids[0]
    db.run(sql { UPDATE orders SET parent = $parent WHERE id = $(ids[1]) })?
    rows: [Order] = db.all(sql { SELECT id, item, parent FROM orders ORDER BY id })?
    print(rows.map(it.item), rows.map(it.id) == ids.sort_by(it))
    print(rows.map(it.parent))
    one: Uuid = db.one(sql { SELECT id FROM orders WHERE item = 'at 3000' })?
    print(one == ids[2])
    _text: Uuid = db.one(sql { SELECT code FROM orders WHERE item = 'at 3000' }) catch e {
        print("text: {e}")
        v7()
    }
}"#;
    let out = program_importing("uuids", &s.tls("scram", "ca.crt", ""), "", "SqlError", "import std.uuid.{Uuid, time_v7, v7}\n", work);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 4, "{out}");
    assert_eq!(lines[0], "[\"at 1000\", \"at 3000\", \"at 5000\"] true", "{out}");
    // The first row, made at 1000 ms, has the one made at 5000 ms (0x1388)
    // as its parent.
    assert!(lines[1].starts_with("[00000000-1388-7") && lines[1].ends_with(", none, none]"), "{out}");
    assert_eq!(lines[2], "true", "{out}");
    assert_eq!(lines[3], "text: Column(name: \"code\", message: \"is text, not a Uuid (uuid)\")", "{out}");
}

/// ADR 0084 Revision 2: each form begins with its own statement, which
/// the server reports back from inside the block.
#[test]
fn each_transaction_form_runs_its_isolation_level() {
    let s = server();
    let work = r#"fn level(db: Db) -> str fails SqlError = db.one(sql {
    SELECT current_setting('transaction_isolation') || ' ' || current_setting('transaction_read_only') || ' ' || current_setting('transaction_deferrable')
})?

fn work(db: Db) fails SqlError {
    a = transaction db as tx { level(tx)? }
    print("transaction: {a}")
    b = transaction snapshot db as tx { level(tx)? }
    print("snapshot: {b}")
    c = transaction serializable db as tx { level(tx)? }
    print("serializable: {c}")
    d = transaction read db as tx { level(tx)? }
    print("read: {d}")
    e = transaction read serializable db as tx { level(tx)? }
    print("read serializable: {e}")
    outside = level(db)?
    print("outside: {outside}")
}"#;
    let out = program("forms", &s.tls("scram", "ca.crt", ""), "", work);
    assert_eq!(out.lines().collect::<Vec<_>>(), [
        "transaction: read committed off off",
        "snapshot: repeatable read off off",
        "serializable: serializable off off",
        "read: repeatable read on off",
        "read serializable: serializable on on",
        "outside: read committed off off",
    ], "{out}");
}

/// A block's writes are kept when it ends and undone when it fails; a
/// nested block is a savepoint whose failure can be caught; `read` is
/// enforced by the server; SQL in `exec` that would end the block's
/// transaction is refused before it runs (quoted and commented words
/// aren't statements); a failure caught outside a block still aborts the
/// block; the connection's own handle is refused while a block is open.
#[test]
fn blocks_keep_or_undo_their_writes() {
    let s = server();
    let work = r#"type Stop = Boom

fn count(db: Db) -> int fails SqlError = db.one(sql { SELECT count(*)::int FROM kept })?

fn failing(db: Db) fails SqlError | Stop {
    transaction db as tx {
        _n = tx.run(sql { INSERT INTO kept VALUES (2) })?
        fail Boom
    }
}

fn nested(db: Db) fails SqlError {
    transaction db as tx {
        _a = tx.run(sql { INSERT INTO kept VALUES (3) })?
        transaction tx as inner {
            _b = inner.run(sql { INSERT INTO kept VALUES (4) })?
            _c = inner.run(sql { INSERT INTO kept VALUES (3) })?
        } catch e {
            print("inner: {e}")
        }
        _d = tx.run(sql { INSERT INTO kept VALUES (5) })?
    }
}

fn read_only(db: Db) fails SqlError {
    transaction read db as tx {
        tx.exec(trusted("INSERT INTO kept VALUES (9)", "a test of the server's read-only check"))?
    }
}

fn manual(db: Db) fails SqlError {
    transaction db as tx {
        _n = tx.run(sql { INSERT INTO kept VALUES (8) })?
        tx.exec(trusted("SELECT 1; /* ; */ commit", "a test of SQL that ends the block's transaction"))?
    }
}

fn quoted(db: Db) fails SqlError {
    transaction db as tx {
        tx.exec(trusted("INSERT INTO notes VALUES ('; COMMIT'), ($q$; ROLLBACK$q$); -- ; COMMIT", "a test of quoted words"))?
    }
}

fn swallow(db: Db) {
    db.run(sql { INSERT INTO kept VALUES (1) }) catch e {
        print("swallowed: {e}")
        0
    }
}

fn bad_value(db: Db) {
    marker = "zq-marker-7"
    n: int = db.one(sql { SELECT $marker::smallint }) catch e {
        print("value: {e}")
        0
    }
    print("value read: {n}")
}

fn work(db: Db) fails SqlError {
    db.exec(sql { DROP TABLE IF EXISTS kept })?
    db.exec(sql { CREATE TABLE kept (n int PRIMARY KEY) })?
    transaction db as tx {
        _n = tx.run(sql { INSERT INTO kept VALUES (1) })?
    }
    print("kept: {count(db)?}")
    failing(db) catch e {
        print("failing: {e}")
    }
    print("after failing: {count(db)?}")
    nested(db)?
    ns: [int] = db.all(sql { SELECT n FROM kept ORDER BY n })?
    print("after nested: {ns}")
    read_only(db) catch e {
        print("read: {e}")
    }
    manual(db) catch e {
        print("manual: {e}")
    }
    print("after manual: {count(db)?}")
    db.exec(sql { CREATE TABLE IF NOT EXISTS notes (t text) })?
    quoted(db)?
    notes: int = db.one(sql { SELECT count(*)::int FROM notes })?
    print("quoted: {notes}")
    transaction db as tx {
        swallow(tx)
        _n = tx.run(sql { INSERT INTO kept VALUES (6) })?
    } catch e {
        print("aborted: {e}")
    }
    alias = db
    transaction db as _tx {
        _n = alias.run(sql { INSERT INTO kept VALUES (7) })?
    } catch e {
        print("alias: {e}")
    }
    transaction db as tx {
        bad_value(tx)
    } catch e {
        print("value aborted: {e}")
    }
    print("after: {count(db)?}")
}"#;
    let out = program_with("blocks", &s.tls("scram", "ca.crt", ""), "", "SqlError, trusted", work);
    assert_eq!(out.lines().collect::<Vec<_>>(), [
        "kept: 1",
        "failing: Boom",
        "after failing: 1",
        "inner: Constraint(message: \"duplicate key value violates unique constraint \\\"kept_pkey\\\"\")",
        "after nested: [1, 3, 5]",
        "read: ReadOnly(message: \"cannot execute INSERT in a read-only transaction\")",
        "manual: InTransaction(message: \"a `transaction` block is open: its transaction is begun, kept and undone by the block, not by BEGIN, COMMIT, ROLLBACK, SAVEPOINT or RELEASE\")",
        "after manual: 3",
        "quoted: 2",
        "swallowed: Constraint(message: \"duplicate key value violates unique constraint \\\"kept_pkey\\\"\")",
        "aborted: TransactionAborted(first: \"duplicate key value violates unique constraint \\\"kept_pkey\\\"\")",
        "alias: InTransaction(message: \"a `transaction` block is open on this connection: run the statement through the block's handle\")",
        "value: Engine(code: \"22P02\", message: \"invalid input syntax for type smallint: \\\"…\\\"\")",
        "value read: 0",
        "value aborted: TransactionAborted(first: \"invalid input syntax for type smallint: \\\"…\\\"\")",
        "after: 3",
    ], "{out}");
    assert!(!out.contains("zq-marker-7"), "{out}");
}

/// Write skew: two doctors on call, each transaction sees both and takes
/// one off. `snapshot` lets both commit; `serializable` fails one with
/// SerializationFailure (ADR 0084 Revision 2's acceptance).
#[test]
fn write_skew_commits_under_snapshot_and_fails_under_serializable() {
    let s = server();
    let url = s.tls("scram", "ca.crt", "");
    let work = format!(r#"fn reset(db: Db) fails SqlError {{
    db.exec(sql {{ DROP TABLE IF EXISTS doctors }})?
    db.exec(sql {{ CREATE TABLE doctors (name text PRIMARY KEY, on_call boolean NOT NULL) }})?
    db.exec(sql {{ INSERT INTO doctors VALUES ('alice', true), ('bob', true) }})?
}}

fn on_call(db: Db) -> int fails SqlError = db.one(sql {{ SELECT count(*)::int FROM doctors WHERE on_call }})?

fn off(db: Db, name: str) fails SqlError {{
    _n = db.run(sql {{ UPDATE doctors SET on_call = false WHERE name = $name }})?
}}

fn snapshot(db: Db, other: Db) fails SqlError {{
    transaction snapshot db as a {{
        seen = on_call(a)?
        transaction snapshot other as b {{
            if on_call(b)? == 2 {{
                off(b, "bob")?
            }}
        }}
        if seen == 2 {{
            off(a, "alice")?
        }}
    }}
}}

fn serializable(db: Db, other: Db) fails SqlError {{
    transaction serializable db as a {{
        seen = on_call(a)?
        transaction serializable other as b {{
            if on_call(b)? == 2 {{
                off(b, "bob")?
            }}
        }}
        if seen == 2 {{
            off(a, "alice")?
        }}
    }}
}}

fn work(db: Db) fails SqlError {{
    other = connect(Secret(value: "{url}"))?
    reset(db)?
    snapshot(db, other)?
    print("snapshot: {{on_call(db)?}} on call")
    reset(db)?
    serializable(db, other) catch e {{
        print("serializable: {{e}}, retryable {{retryable(e)}}")
    }}
    print("after: {{on_call(db)?}} on call")
}}"#);
    let out = program_with("skew", &url, "", "SqlError, retryable", &work);
    let lines: Vec<&str> = out.lines().collect();
    assert_eq!(lines.len(), 3, "{out}");
    assert_eq!(lines[0], "snapshot: 0 on call");
    assert!(lines[1].starts_with("serializable: SerializationFailure(message: \"could not serialize access"), "{out}");
    assert!(lines[1].ends_with("retryable true"), "{out}");
    assert_eq!(lines[2], "after: 1 on call");
}

/// The connection lost during COMMIT: whether the transaction was kept
/// isn't known, so the block fails with CommitUnknown, not as retryable.
#[test]
fn a_connection_lost_during_commit_is_commit_unknown() {
    let s = server();
    let url = s.tls("scram", "ca.crt", "");
    let work = format!(r#"fn work(db: Db) fails SqlError {{
    other = connect(Secret(value: "{url}"))?
    transaction db as tx {{
        pid: int = tx.one(sql {{ SELECT pg_backend_pid() }})?
        _ended: bool = other.one(sql {{ SELECT pg_terminate_backend($pid::int) }})?
    }} catch e {{
        print("commit: {{e}}, retryable {{retryable(e)}}")
    }}
}}"#);
    let out = program_with("lost", &url, "", "SqlError, retryable", &work);
    assert_eq!(out.trim(), "commit: CommitUnknown(message: \"the connection was lost during COMMIT, so whether the transaction was kept isn't known\"), retryable false", "{out}");
}

#[test]
fn transaction_blocks_are_checked_when_compiling() {
    let nested = "import std.postgres.{Db}\nimport std.sql.{SqlError}\n\nfn work(db: Db) fails SqlError {\n    transaction db as tx {\n        transaction serializable tx as inner {\n            _n = inner.run(sql { SELECT 1 })?\n        }\n    }\n}\n\nfn main() {}\n";
    let out = check("nested", MANIFEST, nested);
    assert!(out.contains("`transaction serializable` is nested in a `transaction` block on the same connection, so it would be a savepoint at the outer block's isolation"), "{out}");
    let write = "import std.postgres.{Db}\nimport std.sql.{SqlError}\n\nfn work(db: Db) fails SqlError {\n    transaction read serializable db as tx {\n        _n = tx.run(sql { DELETE FROM books })?\n    }\n}\n\nfn main() {}\n";
    let out = check("read_write", MANIFEST, write);
    assert!(out.contains("this statement changes the database, inside a `read` transaction block"), "{out}");
}

/// ADR 0084 Revision 2's row locks: `FOR UPDATE` holds a row until its
/// block ends (a second connection's `NOWAIT` is `Busy` until then), and
/// `SKIP LOCKED` lets two consumers take different jobs.
#[test]
fn row_locks_last_until_the_block_ends() {
    let s = server();
    let url = s.tls("scram", "ca.crt", "");
    let work = format!(r#"fn work(db: Db) fails SqlError {{
    other = connect(Secret(value: "{url}"))?
    db.exec(sql {{ DROP TABLE IF EXISTS jobs }})?
    db.exec(sql {{ CREATE TABLE jobs (id int PRIMARY KEY, done boolean NOT NULL DEFAULT false) }})?
    db.exec(sql {{ INSERT INTO jobs (id) VALUES (1), (2) }})?
    transaction db as a {{
        mine: int = a.one(sql {{ SELECT id FROM jobs WHERE id = 1 FOR UPDATE }})?
        print("a holds {{mine}}")
        transaction other as b {{
            _theirs: int = b.one(sql {{ SELECT id FROM jobs WHERE id = 1 FOR UPDATE NOWAIT }})?
        }} catch e {{
            print("b while a holds it: {{e}}")
        }}
    }}
    transaction other as b {{
        got: int = b.one(sql {{ SELECT id FROM jobs WHERE id = 1 FOR NO KEY UPDATE NOWAIT }})?
        print("b after a ended: {{got}}")
    }}
    transaction db as a {{
        first: int = a.one(sql {{ SELECT id FROM jobs WHERE done = false ORDER BY id LIMIT 1 FOR UPDATE SKIP LOCKED }})?
        transaction other as b {{
            second: int = b.one(sql {{ SELECT id FROM jobs WHERE done = false ORDER BY id LIMIT 1 FOR UPDATE SKIP LOCKED }})?
            print("consumers took {{first}} and {{second}}")
        }}
    }}
}}"#);
    let out = program("locks", &url, "", &work);
    assert_eq!(out.lines().collect::<Vec<_>>(), [
        "a holds 1",
        "b while a holds it: Busy(message: \"could not obtain lock on row in relation \\\"jobs\\\"\")",
        "b after a ended: 1",
        "consumers took 1 and 2",
    ], "{out}");
}

/// ADR 0084 PG3c: `lock_timeout` and `statement_timeout` are `SET LOCAL`
/// for the block. A nested block's are put back as the enclosing block
/// had them when it is released (a ROLLBACK TO undoes them itself), and
/// none outlasts the transaction: the connection's next user sees the
/// server's default.
#[test]
fn transaction_limits_end_with_their_block() {
    let s = server();
    let url = s.tls("scram", "ca.crt", "");
    let work = format!(r#"type Stop = Boom

fn setting(db: Db) -> str fails SqlError = db.one(sql {{ SELECT current_setting('lock_timeout') || ' ' || current_setting('statement_timeout') }})?

fn work(db: Db) fails SqlError | Stop {{
    other = connect(Secret(value: "{url}"))?
    db.exec(sql {{ DROP TABLE IF EXISTS jobs }})?
    db.exec(sql {{ CREATE TABLE jobs (id int PRIMARY KEY, done boolean NOT NULL DEFAULT false) }})?
    db.exec(sql {{ INSERT INTO jobs (id) VALUES (1) }})?
    print("before: {{setting(db)?}}")
    transaction db as a lock_timeout 1s statement_timeout 5s {{
        print("outer: {{setting(a)?}}")
        transaction a as inner lock_timeout 200ms {{
            print("inner: {{setting(inner)?}}")
        }}
        print("after inner: {{setting(a)?}}")
        transaction a as inner statement_timeout 3s {{
            print("inner failing: {{setting(inner)?}}")
            fail Boom
        }} catch e {{
            print("inner failed: {{e}}")
        }}
        print("after failed inner: {{setting(a)?}}")
        _held: int = a.one(sql {{ SELECT id FROM jobs WHERE id = 1 FOR UPDATE }})?
        transaction other as b lock_timeout 100ms {{
            _n = b.run(sql {{ UPDATE jobs SET done = true WHERE id = 1 }})?
        }} catch e {{
            print("b waited: {{e}}")
        }}
    }}
    print("after: {{setting(db)?}}, {{setting(other)?}}")
    transaction other as b statement_timeout 100ms {{
        _slept: str = b.one(sql {{ SELECT pg_sleep(2)::text }})?
    }} catch e {{
        print("slow: {{e}}")
    }}
    print("other after: {{setting(other)?}}")
}}"#);
    let out = program("limits", &url, "", &work);
    assert_eq!(out.lines().collect::<Vec<_>>(), [
        "before: 0 0",
        "outer: 1s 5s",
        "inner: 200ms 5s",
        "after inner: 1s 5s",
        "inner failing: 1s 3s",
        "inner failed: Boom",
        "after failed inner: 1s 5s",
        "b waited: Busy(message: \"canceling statement due to lock timeout\")",
        "after: 0 0, 0 0",
        "slow: Engine(code: \"57014\", message: \"canceling statement due to statement timeout\")",
        "other after: 0 0",
    ], "{out}");
}

/// `fastc explain sql` names a PostgreSQL database's engine, not the
/// oldest SQLite, and shows a block's isolation, limits and row locks.
#[test]
fn explain_sql_names_postgresql() {
    let dir = std::env::temp_dir().join(format!("fastc-postgres-explain-{}", std::process::id()));
    let _ = std::fs::remove_dir_all(&dir);
    std::fs::create_dir_all(&dir).unwrap();
    std::fs::write(dir.join("fastc.toml"), MANIFEST).unwrap();
    std::fs::write(dir.join("app.fc"), "import std.postgres.{Db}\nimport std.sql.{SqlError}\n\nfn take(db: Db) -> int fails SqlError {\n    transaction db as tx lock_timeout 2s {\n        id: int = tx.one(sql { SELECT id FROM jobs ORDER BY id LIMIT 1 FOR UPDATE SKIP LOCKED })?\n        id\n    }\n}\n\nfn main() {}\n").unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_fastc")).current_dir(&dir).args(["explain", "sql", "app.fc"]).output().unwrap();
    let _ = std::fs::remove_dir_all(&dir);
    let text = String::from_utf8_lossy(&out.stdout);
    assert!(out.status.success(), "{text}{}", String::from_utf8_lossy(&out.stderr));
    assert!(text.contains("database main: PostgreSQL (std.postgres), 0 migrations"), "{text}");
    assert!(!text.contains("SQLite"), "{text}");
    assert!(text.contains("begun with BEGIN ISOLATION LEVEL READ COMMITTED"), "{text}");
    assert!(text.contains("limits: lock_timeout 2000ms (until the block ends)"), "{text}");
    assert!(text.contains("locks rows: FOR UPDATE SKIP LOCKED"), "{text}");
}

#[test]
fn row_locks_are_refused_where_they_wouldnt_hold() {
    let app = |body: &str| format!("import std.postgres.{{Db}}\nimport std.sql.{{SqlError}}\n\nfn work(db: Db) fails SqlError {{\n{body}\n}}\n\nfn main() {{}}\n");
    let out = check("lock_outside", MANIFEST, &app("    _n: int = db.one(sql { SELECT id FROM jobs FOR UPDATE })?"));
    assert!(out.contains("`FOR UPDATE` outside a `transaction` block would release its lock as soon as the statement ends"), "{out}");
    let out = check("lock_read", MANIFEST, &app("    transaction read db as tx {\n        _n: int = tx.one(sql { SELECT id FROM jobs FOR SHARE })?\n    }"));
    assert!(out.contains("`FOR SHARE` in a `read` block: PostgreSQL refuses row locks in a read-only transaction"), "{out}");
    let sqlite = "import std.sqlite.{Db}\nimport std.sql.{SqlError}\n\nfn work(db: Db) fails SqlError {\n    transaction db as tx {\n        _n: int = tx.one(sql { SELECT id FROM jobs FOR UPDATE })?\n    }\n}\n\nfn main() {}\n";
    let out = check("lock_sqlite", "", sqlite);
    assert!(out.contains("`FOR UPDATE` locks rows, which SQLite doesn't have"), "{out}");
}
