"""Run from the crate root after cargo build. Only children created here are killed."""
import json, os, socket, sqlite3, struct, subprocess, sys, tempfile, time
from pathlib import Path

binary = "target/debug/edge-raft-store"
tmp = tempfile.TemporaryDirectory()
root = Path(tmp.name)
ports = [socket.socket() for _ in range(3)]
for s in ports:
    s.bind(("127.0.0.1", 0))
addresses = [s.getsockname() for s in ports]
for s in ports:
    s.close()
os.environ["EDGE_PEERS"] = ",".join("%s:%s" % a for a in addresses)
nodes = {}

def cli(*args, gateway="edge", ok=True):
    p = subprocess.run([binary, *args], env=dict(os.environ, EDGE_DIR=str(root/gateway)),
                       capture_output=True, text=True, timeout=20)
    assert (p.returncode == 0) == ok, (args,p.stdout,p.stderr)
    return p.stdout

def start(i):
    nodes[i] = subprocess.Popen([binary,"node",str(i)],env=dict(os.environ, EDGE_DIR=str(root)))

def stop(i):
    p = nodes.pop(i)
    p.kill()
    p.wait()

def leader():
    for _ in range(100):
        status = cli("status")
        leaders = [int(line[0]) for line in status.splitlines() if "Leader" in line]
        if len(leaders)==1:
            print(status.strip(),flush=True)
            return leaders[0]
        time.sleep(.08)
    raise RuntimeError(status)

try:
    for i in (1,2,3):
        start(i)
    old = leader()
    assert "committed" in cli("put","milk","fresh","--expect","0")
    stop(old)
    new = leader()
    assert old != new
    print(cli("enqueue","milk","edge","--expect","1").strip())
    assert "edge" in cli("pending")
    assert "fresh" in cli("cached","milk")
    assert "committed" in cli("put","milk","cloud","--expect","1",gateway="cloud")
    print(cli("sync").strip())
    assert "conflict" in cli("history")
    assert not cli("pending")
    # Send a real proposal, then close without reading the response.
    edit = json.loads(cli("enqueue","tea","hot","--expect","0").split(" ",1)[1])
    data = b'\x01'+json.dumps({"Write":edit}).encode()
    with socket.create_connection(addresses[new-1]) as sock:
        sock.sendall(struct.pack(">I",len(data))+data)
    for _ in range(20):
        if "hot" in cli("get","tea"):
            break
    else:
        raise AssertionError("lost-response write never applied")
    retry = cli("sync").strip()
    assert retry.startswith(edit["request_id"]) and "committed" in retry
    print("retry",retry)
    assert '"version":1' in cli("get","tea")
    other = next(i for i in nodes if i!=new)
    stop(other)
    cli("put","eggs","six","--expect","0",ok=False)
    assert "eggs" in cli("pending")
    cli("get","tea",ok=False)
    assert "hot" in cli("local",str(new),"tea")
    stop(new)
    for i in (1,2,3):
        start(i)
    leader()
    assert "cloud" in cli("get","milk")
    with subprocess.Popen([binary,"worker"],env=dict(os.environ, EDGE_DIR=str(root/"edge"))) as worker:
        try:
            for _ in range(50):
                if not cli("pending"):
                    break
                time.sleep(.1)
            assert not cli("pending") and "six" in cli("history")
        finally:
            worker.kill()
    assert '"version":1' in cli("get","eggs")
    for _ in range(40):
        if "six" in cli("local",str(old),"eggs"):
            break
        time.sleep(.1)
    else:
        raise AssertionError("replica did not catch up")
    print("PASS failover, conflict, lost reply, quorum loss, restart and catch-up",flush=True)
    if "--bench" in sys.argv:
        for n in (10,100,1000):
            with sqlite3.connect(root/"edge/gateway.db") as db:
                db.executemany("INSERT INTO pending VALUES(?,?,?,0)",[(f"{n}-{i}",f"k{n}-{i}","v") for i in range(n)])
            t=time.monotonic()
            result=cli("sync")
            elapsed=time.monotonic()-t
            assert result.count("committed")==n and not cli("pending")
            print(n,round(elapsed,3),flush=True)
finally:
    for i in list(nodes):
        stop(i)
    tmp.cleanup()
