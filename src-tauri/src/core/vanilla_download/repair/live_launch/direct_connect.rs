//! 只在回环地址接收真实客户端的握手和登录请求，不连接公共服务器。
use super::*;
use crate::core::server_ping::read_varint;
use std::{
    io::Read,
    net::{TcpListener, TcpStream},
};

fn packet(stream: &mut TcpStream) -> io::Result<Vec<u8>> {
    let size = read_varint(stream)?;
    if !(1..=4096).contains(&size) {
        return Err(invalid("握手包长度异常"));
    }
    let mut packet = vec![0; size as usize];
    stream.read_exact(&mut packet)?;
    Ok(packet)
}

fn string(input: &mut &[u8]) -> io::Result<String> {
    let len = read_varint(input)? as usize;
    let (bytes, rest) = input
        .split_at_checked(len)
        .ok_or_else(|| invalid("字符串长度异常"))?;
    *input = rest;
    String::from_utf8(bytes.to_vec()).map_err(|_| invalid("字符串编码异常"))
}

fn login(stream: &mut TcpStream, port: u16) -> io::Result<()> {
    stream.set_read_timeout(Some(Duration::from_secs(8)))?;
    let handshake = packet(stream)?;
    let mut data = handshake.as_slice();
    if read_varint(&mut data)? != 0 {
        return Err(invalid("未收到握手"));
    }
    let protocol = read_varint(&mut data)?;
    let host = string(&mut data)?;
    let mut bytes = [0; 2];
    data.read_exact(&mut bytes)?;
    let state = read_varint(&mut data)?;
    // 部分 Java 版本会反查本机主机名，按实际回环套接字、端口和登录阶段验证。
    if host.is_empty()
        || !stream.peer_addr()?.ip().is_loopback()
        || u16::from_be_bytes(bytes) != port
        || state != 2
    {
        return Err(invalid("直连目标或握手阶段错误"));
    }
    let request = packet(stream)?;
    let mut login = request.as_slice();
    if read_varint(&mut login)? != 0 || string(&mut login)? != "DirectTest" {
        return Err(invalid("未收到测试角色登录请求"));
    }
    eprintln!("收到登录请求，协议 {protocol}，目标 {host}:{port}");
    Ok(())
}

#[test]
#[ignore = "需要本地原版、对应 Java 和图形环境。MCUGL_TEST_PROFILE 指定游戏版本"]
fn live_direct_connect() -> io::Result<()> {
    let id = env::var("MCUGL_TEST_PROFILE").unwrap();
    let tmp = tempfile::tempdir()?;
    let root = tmp.path();
    let (version, java, _) = copy_base(root, &id, Some(&env::var("MCUGL_TEST_JAVA").unwrap()))?;
    prepare(root, &version, &java, root)?;
    let player = offline_profile("DirectTest")?;
    // 模拟已经完成首次无障碍引导的实例，仅写入本次测试的临时目录。
    fs::write(root.join("options.txt"), "onboardAccessibility:false\n")?;
    for mode in ["login", "offline", "timeout"] {
        let listener = TcpListener::bind("127.0.0.1:0")?;
        listener.set_nonblocking(true)?;
        let addr = listener.local_addr()?;
        let listener = (mode != "offline").then_some(listener);
        let prepared = prepare_launch(
            &version,
            LaunchOptions {
                root,
                version_dir: &root.join("versions").join(&id),
                natives_fallback_dir: None,
                java: &java,
                player: &player,
                java_agent: None,
                ram_mb: 2048,
                width: 854,
                height: 480,
                jvm_arguments: "",
                window_title: "",
                server: &addr.to_string(),
                full_screen: false,
                auto_chinese: false,
            },
        )?;
        let log = root.join(format!("{mode}.log"));
        let (mut child, _natives) = prepared.spawn(&log)?;
        eprintln!("{id} {mode} {addr} PID {}", child.id());
        let result = (|| {
            let start = Instant::now();
            while start.elapsed() < Duration::from_secs(100) {
                if let Some(status) = child.try_wait()? {
                    return Err(io::Error::other(format!("游戏提前退出 {status}")));
                }
                if let Some(server) = &listener {
                    match server.accept() {
                        Ok((mut stream, _)) => {
                            stream.set_nonblocking(false)?;
                            login(&mut stream, addr.port())?;
                            if mode == "timeout" {
                                stream.set_read_timeout(Some(Duration::from_secs(55)))?;
                                let wait = Instant::now();
                                match stream.read(&mut [0u8; 1]) {
                                    Ok(0) => {}
                                    Err(e) if e.kind() == io::ErrorKind::ConnectionReset => {}
                                    _ => return Err(invalid("客户端未按照预期断开连接")),
                                }
                                eprintln!("静默连接持续 {:?}", wait.elapsed());
                                if wait.elapsed() < Duration::from_secs(10) {
                                    return Err(invalid("过早断开"));
                                }
                            } else {
                                let json = br#"{"text":"Direct test complete"}"#;
                                stream.write_all(&[(json.len() + 2) as u8, 0, json.len() as u8])?;
                                stream.write_all(json)?;
                            }
                            return Ok(());
                        }
                        Err(e) if e.kind() == io::ErrorKind::WouldBlock => {}
                        Err(e) => return Err(e),
                    }
                } else {
                    let text = String::from_utf8_lossy(&fs::read(&log)?).to_ascii_lowercase();
                    if text.contains(&addr.port().to_string())
                        && (text.contains("connection refused")
                            || text.contains("connectexception")
                            || text.contains("拒绝连接"))
                    {
                        return Ok(());
                    }
                }
                thread::sleep(Duration::from_millis(300));
            }
            Err(invalid("等待客户端直连超时"))
        })();
        thread::sleep(Duration::from_secs(2));
        let exited = child.try_wait()?;
        let _ = child.kill();
        child.wait()?;
        if result.is_err() || exited.is_some() {
            let text = fs::read_to_string(&log).unwrap_or_default();
            for line in text
                .lines()
                .filter(|l| l.contains("onnect") || l.contains("ERROR"))
                .take(10)
            {
                eprintln!("{line}")
            }
            result?;
            return Err(invalid("直连后游戏退出"));
        }
        eprintln!("{id} {mode} 通过");
    }
    Ok(())
}
