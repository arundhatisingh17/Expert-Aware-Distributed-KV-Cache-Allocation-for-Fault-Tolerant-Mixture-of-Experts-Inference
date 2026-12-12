use edge_raft_store::*;
use protobuf::Message as Proto;
use raft::{
    Config, RawNode, StateRole,
    eraftpb::{Entry, HardState, Message},
    storage::MemStorage,
};
use rusqlite::{Connection, params};
use std::{
    collections::HashMap,
    io::{Read, Write},
    net::{SocketAddr, TcpListener, TcpStream},
    sync::mpsc,
    thread,
    time::{Duration, Instant},
};

type Node = RawNode<MemStorage>;
type Waiters = HashMap<Vec<u8>, (Instant, TcpStream)>;
const TICK: Duration = Duration::from_millis(60);

// Each TCP connection carries one length-prefixed frame. The first byte distinguishes Raft from CLI.
pub fn send(s: &mut TcpStream, kind: u8, data: &[u8]) -> std::io::Result<()> {
    s.write_all(&((data.len() + 1) as u32).to_be_bytes())?;
    s.write_all(&[kind])?;
    s.write_all(data)
}
pub fn receive(s: &mut TcpStream) -> AnyResult<Vec<u8>> {
    let mut len = [0; 4];
    s.read_exact(&mut len)?;
    let n = u32::from_be_bytes(len) as usize;
    if !(2..=8_388_608).contains(&n) {
        return Err("invalid frame length".into());
    }
    let mut buf = vec![0; n];
    s.read_exact(&mut buf)?;
    Ok(buf)
}
fn answer(mut s: TcpStream, r: Reply) {
    let _ = send(&mut s, 2, &serde_json::to_vec(&r).unwrap());
}

fn restore(db: &Connection, id: u64) -> AnyResult<Node> {
    db.execute_batch(
        "PRAGMA journal_mode=WAL;
    CREATE TABLE IF NOT EXISTS meta(id INTEGER PRIMARY KEY,state BLOB);
    CREATE TABLE IF NOT EXISTS log(idx INTEGER PRIMARY KEY,entry BLOB);",
    )?;
    db.execute(
        "INSERT INTO meta SELECT ?,X'' WHERE NOT EXISTS(SELECT 1 FROM meta)",
        [id as i64],
    )?;
    let bytes: Vec<u8> = db.query_row("SELECT state FROM meta WHERE id=?", [id as i64], |r| {
        r.get(0)
    })?;
    let store = MemStorage::new_with_conf_state((vec![1, 2, 3], vec![]));
    let mut q = db.prepare("SELECT entry FROM log ORDER BY idx")?;
    for row in q.query_map([], |r| r.get::<_, Vec<u8>>(0))? {
        store.wl().append(&[Entry::parse_from_bytes(&row?)?])?;
    }
    store
        .wl()
        .set_hardstate(HardState::parse_from_bytes(&bytes)?);
    let cfg = Config {
        id,
        heartbeat_tick: 2,
        election_tick: 10,
        check_quorum: true,
        pre_vote: true,
        max_size_per_msg: 512 * 1024,
        ..Default::default()
    };
    Ok(RawNode::new(
        &cfg,
        store,
        &slog::Logger::root(slog::Discard, slog::o!()),
    )?)
}

fn apply(entries: Vec<Entry>, machine: &mut Machine, waiting: &mut Waiters) -> AnyResult<()> {
    for entry in entries {
        if entry.data.is_empty() {
            continue;
        }
        let reply = machine.apply(serde_json::from_slice(&entry.data)?);
        if let Some((_, s)) = waiting.remove(&entry.context[..]) {
            answer(s, reply)
        }
    }
    Ok(())
}

// Follow raft-rs's single_mem_node Ready/LightReady loop, adding a SQLite durability barrier.
fn drain(
    node: &mut Node,
    db: &mut Connection,
    machine: &mut Machine,
    waiting: &mut Waiters,
    peers: &[mpsc::SyncSender<Message>],
) -> AnyResult<()> {
    let store = node.raft.raft_log.store.clone();
    while node.has_ready() {
        let mut rd = node.ready();
        if !rd.snapshot().is_empty() {
            return Err("snapshot unsupported".into());
        }
        let tx = db.transaction()?;
        if let Some(first) = rd.entries().first() {
            tx.execute("DELETE FROM log WHERE idx>=?", [first.index as i64])?;
            for e in rd.entries() {
                tx.execute(
                    "INSERT INTO log VALUES(?,?)",
                    params![e.index as i64, e.write_to_bytes()?],
                )?;
            }
        }
        if let Some(h) = rd.hs() {
            tx.execute("UPDATE meta SET state=?", [h.write_to_bytes()?])?;
        }
        tx.commit()?;
        if !rd.entries().is_empty() {
            store.wl().append(rd.entries())?;
        }
        if let Some(h) = rd.hs() {
            store.wl().set_hardstate(h.clone())
        }
        let mut messages = rd.take_messages();
        messages.extend(rd.take_persisted_messages());
        apply(rd.take_committed_entries(), machine, waiting)?;
        let mut light = node.advance(rd);
        if let Some(index) = light.commit_index() {
            let mut st = store.wl();
            let h = st.mut_hard_state();
            h.set_commit(index);
            db.execute("UPDATE meta SET state=?", [h.write_to_bytes()?])?;
        }
        messages.extend(light.take_messages());
        for m in messages {
            let target = m.to;
            if peers[target as usize - 1].try_send(m).is_err() {
                node.report_unreachable(target)
            }
        }
        apply(light.take_committed_entries(), machine, waiting)?;
        node.advance_apply();
    }
    Ok(())
}

enum Event {
    Incoming(TcpStream, Vec<u8>),
    Failed(u64),
}
pub fn run(id: u64, addrs: &[SocketAddr], root: &std::path::Path) -> AnyResult<()> {
    if !(1..=3).contains(&id) {
        return Err("node ID must be 1..3".into());
    }
    let listener = TcpListener::bind(addrs[id as usize - 1])?;
    let dir = root.join(format!("node-{id}"));
    std::fs::create_dir_all(&dir)?;
    let lock = std::fs::File::create(dir.join("lock"))?;
    lock.try_lock()?;
    let mut db = Connection::open(dir.join("raft.db"))?;
    let mut node = restore(&db, id)?;
    let mut machine = Machine::default();
    let mut waiting = Waiters::new();
    let (events, rx) = mpsc::channel();
    let mut peers = vec![];
    for &addr in addrs {
        let (tx, out) = mpsc::sync_channel::<Message>(64);
        peers.push(tx);
        let events = events.clone();
        thread::spawn(move || {
            for m in out {
                let (kind, data) = crate::wire::encode(&m);
                let timeout = Duration::from_millis(180);
                if TcpStream::connect_timeout(&addr, timeout)
                    .and_then(|mut s| {
                        s.set_write_timeout(Some(timeout))?;
                        send(&mut s, kind, &data)
                    })
                    .is_err()
                {
                    let _ = events.send(Event::Failed(m.to));
                }
            }
        });
    }
    thread::spawn(move || {
        for mut s in listener.incoming().flatten() {
            let tx = events.clone();
            thread::spawn(move || {
                let _ = s.set_read_timeout(Some(Duration::from_secs(2)));
                let _ = s.set_write_timeout(Some(TICK));
                if let Ok(data) = receive(&mut s) {
                    let _ = tx.send(Event::Incoming(s, data));
                }
            });
        }
    });
    if let Ok(bind) = std::env::var("EDGE_LISTEN") {
        let clients = TcpListener::bind(bind)?;
        let cluster = addrs.to_vec();
        thread::spawn(move || {
            for mut s in clients.incoming().flatten() {
                let peers = cluster.clone();
                thread::spawn(move || {
                    let _ = s.set_read_timeout(Some(Duration::from_secs(3)));
                    let _ = s.set_write_timeout(Some(Duration::from_secs(2)));
                    if let Ok(frame) = receive(&mut s)
                        && frame[0] == 1
                        && frame.len() <= 128 * 1024
                        && let Ok(cmd @ (Command::Read(_) | Command::Write(_))) =
                            serde_json::from_slice(&frame[1..])
                        && let Ok(reply) = crate::submit_cluster(&peers, cmd, &mut 0)
                    {
                        answer(s, reply)
                    }
                });
            }
        });
    }
    let mut next = Instant::now() + TICK;
    loop {
        drain(&mut node, &mut db, &mut machine, &mut waiting, &peers)?;
        if Instant::now() >= next {
            node.tick();
            next = Instant::now() + TICK;
            waiting.retain(|_, (at, _)| at.elapsed() < Duration::from_secs(2));
            continue;
        }
        match rx.recv_timeout(next.saturating_duration_since(Instant::now())) {
            Ok(Event::Failed(peer)) => node.report_unreachable(peer),
            Ok(Event::Incoming(s, b)) if b[0] == 1 => {
                let Ok(cmd) = serde_json::from_slice::<Command>(&b[1..]) else {
                    continue;
                };
                match cmd {
                    Command::Status => answer(
                        s,
                        Reply {
                            status: format!(
                                "{:?} leader={} term={} vote={} committed={}",
                                node.raft.state,
                                node.raft.leader_id,
                                node.raft.term,
                                node.raft.vote,
                                node.raft.raft_log.committed
                            ),
                            item: Item::default(),
                        },
                    ),
                    Command::Local(k) => answer(
                        s,
                        Reply {
                            status: "stale".into(),
                            item: machine.get(&k),
                        },
                    ),
                    _ if node.raft.state != StateRole::Leader => answer(
                        s,
                        Reply {
                            status: format!("redirect {}", node.raft.leader_id),
                            item: Item::default(),
                        },
                    ),
                    _ if b.len() <= 128 * 1024 => {
                        // A fresh correlation token prevents old log entries answering unrelated clients.
                        let token: Vec<u8> =
                            db.query_row("SELECT randomblob(16)", [], |r| r.get(0))?;
                        if node.propose(token.clone(), b[1..].to_vec()).is_ok() {
                            waiting.insert(token, (Instant::now(), s));
                        }
                    }
                    _ => {}
                }
            }
            Ok(Event::Incoming(_, b)) if matches!(b[0], 0 | 3 | 4) => {
                if let Some(m) = crate::wire::decode(&b)
                    && m.to == id
                    && (1..=3).contains(&m.from)
                {
                    let _ = node.step(m);
                }
            }
            _ => {}
        }
    }
}
