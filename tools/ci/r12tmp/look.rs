#![allow(dead_code)]
mod citymodels { pub struct Building { pub polys: Vec<Vec<Vec<[f64; 3]>>> } }
mod swiss { include!("swiss_cut.rs"); }
fn main() {
    // St. Peter / Grossmuenster square E, 47.366667..47.375 by 8.5375..8.55
    let sq = swiss::square95(47.366666667, 8.5375, 1.0/120.0, 1.0/80.0);
    println!("square {sq:?}");
    let t = std::time::Instant::now();
    let b = swiss::read(std::io::BufReader::with_capacity(1<<18, std::io::stdin()), sq).unwrap();
    let mut v: Vec<(f64, usize, f64, f64, f64, String)> = b.iter().map(|(id, b)| {
        let (mut lo, mut hi, mut n) = (f64::MAX, f64::MIN, 0);
        for p in b.polys.iter().flatten().flatten() { lo = lo.min(p[2]); hi = hi.max(p[2]); n += 1; }
        let p = b.polys[0][0][0];
        (hi - lo, b.polys.len(), p[0], p[1], lo, format!("{id} {n}"))
    }).collect();
    v.sort_by(|a, b| b.0.total_cmp(&a.0));
    println!("read {} near buildings in {:?}, faces {}", v.len(), t.elapsed(), v.iter().map(|x| x.1).sum::<usize>());
    for x in v.iter().take(12) { println!("{x:?}"); }
    println!("median {:?}  lowest {:?}", v[v.len()/2], v.last());
}
