//! Le coprocesseur et la puce de dessin travaillent sur leur propre fil d'exécution.
//!
//! Ils partent pour une tranche de longueur fixe pendant que le processeur principal continue, et
//! reviennent au rendez-vous : le résultat ne dépend donc pas de la vitesse de l'appareil.

use crate::ram::Ram;
use crate::rdp::Rdp;
use crate::rsp::Rsp;
use std::sync::atomic::{AtomicU32, Ordering::*};
use std::sync::{Arc, Condvar, Mutex};

pub struct Duo { pub rsp: Rsp, pub rdp: Rdp }

const IDLE: u32 = 0;
const GO: u32 = 1;
const DONE: u32 = 2;
const QUIT: u32 = 3;

struct Shared { state: AtomicU32, desk: Mutex<Option<Box<Duo>>>, bell: Condvar }

impl Shared {
    /// Guette un instant avant de s'endormir.
    fn until(&self, ok: impl Fn(u32) -> bool, spins: u32) {
        for _ in 0..spins {
            if ok(self.state.load(Acquire)) { return }
            std::hint::spin_loop();
        }
        let mut g = self.desk.lock().unwrap();
        while !ok(self.state.load(Acquire)) { g = self.bell.wait(g).unwrap() }
    }
    fn say(&self, state: u32, duo: Option<Box<Duo>>) {
        let mut g = self.desk.lock().unwrap();
        if duo.is_some() { *g = duo }
        self.state.store(state, Release);
        drop(g);
        self.bell.notify_all();
    }
}

/// Le duo, chez nous ou au travail.
pub struct Desk { home: Option<Box<Duo>>, shared: Arc<Shared>, thread: Option<std::thread::JoinHandle<()>> }

impl Desk {
    pub fn new(duo: Duo, ram: Arc<Ram>, slice: u32) -> Self {
        let shared = Arc::new(Shared { state: AtomicU32::new(IDLE), desk: Mutex::new(None), bell: Condvar::new() });
        let s = shared.clone();
        let thread = std::thread::Builder::new().name("calcul 3D".into()).spawn(move || loop {
            s.until(|v| v == GO || v == QUIT, 3000);
            if s.state.load(Acquire) == QUIT { return }
            let Some(mut d) = s.desk.lock().unwrap().take() else { return };
            // Un programme impossible ne doit pas bloquer toute la console.
            let _ = std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| { let Duo { rsp, rdp } = &mut *d; rsp.run(slice, &ram, rdp) }));
            s.say(DONE, Some(d));
        }).ok();
        Self { home: Some(Box::new(duo)), shared, thread }
    }
    /// Le fait revenir s'il est parti.
    #[inline]
    pub fn get(&mut self) -> &mut Duo {
        if self.home.is_none() { self.fetch() }
        self.home.as_mut().unwrap()
    }
    #[cold]
    fn fetch(&mut self) {
        self.shared.until(|v| v == DONE, 3000);
        self.home = self.shared.desk.lock().unwrap().take();
        self.shared.state.store(IDLE, Release);
    }
    pub fn go(&mut self) {
        self.get();
        let d = self.home.take();
        self.shared.say(GO, d);
    }
}
impl Drop for Desk {
    fn drop(&mut self) {
        self.get();
        self.shared.say(QUIT, None);
        if let Some(t) = self.thread.take() { let _ = t.join(); }
    }
}
