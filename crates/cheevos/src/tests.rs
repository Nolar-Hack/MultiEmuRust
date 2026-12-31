use super::*;
use emu_core::{Frame, Input, Settings, SystemInfo};

static INFO: SystemInfo = SystemInfo { id: "snes", name: "", extensions: &[], fps: 60.0, audio_rate: 1.0, buttons: &[], settings: &[], firmware: &[] };
struct Fake(Vec<u8>);
impl Core for Fake {
    fn info(&self) -> &'static SystemInfo { &INFO }
    fn run_frame(&mut self, _: &Input, _: &mut Frame) {}
    fn reset(&mut self) {}
    fn configure(&mut self, _: &Settings) {}
    fn memory(&self, r: Region) -> &[u8] { if r == Region::Ram { &self.0 } else { &[] } }
    fn save_state(&mut self) -> Vec<u8> { vec![] }
    fn load_state(&mut self, _: &[u8]) -> Result<(), String> { Ok(()) }
}

const HASH: &str = "0123456789abcdef0123456789abcdef";
const SET: &str = r#"{"Success":true,"GameId":1234,"Title":"Jeu","ConsoleId":3,"ImageIconUrl":"https://x/Images/1.png","RichPresenceGameId":1234,"RichPresencePatch":"","Sets":[{"Type":"core","AchievementSetId":1,"GameId":1234,"Title":"Jeu","ImageIconUrl":"https://x/Images/1.png",
"Achievements":[
{"ID":5501,"Title":"Premier pas","Description":"Avancer","Flags":3,"Points":5,"MemAddr":"0xh0001=3","Author":"a","BadgeName":"00001","Created":1367266583,"Modified":1376929305,"Type":"missable","Rarity":50.5},
{"ID":5502,"Title":"Dix pas","Description":"Avancer dix fois","Flags":3,"Points":10,"MemAddr":"M:0xh0002>=10","Author":"a","BadgeName":"00002","Created":1367266583,"Modified":1376929305,"Type":"win_condition"},
{"ID":5503,"Title":"Fait","Description":"Avant","Flags":3,"Points":1,"MemAddr":"0xh0003=1","Author":"a","BadgeName":"00003","Created":1367266583,"Modified":1376929305}
],"Leaderboards":[]}]}"#;

/// Un faux site, qui note ce qu'on lui demande.
fn site(asked: Arc<Mutex<Vec<String>>>) -> Net {
    Arc::new(move |url, post| {
        let p = post.unwrap_or("").to_string();
        asked.lock().unwrap().push(format!("{url} {p}"));
        let has = |t: &str| p.split('&').any(|x| x == t);
        Ok(if has("r=login2") && has("p=bon") || has("r=login2") && has("t=jeton") {
            (200, br#"{"Success":true,"User":"Ana","Token":"jeton","Score":10,"SoftcoreScore":20,"Messages":0}"#.to_vec())
        } else if has("r=login2") {
            (401, br#"{"Success":false,"Error":"Invalid user/password combination. Please try again","Status":401,"Code":"invalid_credentials"}"#.to_vec())
        } else if has("r=achievementsets") && p.contains(HASH) {
            (200, SET.into())
        } else if has("r=achievementsets") {
            (404, br#"{"Success":false,"Error":"Unknown game","Code":"not_found","Status":404}"#.to_vec())
        } else if has("r=startsession") {
            (200, br#"{"Success":true,"HardcoreUnlocks":[],"Unlocks":[{"ID":5503,"When":1234567890}],"ServerNow":1700000000}"#.to_vec())
        } else if has("r=awardachievement") {
            (200, br#"{"Success":true,"Score":10,"SoftcoreScore":25,"AchievementID":5501,"AchievementsRemaining":1}"#.to_vec())
        } else { (200, br#"{"Success":true}"#.to_vec()) })
    })
}
fn wait(c: &Client, core: &dyn Core) -> Vec<Event> {
    let mut out = vec![];
    for _ in 0..300 {
        out.extend(c.poll(Some(core)));
        if !c.busy() { break }
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    out
}

#[test]
fn signs_in_follows_a_game_and_tells_the_site() {
    let asked = Arc::new(Mutex::new(vec![]));
    let (c, mut core) = (Client::new(site(asked.clone()), None), Fake(vec![0; 0x2_0000]));
    c.sign_in("Ana", "mauvais");
    assert!(matches!(&wait(&c, &core)[..], [Event::Signed(Err((true, e)))] if !e.is_empty()));
    c.sign_in("Ana", "bon");
    assert_eq!(wait(&c, &core), [Event::Signed(Ok(()))]);
    assert_eq!(c.user().map(|u| (u.1, u.2)), Some(("Ana".into(), "jeton".into())));
    c.load("ffffffffffffffffffffffffffffffff");
    assert_eq!(wait(&c, &core), [Event::Loaded(Err(Refused::Unknown))]);
    c.load(HASH);
    assert_eq!(wait(&c, &core), [Event::Loaded(Ok(()))]);
    assert_eq!(c.game().unwrap().0, "Jeu");
    let list = c.awards();
    let one = |id| list.iter().find(|a| a.id == id).unwrap();
    assert_eq!((list.len(), one(5501).kind, one(5502).kind, one(5503).won, one(5501).won), (3, Kind::Missable, Kind::Ending, true, false));

    (0..5).for_each(|_| c.frame(&core));
    core.0[2] = 4;
    c.frame(&core);
    let a = c.awards();
    let a = a.iter().find(|a| a.id == 5502).unwrap();
    assert_eq!((a.progress.as_str(), (a.done * 10.0).round()), ("4/10", 4.0));
    // Un saut dans la partie ne donne rien : il faut que cela arrive en jouant.
    core.0[1] = 3;
    c.reset();
    c.frame(&core);
    assert!(!wait(&c, &core).iter().any(|e| matches!(e, Event::Won { .. })));
    core.0[1] = 0;
    c.frame(&core);
    core.0[1] = 3;
    c.frame(&core);
    assert!(wait(&c, &core).contains(&Event::Won { id: 5501, title: "Premier pas".into(), points: 5 }));
    let asked = asked.lock().unwrap();
    let sent: Vec<_> = asked.iter().filter(|t| t.contains("r=awardachievement")).collect();
    // Jamais en mode « hardcore ».
    assert!(sent.len() == 1 && sent[0].contains("a=5501") && sent[0].contains("h=0"), "{sent:?}");
}

#[test]
fn a_dead_network_is_told() {
    let c = Client::new(Arc::new(|_, _| Err("pas de réseau".into())), None);
    c.resume("Ana", "jeton");
    assert_eq!(wait(&c, &Fake(vec![])), [Event::Signed(Err((false, "pas de réseau".into())))]);
}

#[test]
fn knows_a_game_by_its_content() {
    // MD5 de « abc » ; l'en-tête d'un fichier NES ne compte pas.
    assert_eq!(hash_rom("gb", b"abc").as_deref(), Some("900150983cd24fb0d6963f7d28e17f72"));
    let nes = [&b"NES\x1a"[..], &[0; 12], b"abc"].concat();
    assert_eq!(hash_rom("nes", &nes).as_deref(), Some("900150983cd24fb0d6963f7d28e17f72"));
    assert_eq!(hash_disc("psx", &mut |_, _| false), None);
}
