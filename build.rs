use std::collections::hash_map::DefaultHasher;
use std::hash::{Hash, Hasher};

fn main() {
    let dockerfile = include_str!("Dockerfile");

    let mut hasher = DefaultHasher::new();
    dockerfile.hash(&mut hasher);
    let hash = format!("{:016x}", hasher.finish());
    let short_hash = &hash[..12];

    println!("cargo:rustc-env=DOCKERFILE_HASH={short_hash}");
    println!("cargo:rerun-if-changed=Dockerfile");
}
