#[test]
fn counts() {
    let mut n = std::collections::BTreeMap::new();
    for f in std::fs::read_dir("/tmp/rxm").unwrap() {
        for l in std::fs::read_to_string(f.unwrap().path()).unwrap().lines() {
            *n.entry(l.to_string()).or_insert(0) += 1;
        }
    }
    for (l, k) in &n {
        println!("RXM {k}x {}", l.chars().take(400).collect::<String>());
    }
    panic!("{} lines", n.len());
}
