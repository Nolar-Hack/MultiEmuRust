//! Une équipe de fils d'exécution qui dessine pendant que le jeu continue.
//!
//! Chaque ordre se découpe en parts (en général des lignes de l'écran), plus nombreuses que les
//! membres : celui qui a fini prend la part la plus en retard. Les processeurs rapides n'attendent
//! donc pas les lents. Une part se fait toujours dans l'ordre, et deux ordres qui touchent au même
//! endroit se séparent par une attente générale.

use std::sync::atomic::{AtomicBool, AtomicU64, AtomicUsize, Ordering::*};
use std::sync::{Arc, Condvar, Mutex};
use std::thread::JoinHandle;

/// Reçoit le rang de la part, le nombre de parts, et l'ordre.
pub type Work<T> = Arc<dyn Fn(usize, usize, &T) + Send + Sync>;

struct Batch<T> {
    orders: Vec<T>,
    /// Attend que tous aient fini ce qui précède.
    after_all: bool,
}

struct Shared<T> {
    /// Les lots en cours, et le numéro du premier.
    batches: Mutex<(std::collections::VecDeque<Arc<Batch<T>>>, u64)>,
    bell: Condvar,
    sent: AtomicU64,
    /// Change dès qu'il peut y avoir du nouveau à prendre.
    news: AtomicU64,
    /// Par part : combien de lots sont faits, et si quelqu'un s'en occupe.
    done: Vec<AtomicU64>,
    taken: Vec<AtomicBool>,
    asleep: AtomicUsize,
    quit: AtomicBool,
}

impl<T> Shared<T> {
    fn all_done(&self, n: u64) -> bool { self.done.iter().all(|d| d.load(Acquire) >= n) }
    /// Guette un instant avant de s'endormir : la suite arrive le plus souvent tout de suite.
    fn until(&self, ok: impl Fn() -> bool) {
        for _ in 0..200 {
            if ok() { return }
            std::hint::spin_loop();
        }
        let mut g = self.batches.lock().unwrap();
        self.asleep.fetch_add(1, SeqCst);
        // Sans cette barrière, un processeur ARM peut regarder `ok` avant que l'autre nous sache endormi.
        std::sync::atomic::fence(SeqCst);
        while !ok() { g = self.bell.wait(g).unwrap() }
        self.asleep.fetch_sub(1, SeqCst);
    }
    /// Prend la part la plus en retard parmi celles qu'on peut faire.
    fn pick(&self) -> Option<(usize, u64, Arc<Batch<T>>)> {
        let g = self.batches.lock().unwrap();
        let sent = self.sent.load(Acquire);
        let free = self.done.iter().enumerate().filter(|(p, _)| !self.taken[*p].load(Acquire)).map(|(p, d)| (d.load(Acquire), p)).filter(|(i, _)| *i < sent);
        let (i, p) = free.min()?;
        let b = &g.0[(i - g.1) as usize];
        // La plus en retard doit attendre : les autres aussi.
        if b.after_all && !self.all_done(i) { return None }
        self.taken[p].store(true, Release);
        Some((p, i, b.clone()))
    }
    fn ring(&self) {
        self.news.fetch_add(1, SeqCst);
        std::sync::atomic::fence(SeqCst);
        if self.asleep.load(SeqCst) > 0 {
            drop(self.batches.lock().unwrap());
            self.bell.notify_all();
        }
    }
}

pub struct Crew<T: Send + Sync + 'static> {
    shared: Arc<Shared<T>>,
    work: Work<T>,
    members: Vec<JoinHandle<()>>,
    next: Vec<T>,
    after_all: bool,
}

const LOT: usize = 64;

impl<T: Send + Sync + 'static> Crew<T> {
    /// Sans membre, tout se fait sur place.
    pub fn new(n: usize, work: Work<T>) -> Self {
        let parts = if n > 1 { n * 2 } else { n };
        let shared = Arc::new(Shared {
            batches: Mutex::default(), bell: Condvar::new(), sent: AtomicU64::new(0), news: AtomicU64::new(0),
            done: (0..parts).map(|_| AtomicU64::new(0)).collect(), taken: (0..parts).map(|_| AtomicBool::new(false)).collect(),
            asleep: AtomicUsize::new(0), quit: AtomicBool::new(false),
        });
        let members = (0..n).map(|k| {
            let (s, work) = (shared.clone(), work.clone());
            std::thread::Builder::new().name(format!("dessin {k}")).spawn(move || {
                loop {
                    let seen = s.news.load(SeqCst);
                    let Some((p, i, b)) = s.pick() else {
                        if s.quit.load(SeqCst) && s.all_done(s.sent.load(SeqCst)) { return }
                        s.until(|| s.news.load(SeqCst) != seen);
                        continue;
                    };
                    // Un ordre impossible ne doit pas bloquer toute la console.
                    let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| b.orders.iter().for_each(|o| work(p, parts, o))));
                    s.done[p].store(i + 1, SeqCst);
                    s.taken[p].store(false, SeqCst);
                    s.ring();
                }
            }).expect("fil de dessin")
        }).collect();
        Self { shared, work, members, next: vec![], after_all: false }
    }

    /// `apart` : l'ordre dépend de ce que d'autres membres sont peut-être en train de faire.
    pub fn push(&mut self, order: T, apart: bool) {
        if self.members.is_empty() { return (self.work)(0, 1, &order) }
        if apart {
            self.send();
            self.after_all = true;
        }
        self.next.push(order);
        if self.next.len() >= LOT { self.send() }
    }

    /// Lance ce qui est prêt, sans attendre.
    pub fn send(&mut self) {
        if self.next.is_empty() { return }
        let orders = std::mem::replace(&mut self.next, Vec::with_capacity(LOT));
        let b = Arc::new(Batch { orders, after_all: std::mem::take(&mut self.after_all) });
        let s = &self.shared;
        {
            let mut g = s.batches.lock().unwrap();
            let least = s.done.iter().map(|d| d.load(Acquire)).min().unwrap_or(0);
            while g.1 < least && g.0.pop_front().is_some() { g.1 += 1 }
            g.0.push_back(b);
            s.sent.fetch_add(1, SeqCst);
        }
        s.ring();
    }

    /// Lance ce qui est prêt si cela en vaut la peine : un petit lot de plus ne presse que si l'équipe n'a rien à faire.
    pub fn nudge(&mut self) { if self.next.len() >= LOT / 2 || self.shared.all_done(self.shared.sent.load(Acquire)) { self.send() } }

    /// Attend que tout soit fait.
    pub fn wait(&mut self) { let n = self.mark(); self.wait_for(n) }

    /// Repère : tout ce qui est demandé jusqu'ici.
    pub fn mark(&self) -> u64 { self.shared.sent.load(Acquire) + !self.next.is_empty() as u64 }
    pub fn done(&self, mark: u64) -> bool { self.shared.all_done(mark) }
    /// Attend que tout soit fait jusqu'à ce repère.
    pub fn wait_for(&mut self, mark: u64) {
        if self.shared.sent.load(Acquire) < mark { self.send() }
        self.shared.until(|| self.shared.all_done(mark));
    }
}

impl<T: Send + Sync + 'static> Drop for Crew<T> {
    fn drop(&mut self) {
        self.shared.quit.store(true, SeqCst);
        self.shared.news.fetch_add(1, SeqCst);
        drop(self.shared.batches.lock());
        self.shared.bell.notify_all();
        self.members.drain(..).for_each(|m| { let _ = m.join(); });
    }
}

/// Combien de membres : laisse un processeur au jeu et un au reste de l'application.
pub fn hands(most: usize) -> usize {
    let free = std::thread::available_parallelism().map_or(1, |n| n.get());
    // Un appareil au repos endort des processeurs, et ne compte pas ceux-là ; ils reviennent dès qu'il y a du travail.
    let all = std::fs::read_to_string("/sys/devices/system/cpu/possible").ok().and_then(|t| t.trim().rsplit('-').next()?.parse::<usize>().ok()).map_or(0, |n| n + 1);
    free.max(if cfg!(target_os = "android") { all } else { 0 }).saturating_sub(2).clamp(1, most)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn orders_apart_see_all_that_came_before() {
        for n in [0, 1, 3] {
            let cells: Arc<Vec<AtomicU64>> = Arc::new((0..64).map(|_| AtomicU64::new(0)).collect());
            let c = cells.clone();
            // Chacun recopie dans ses cases la case voisine, tenue par un autre.
            let mut crew = Crew::new(n, Arc::new(move |k, n, add: &u64| {
                for i in (0..32).filter(|i| i % n == k) {
                    if *add % 2 == 0 { c[i].store(c[32 + (i + 1) % 32].load(Relaxed) + 1, Relaxed) } else { c[32 + i].store(c[(i + 1) % 32].load(Relaxed) + 1, Relaxed) }
                }
            }));
            for i in 0..2000 { crew.push(i, true) }
            let m = crew.mark();
            crew.wait_for(m);
            assert!(crew.done(m));
            assert!((0..32).all(|i| cells[32 + i].load(Relaxed) == 2000), "{n}");
        }
    }
}
