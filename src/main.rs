mod node;
mod wire;
use edge_raft_store::*;
use std::{
    env,
    net::{SocketAddr, TcpStream},
    path::PathBuf,
    time::Duration,
};

fn rpc(addr: SocketAddr, cmd: &Command) -> AnyResult<Reply> {
    let mut s = TcpStream::connect_timeout(&addr, Duration::from_millis(250))?;
    s.set_read_timeout(Some(Duration::from_secs(3)))?;
    s.set_write_timeout(Some(Duration::from_secs(1)))?;
    let bytes = serde_json::to_vec(cmd)?;
    if bytes.len() >= 128 * 1024 {
        return Err("command too large".into());
    }
    node::send(&mut s, 1, &bytes)?;
    let b = node::receive(&mut s)?;
    if b[0] != 2 {
        return Err("invalid response".into());
    }
    Ok(serde_json::from_slice(&b[1..])?)
}

fn submit(peers: &[SocketAddr], cmd: Command, leader: &mut usize) -> AnyResult<Reply> {
    if let Ok(addr) = env::var("EDGE_GATEWAY") {
        return rpc(addr.parse()?, &cmd);
    }
    submit_cluster(peers, cmd, leader)
}

fn submit_cluster(peers: &[SocketAddr], cmd: Command, leader: &mut usize) -> AnyResult<Reply> {
    for delay in [100, 200, 400, 800, 0] {
        let mut tried = [false; 3];
        while let Some(index) = tried.iter().position(|&v| !v) {
            if tried[*leader] {
                *leader = index
            }
            tried[*leader] = true;
            if let Ok(r) = rpc(peers[*leader], &cmd) {
                if let Some(n) = r.status.strip_prefix("redirect ") {
                    if let Ok(id @ 1..=3) = n.parse::<usize>() {
                        *leader = id - 1
                    }
                } else {
                    return Ok(r);
                }
            }
        }
        std::thread::sleep(Duration::from_millis(delay));
    }
    Err("no confirmed quorum response; queued edits remain pending".into())
}

fn main() -> AnyResult<()> {
    let root = PathBuf::from(env::var_os("EDGE_DIR").unwrap_or_else(|| ".edge".into()));
    let peers = env::var("EDGE_PEERS")
        .unwrap_or_else(|_| "127.0.0.1:7811,127.0.0.1:7812,127.0.0.1:7813".into())
        .split(',')
        .map(str::parse)
        .collect::<Result<Vec<SocketAddr>, _>>()?;
    if peers.len() != 3 || peers[1..].contains(&peers[0]) || peers[1] == peers[2] {
        return Err("supply three distinct addresses".into());
    }
    let args: Vec<_> = env::args().skip(1).collect();
    let a: Vec<_> = args.iter().map(String::as_str).collect();
    let mut leader = 0;
    match a.as_slice() {
        ["node", id] => return node::run(id.parse()?, &peers, &root),
        ["status"] => {
            for (i, &addr) in peers.iter().enumerate() {
                println!(
                    "{} {}",
                    i + 1,
                    rpc(addr, &Command::Status)
                        .map(|r| r.status)
                        .unwrap_or("offline".into())
                )
            }
            return Ok(());
        }
        ["local", id, key] => {
            let index = match *id {
                "1" => 0,
                "2" => 1,
                "3" => 2,
                _ => return Err("invalid node".into()),
            };
            println!(
                "{}",
                serde_json::to_string(&rpc(peers[index], &Command::Local(key.to_string()))?)?
            );
            return Ok(());
        }
        _ => {}
    }
    std::fs::create_dir_all(&root)?;
    let mut db = Outbox::open(root.join("gateway.db"))?;
    match a.as_slice() {
        [mode @ ("enqueue" | "put"), k, v, "--expect", version] => {
            if k.len() + v.len() > 20000 {
                return Err("key and value exceed 20 KB".into());
            }
            let p = db.put(k, v, version.parse()?)?;
            println!("pending {}", serde_json::to_string(&p)?);
            if *mode == "put" {
                deliver(&mut db, &peers, &mut leader, p)?
            }
        }
        [mode @ ("sync" | "worker")] => loop {
            for p in db.pending()? {
                if let Err(error) = deliver(&mut db, &peers, &mut leader, p) {
                    if *mode == "sync" {
                        return Err(error);
                    }
                    eprintln!("{error}");
                    break;
                }
            }
            if *mode == "sync" {
                break;
            }
            std::thread::sleep(Duration::from_secs(1));
        },
        ["pending"] => {
            for p in db.pending()? {
                println!("pending {}", serde_json::to_string(&p)?)
            }
        }
        ["history"] => {
            for line in db.history()? {
                println!("{line}")
            }
        }
        ["get", key] => {
            let r = submit(&peers, Command::Read(key.to_string()), &mut leader)?;
            db.remember(key, &r.item)?;
            println!("{}", serde_json::to_string(&r)?);
        }
        ["cached", key] => {
            println!("cached {}", serde_json::to_string(&db.cached(key)?)?);
            for p in db.pending()?.into_iter().filter(|p| p.key == *key) {
                println!("pending {}", serde_json::to_string(&p)?)
            }
        }
        _ => return Err(USAGE.into()),
    }
    Ok(())
}

fn deliver(db: &mut Outbox, peers: &[SocketAddr], leader: &mut usize, p: Put) -> AnyResult<()> {
    let r = submit(peers, Command::Write(p.clone()), leader)?;
    db.finish(&p, &r)?;
    println!("{} {}", p.request_id, serde_json::to_string(&r)?);
    Ok(())
}

const USAGE: &str = "usage: node ID | status | enqueue KEY VALUE --expect VERSION | put KEY VALUE --expect VERSION | pending | sync | worker | history | get KEY | cached KEY | local ID KEY";
