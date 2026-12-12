use edge_raft_store::{AnyResult, Outbox};
fn main() -> AnyResult<()> {
    let mut outbox = Outbox::open("gateway.db")?;

    let edit = outbox.put("milk", "done", 3)?;
    println!("Request ID: {}", edit.request_id);

    let pending = outbox.pending()?;
    println!("{pending:?}");
    Ok(())
}
