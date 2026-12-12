fn main() {
    println!("cargo:rerun-if-changed=proto");
    prost_build::compile_protos(&["proto/node.proto", "proto/leader.proto"], &["proto"]).unwrap();
}
