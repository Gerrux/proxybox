use super::*;
use crate::desktop_commands::{browser_directory, chromium_command};
use std::{
    io::{BufRead, BufReader},
    net::{TcpListener, TcpStream},
    process::Stdio,
    thread,
    time::Instant,
};

/// Обе цели имеют один адрес для браузера. У каждого маршрута свой тестовый
/// HTTP-прокси, возвращающий метку выхода и полученную куку.
fn upstream(route: &'static str, target: u16) -> u16 {
    let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let port = listener.local_addr().unwrap().port();
    thread::spawn(move || {
        for socket in listener.incoming().flatten() {
            thread::spawn(move || {
                let _ = serve(socket, route, target);
            });
        }
    });
    port
}

fn headers(reader: &mut impl BufRead) -> io::Result<String> {
    let mut message = String::new();
    loop {
        let mut line = String::new();
        if reader.read_line(&mut line)? == 0 || line == "\r\n" || line == "\n" {
            return Ok(message);
        }
        message.push_str(&line);
    }
}

fn serve(socket: TcpStream, route: &str, target: u16) -> io::Result<()> {
    socket.set_read_timeout(Some(Duration::from_secs(4)))?;
    let mut io = BufReader::new(socket);
    let connect = headers(&mut io)?;
    if !connect.starts_with(&format!("CONNECT 127.0.0.1:{target} ")) {
        return io
            .get_mut()
            .write_all(b"HTTP/1.1 502 Bad Gateway\r\nContent-Length: 0\r\n\r\n");
    }
    io.get_mut()
        .write_all(b"HTTP/1.1 200 Connection Established\r\n\r\n")?;
    let request = headers(&mut io)?;
    let cookie = request
        .lines()
        .find_map(|line| {
            let (name, value) = line.split_once(':')?;
            (name.eq_ignore_ascii_case("cookie")).then(|| value.trim())
        })
        .unwrap_or("none");
    let body = format!(
        r#"<!doctype html><meta charset=utf-8><pre id="seen">route={route} cookie={cookie}</pre>
        <script>
        let previous = localStorage.getItem("profile") || "none";
        document.querySelector("pre").textContent += " storage=" + previous;
        localStorage.setItem("profile", "{route}");
        </script>"#
    );
    write!(
        io.get_mut(),
        "HTTP/1.1 200 OK\r\nContent-Type: text/html; charset=utf-8\r\nCache-Control: no-store\r\nSet-Cookie: profile={route}; Max-Age=3600; Path=/\r\nContent-Length: {}\r\nConnection: close\r\n\r\n{body}",
        body.len()
    )
}

fn sidecar(dir: &Path, route: &'static str, target: u16) -> core_tunnel::Tunnel {
    let node = serde_json::json!({
        "type": "http",
        "server": "127.0.0.1",
        "server_port": upstream(route, target),
    });
    core_tunnel::sidecar(&node, dir).expect("sing-box started")
}

fn visit(exe: &Path, data: &Path, port: u16, target: u16) -> String {
    let mut child = chromium_command(exe, data, port, true)
        .args([
            "--headless",
            "--disable-background-networking",
            "--disable-features=HttpsUpgrades",
            "--dump-dom",
        ])
        .arg(format!("http://127.0.0.1:{target}/"))
        .stdout(Stdio::piped())
        .stderr(Stdio::null())
        .spawn()
        .expect("Helium started");
    let mut stdout = child.stdout.take().unwrap();
    let reader = thread::spawn(move || {
        let mut output = Vec::new();
        stdout.read_to_end(&mut output).expect("Helium output");
        output
    });
    let began = Instant::now();
    while child.try_wait().unwrap().is_none() {
        if began.elapsed() > Duration::from_secs(25) {
            let _ = child.kill();
            let _ = child.wait();
            let _ = reader.join();
            panic!("Helium did not finish using {data:?}");
        }
        thread::sleep(Duration::from_millis(35));
    }
    String::from_utf8_lossy(&reader.join().unwrap()).into_owned()
}

#[test]
#[ignore = "загружает официальный ZIP Helium и запускает два сеанса; нужен PG_SINGBOX"]
fn two_helium_profiles_keep_cookies_storage_and_routes_separate() {
    let scratch = tempfile::tempdir().unwrap();
    let root = scratch.path();
    let cache = root.join("browser-runtime");
    assert!(!cache.exists());
    let mut progress = Vec::new();
    let exe = ensure_at(&cache, &mut |step| progress.push(step))
        .expect("verified package downloaded and extracted");
    assert_eq!(
        progress[..2],
        [Progress::Preparing, Progress::Downloading(0)]
    );
    assert!(progress.ends_with(&[Progress::Verifying, Progress::Extracting]));
    let ticks: Vec<_> = progress
        .iter()
        .filter_map(|step| match step {
            Progress::Downloading(bytes) => Some(*bytes),
            _ => None,
        })
        .collect();
    assert!(ticks.windows(2).all(|pair| pair[0] <= pair[1]));
    assert!(ticks.iter().all(|&bytes| bytes <= SIZE));
    progress.clear();
    assert_eq!(
        exe,
        ensure_at(&cache, &mut |step| progress.push(step)).expect("installed package reused")
    );
    assert_eq!(progress, [Progress::Preparing]);
    let data_a = browser_directory(root, "same/name").join("helium");
    let data_b = browser_directory(root, "same-name").join("helium");
    assert_ne!(data_a, data_b);

    // Прямой путь намеренно работает. Если браузер обойдёт SOCKS для
    // loopback или перейдёт на прямой доступ, он получит метку DIRECT.
    let direct = TcpListener::bind(("127.0.0.1", 0)).unwrap();
    let target = direct.local_addr().unwrap().port();
    thread::spawn(move || {
        for socket in direct.incoming().flatten() {
            let _ = socket.set_read_timeout(Some(Duration::from_secs(3)));
            let mut stream = BufReader::new(socket);
            if headers(&mut stream).is_ok() {
                let _ = stream.get_mut().write_all(
                    b"HTTP/1.1 200 OK\r\nContent-Length: 12\r\nConnection: close\r\n\r\nroute=DIRECT",
                );
            }
        }
    });
    let mut sentinel = TcpStream::connect(("127.0.0.1", target)).unwrap();
    sentinel
        .write_all(b"GET / HTTP/1.1\r\nHost: localhost\r\n\r\n")
        .unwrap();
    let mut direct_response = String::new();
    sentinel.read_to_string(&mut direct_response).unwrap();
    assert!(direct_response.contains("route=DIRECT"));
    let a = sidecar(&root.join("route-a"), "A", target);
    let b = sidecar(&root.join("route-b"), "B", target);
    let port_a = a.socks_port;
    let port_b = b.socks_port;
    assert_ne!(port_a, port_b);
    let pair = || {
        thread::scope(|scope| {
            let a = scope.spawn(|| visit(&exe, &data_a, port_a, target));
            let b = scope.spawn(|| visit(&exe, &data_b, port_b, target));
            (a.join().unwrap(), b.join().unwrap())
        })
    };
    let (first_a, first_b) = pair();
    assert!(
        first_a.contains("route=A cookie=none storage=none"),
        "{first_a}"
    );
    assert!(
        first_b.contains("route=B cookie=none storage=none"),
        "{first_b}"
    );
    let (again_a, again_b) = pair();
    assert!(
        again_a.contains("route=A cookie=profile=A storage=A"),
        "{again_a}"
    );
    assert!(
        again_b.contains("route=B cookie=profile=B storage=B"),
        "{again_b}"
    );
    println!("A and B: separate routes, cookies and localStorage on first launch and restart");

    drop(a);
    let (stopped_a, still_b) = pair();
    assert!(!stopped_a.contains("route="), "{stopped_a}");
    assert!(
        still_b.contains("route=B cookie=profile=B storage=B"),
        "{still_b}"
    );
    println!("A lost its route without falling back; B kept its route and data");
    drop(b);
}
