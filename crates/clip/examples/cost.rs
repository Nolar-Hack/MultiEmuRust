//! Ce que coûte l'enregistrement sur l'appareil : `cost largeur hauteur secondes [forme d'un point, en millièmes]`.

fn main() {
    let a: Vec<usize> = std::env::args().skip(1).map(|v| v.parse().unwrap()).collect();
    let (w, h, long) = (a[0], a[1], a[2]);
    let shape = a.get(3).map_or(1.0, |v| *v as f64 / 1000.0);
    let mut r = clip::Recorder::new(60.0);
    let mut px = vec![[0u8, 0, 0, 255]; w * h];
    let start = std::time::Instant::now();
    for n in 0..long * 60 {
        // Un décor qui défile.
        for (y, l) in px.chunks_exact_mut(w).enumerate() { for (x, p) in l.iter_mut().enumerate() { *p = [((x + n) / 3) as u8, (y / 2) as u8, ((x + n) ^ y) as u8, 255] } }
        r.push((w, h), shape, &px, &[[0.0; 2]; 800], 48000.0);
        std::thread::sleep(std::time::Duration::from_secs_f64((n + 1) as f64 / 60.0).saturating_sub(start.elapsed()));
    }
    for t in std::fs::read_dir("/proc/self/task").into_iter().flatten().flatten() {
        let read = |f: &str| std::fs::read_to_string(t.path().join(f)).unwrap_or_default();
        let stat = read("stat");
        let v: Vec<u64> = stat.rsplit(')').next().unwrap().split_whitespace().filter_map(|x| x.parse().ok()).collect();
        println!("{:16} {} utilisateur, {} système", read("comm").trim(), v.get(10).unwrap_or(&0), v.get(11).unwrap_or(&0));
    }
    let out = std::env::temp_dir().join("cout.mp4");
    println!("{:?}", r.save(&out).recv().unwrap().map(|p| std::fs::metadata(p).unwrap().len()));
}
