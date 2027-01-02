//! What comes back from the browser. Mostly it's signing in through the person's own browser: what it opens, which link answers it, and the session it brings.
//!
//! The app makes a secret and sends only its fingerprint through the browser. The link that comes back holds a code
//! that's worth nothing without the secret, so it doesn't matter who else sees it.
use crate::{api::Problem, live::Core, now::Link};
use base64::{Engine, prelude::BASE64_URL_SAFE_NO_PAD};
use sha2::{Digest, Sha256};
use std::time::Duration;
use tokio::{
    sync::{mpsc, watch},
    time::{Instant, sleep_until},
};
use url::Url;

/// How long the browser may take. After it, the sign-in is over.
const PATIENCE: Duration = Duration::from_secs(10 * 60);

/// What signing in needs from the API. The tests have one of their own.
pub trait Door: Send + Sync + 'static {
    /// Where the browser goes. `another` asks which account, even with only one signed in there.
    fn address(&self, challenge: &str, another: bool) -> Url;
    /// The code and the secret, for a session of this app's own. The one it had is over.
    fn trade(&self, code: &str, secret: &str) -> impl Future<Output = Result<(), Problem>> + Send;
}

/// How far a sign-in has come.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum Step {
    /// None under way.
    #[default]
    None,
    /// None under way, and whoever the API says it is, it's not them.
    Another,
    /// The person is in the browser.
    Browser,
    /// They're back, and the session is on its way.
    Finishing,
}

/// Why a sign-in ended without one.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Failed {
    /// Canceled at Google, or Google said no.
    NotCompleted,
    EmailNotVerified,
    TooLate,
    /// How long to wait, when the API says it.
    TooManyTries(Option<Duration>),
    NotReached,
}

/// The code in a link that people send each other.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Sent {
    pub code: String,
    /// To an invite, and not to a room.
    pub invite: bool,
}

/// What the window has to do.
#[derive(Debug, PartialEq, Eq)]
pub enum Do {
    OpenBrowser(Url),
    ComeForward,
    /// Someone followed a link to an invite or a room. Any site can open one: it's only shown.
    Show(Sent),
    Say(Failed),
}

enum Ask {
    Start,
    Another,
    Cancel,
    Link(String),
}

/// What the screens hold. The work ends when the last one is dropped.
#[derive(Clone)]
pub struct Desk {
    asks: mpsc::UnboundedSender<Ask>,
    step: watch::Receiver<Step>,
}

impl Desk {
    pub fn step(&self) -> watch::Receiver<Step> {
        self.step.clone()
    }

    /// Opens the browser. One that was under way is over.
    pub fn start(&self) {
        self.ask(Ask::Start);
    }

    /// "It's not me": back to the start, and Google asks which account from then on.
    pub fn another(&self) {
        self.ask(Ask::Another);
    }

    pub fn cancel(&self) {
        self.ask(Ask::Cancel);
    }

    /// A link that opened Xovê. It can come from anywhere, so nothing in it is believed.
    pub fn link(&self, link: String) {
        self.ask(Ask::Link(link));
    }

    fn ask(&self, ask: Ask) {
        let _ = self.asks.send(ask);
    }
}

/// `scheme` is the name of this app's own links, as in `xove://`. The last part is the work, to run beside the window.
pub fn start<D: Door>(
    door: D,
    core: Core,
    scheme: String,
) -> (Desk, mpsc::UnboundedReceiver<Do>, impl Future<Output = ()> + Send) {
    let (asks, asked) = mpsc::unbounded_channel();
    let (tell, step) = watch::channel(Step::None);
    let (out, to_do) = mpsc::unbounded_channel();
    let work = Work {
        door,
        core,
        scheme,
        asked,
        tell,
        out,
        under_way: None,
        tabs: 0,
        another: false,
    };
    (Desk { asks, step }, to_do, work.run())
}

/// Not printable, because of the secret.
struct UnderWay {
    secret: String,
    until: Instant,
}

impl UnderWay {
    fn new() -> Self {
        let mut random = [0; 32];
        getrandom::fill(&mut random).expect("Windows gives random numbers");
        Self {
            secret: BASE64_URL_SAFE_NO_PAD.encode(random),
            until: Instant::now() + PATIENCE,
        }
    }

    fn challenge(&self) -> String {
        BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(&self.secret))
    }
}

struct Work<D> {
    door: D,
    core: Core,
    scheme: String,
    asked: mpsc::UnboundedReceiver<Ask>,
    tell: watch::Sender<Step>,
    out: mpsc::UnboundedSender<Do>,
    under_way: Option<UnderWay>,
    /// Opened in the browser and not heard of since. Only the newest is waited for.
    tabs: u32,
    /// Whoever the API says it is, it's not them: until another sign-in is done.
    another: bool,
}

impl<D: Door> Work<D> {
    async fn run(mut self) {
        loop {
            let until = self.under_way.as_ref().map(|one| one.until);
            let ask = tokio::select! {
                ask = self.asked.recv() => ask,
                () = sleep_until(until.unwrap_or_else(Instant::now)), if until.is_some() => {
                    self.tabs = 0;
                    self.fail(Failed::TooLate);
                    continue;
                }
            };
            match ask {
                None => return,
                Some(Ask::Start) => {
                    let one = UnderWay::new();
                    self.send(Do::OpenBrowser(self.door.address(&one.challenge(), self.another)));
                    self.under_way = Some(one);
                    self.tabs += 1;
                    self.tell.send_replace(Step::Browser);
                }
                Some(Ask::Another) => {
                    self.another = true;
                    self.over();
                }
                Some(Ask::Cancel) => self.over(),
                Some(Ask::Link(link)) => {
                    self.came(&link);
                    let answer = read(&link, &self.scheme);
                    if answer.is_some() {
                        self.tabs = self.tabs.saturating_sub(1);
                    }
                    // One it isn't waiting for only brings it forward.
                    if self.under_way.is_none() {
                        continue;
                    }
                    match answer {
                        None => {}
                        Some(Err(why)) => self.failed_in_a_tab(why),
                        Some(Ok(code)) => self.finish(&code).await,
                    }
                }
            }
        }
    }

    /// Any link brings it forward, and one that's sent between people is shown.
    fn came(&self, link: &str) {
        self.send(Do::ComeForward);
        if let Some(sent) = sent(link, &self.scheme) {
            self.send(Do::Show(sent));
        }
    }

    async fn finish(&mut self, code: &str) {
        let Some(one) = &self.under_way else { return };
        self.tell.send_replace(Step::Finishing);
        let answer = self.door.trade(code, &one.secret).await;
        // What was asked meanwhile was for the one that has just ended.
        while let Ok(ask) = self.asked.try_recv() {
            if let Ask::Link(link) = ask {
                self.came(&link);
            }
        }
        match answer {
            Ok(()) => {
                (self.under_way, self.tabs, self.another) = (None, 0, false);
                self.core.signed_in().await;
                // Until there's something else to show, so no other screen comes for a moment.
                let ready =
                    |now: &crate::now::Now| now.loaded || now.asks_who() || now.link != Link::Connecting;
                let _ = self.core.now().wait_for(ready).await;
                self.over();
            }
            Err(Problem::NotReached) => self.fail(Failed::NotReached),
            Err(Problem::TooMany(wait)) => self.fail(Failed::TooManyTries(wait)),
            // The code was used, too old, or for another secret.
            Err(Problem::Refused(_) | Problem::Banned(_) | Problem::SignedOut) => {
                self.failed_in_a_tab(Failed::NotCompleted)
            }
        }
    }

    /// A link doesn't say which tab it's from. With more than one open, it may be an older one, and the newest goes on.
    fn failed_in_a_tab(&mut self, why: Failed) {
        if self.tabs == 0 {
            return self.fail(why);
        }
        self.tell.send_replace(Step::Browser);
        self.send(Do::Say(why));
    }

    fn fail(&mut self, why: Failed) {
        self.over();
        self.send(Do::Say(why));
    }

    fn over(&mut self) {
        self.under_way = None;
        self.tell
            .send_replace(if self.another { Step::Another } else { Step::None });
    }

    fn send(&self, what: Do) {
        let _ = self.out.send(what);
    }
}

/// What a link of ours is about, and the one thing it says. `None` for any other link.
fn parts(link: &str, scheme: &str) -> Option<(String, String, String)> {
    let link = Url::parse(link).ok()?;
    // Browsers may add the `/`.
    let ours = link.scheme() == scheme
        && matches!(link.path(), "" | "/")
        && link.port().is_none()
        && link.username().is_empty()
        && link.password().is_none();
    let mut said = link.query_pairs();
    match (said.next(), said.next()) {
        (Some((name, value)), None) if ours => {
            Some((link.host_str()?.into(), name.into_owned(), value.into_owned()))
        }
        _ => None,
    }
}

/// A code is 8 letters and digits. The API says what it opens.
fn sent(link: &str, scheme: &str) -> Option<Sent> {
    let (about, name, code) = parts(link, scheme)?;
    let invite = match about.as_str() {
        "invite" => true,
        "room" => false,
        _ => return None,
    };
    let is_code = code.len() == 8 && code.bytes().all(|letter| letter.is_ascii_alphanumeric());
    (name == "code" && is_code).then(|| Sent {
        code: code.to_ascii_uppercase(),
        invite,
    })
}

/// The code of a sign-in, or why there's none. `None` for any other link.
fn read(link: &str, scheme: &str) -> Option<Result<String, Failed>> {
    let (about, name, value) = parts(link, scheme)?;
    if about != "signed-in" {
        return None;
    }
    let plain = |c: char| c.is_ascii_alphanumeric() || matches!(c, '-' | '_');
    match name.as_str() {
        "code" if (16..=256).contains(&value.len()) && value.chars().all(plain) => Some(Ok(value)),
        "error" if value == "email-not-verified" => Some(Err(Failed::EmailNotVerified)),
        "error" => Some(Err(Failed::NotCompleted)),
        _ => None,
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::live::tests::{MadeUp, following, pass, picture};
    use std::{
        collections::VecDeque,
        sync::{Arc, Mutex},
    };

    const CODE: &str = "abcdefghijklmnopqrstuvwxyz-_0123456789";

    #[derive(Clone, Default)]
    struct MadeUpDoor {
        answers: Arc<Mutex<VecDeque<Result<(), Problem>>>>,
        traded: Arc<Mutex<Vec<(String, String)>>>,
    }

    impl Door for MadeUpDoor {
        fn address(&self, challenge: &str, another: bool) -> Url {
            Url::parse(&format!("https://xove.example/{challenge}/{another}")).unwrap()
        }
        async fn trade(&self, code: &str, secret: &str) -> Result<(), Problem> {
            tokio::time::sleep(Duration::from_millis(1)).await;
            self.traded.lock().unwrap().push((code.into(), secret.into()));
            self.answers.lock().unwrap().pop_front().unwrap_or(Ok(()))
        }
    }

    struct Here {
        desk: Desk,
        to_do: mpsc::UnboundedReceiver<Do>,
        door: MadeUpDoor,
        api: MadeUp,
        core: Core,
    }

    /// Signed out, with a sign-in ready to start.
    async fn here() -> Here {
        let api = MadeUp::new();
        api.will_say_who(Err(Problem::SignedOut));
        let (core, _) = following(&api);
        let door = MadeUpDoor::default();
        let (desk, to_do, work) = start(door.clone(), core.clone(), "xove-dev".into());
        tokio::spawn(work);
        pass(0).await;
        Here {
            desk,
            to_do,
            door,
            api,
            core,
        }
    }

    impl Here {
        fn step(&self) -> Step {
            *self.desk.step().borrow()
        }

        /// The fingerprint the browser was given.
        fn opened(&mut self) -> String {
            match self.to_do.try_recv() {
                Ok(Do::OpenBrowser(url)) => url.path_segments().unwrap().next().unwrap().to_owned(),
                other => panic!("{other:?}"),
            }
        }

        async fn link(&mut self, link: &str) {
            self.desk.link(link.into());
            pass(0).await;
            assert_eq!(self.to_do.try_recv(), Ok(Do::ComeForward), "{link}");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn the_browser_hands_back_and_the_app_is_signed_in() {
        let mut here = here().await;
        assert_eq!(here.core.now().borrow().link, Link::SignedOut);
        here.desk.start();
        pass(60).await;
        let challenge = here.opened();
        assert_eq!(here.step(), Step::Browser);

        let line = here.api.will_connect();
        here.link(&format!("xove-dev://signed-in?code={CODE}")).await;
        assert_eq!(
            here.step(),
            Step::Finishing,
            "until the app has something to show"
        );
        picture(&line, 1, "null");
        pass(0).await;
        assert_eq!(here.step(), Step::None);
        assert_eq!(here.core.now().borrow().link, Link::Live);

        let (code, secret) = here.door.traded.lock().unwrap()[0].clone();
        assert_eq!(code, CODE);
        assert_eq!(secret.len(), 43);
        assert_eq!(BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(&secret)), challenge);
        // The same link again, as a page that's loaded again would.
        here.link(&format!("xove-dev://signed-in?code={CODE}")).await;
        assert_eq!(here.door.traded.lock().unwrap().len(), 1);
        assert!(here.to_do.try_recv().is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn each_failure_ends_it_and_says_why() {
        let minute = Some(Duration::from_secs(60));
        for (link, answer, why) in [
            ("error=login-failed", Ok(()), Failed::NotCompleted),
            ("error=something-new", Ok(()), Failed::NotCompleted),
            ("error=email-not-verified", Ok(()), Failed::EmailNotVerified),
            ("code=", Err(Problem::NotReached), Failed::NotReached),
            (
                "code=",
                Err(Problem::TooMany(minute)),
                Failed::TooManyTries(minute),
            ),
            (
                "code=",
                Err(Problem::Refused("Used".into())),
                Failed::NotCompleted,
            ),
        ] {
            let mut here = here().await;
            here.door.answers.lock().unwrap().push_back(answer);
            here.desk.start();
            pass(0).await;
            here.opened();
            let code = if link == "code=" { CODE } else { "" };
            here.link(&format!("xove-dev://signed-in/?{link}{code}")).await;
            pass(0).await;
            assert_eq!(here.to_do.try_recv(), Ok(Do::Say(why)));
            assert_eq!(here.step(), Step::None);
            assert_eq!(here.core.now().borrow().link, Link::SignedOut);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn too_late_canceled_or_started_again() {
        let mut here = here().await;
        here.desk.start();
        pass(599).await;
        let first = here.opened();
        assert_eq!(here.step(), Step::Browser);
        pass(1).await;
        assert_eq!(here.to_do.try_recv(), Ok(Do::Say(Failed::TooLate)));

        here.desk.start();
        pass(0).await;
        assert_ne!(here.opened(), first, "each has a secret of its own");
        here.desk.cancel();
        pass(0).await;
        assert_eq!(here.step(), Step::None);
        // The browser goes on by itself, and nobody is waiting for it.
        here.link(&format!("xove-dev://signed-in?code={CODE}")).await;
        pass(700).await;
        assert!(here.to_do.try_recv().is_err() && here.door.traded.lock().unwrap().is_empty());

        // Started again: only the newest secret is ever sent.
        here.desk.start();
        here.desk.start();
        pass(0).await;
        let (_, newest) = (here.opened(), here.opened());
        let _line = here.api.will_connect();
        here.link(&format!("xove-dev://signed-in?code={CODE}")).await;
        let secret = here.door.traded.lock().unwrap()[0].1.clone();
        assert_eq!(BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(secret)), newest);
    }

    #[tokio::test(start_paused = true)]
    async fn an_older_tab_that_fails_leaves_the_newest_one_alone() {
        for (older, canceled) in [("error=login-failed", false), ("code=", false), ("code=", true)] {
            let mut here = here().await;
            here.desk.start();
            if canceled {
                here.desk.cancel();
            }
            here.desk.start();
            pass(0).await;
            let (_, newest) = (here.opened(), here.opened());
            let used = Err(Problem::Refused("Used".into()));
            let code = if older == "code=" {
                here.door.answers.lock().unwrap().push_back(used.clone());
                CODE
            } else {
                ""
            };
            here.link(&format!("xove-dev://signed-in?{older}{code}")).await;
            pass(0).await;
            assert_eq!(here.to_do.try_recv(), Ok(Do::Say(Failed::NotCompleted)));
            assert_eq!(here.step(), Step::Browser);

            let line = here.api.will_connect();
            here.link(&format!("xove-dev://signed-in?code={CODE}")).await;
            picture(&line, 1, "null");
            pass(0).await;
            assert_eq!(here.core.now().borrow().link, Link::Live);
            let secret = here.door.traded.lock().unwrap().last().unwrap().1.clone();
            assert_eq!(BASE64_URL_SAFE_NO_PAD.encode(Sha256::digest(secret)), newest);
        }
    }

    #[tokio::test(start_paused = true)]
    async fn another_account_canceled_goes_back_to_the_start_and_done_takes_its_place() {
        let mut here = here().await;
        here.api.will_say_who(Ok(serde_json::from_str(
            r#"{"code":"BBBBBBBB","name":"Bia","picture":null,"status":"MEMBER","confirm":true}"#,
        )
        .unwrap()));
        here.api.has_session("bias");
        here.core.signed_in().await;
        pass(0).await;
        assert!(here.core.now().borrow().asks_who());
        here.desk.another();
        pass(0).await;
        assert_eq!(here.step(), Step::Another);
        here.desk.start();
        pass(0).await;
        assert_eq!(here.step(), Step::Browser);
        here.desk.cancel();
        pass(0).await;
        assert!(here.core.now().borrow().asks_who());
        assert_eq!(here.step(), Step::Another, "not back to who it isn't");
        here.desk.start();
        pass(600).await;
        assert_eq!(here.step(), Step::Another, "nor when it took too long");
        while here.to_do.try_recv().is_ok() {}

        here.desk.start();
        pass(0).await;
        let Ok(Do::OpenBrowser(address)) = here.to_do.try_recv() else {
            panic!("the browser didn't open");
        };
        assert!(address.path().ends_with("/true"), "Google asks which account");
        let line = here.api.will_connect();
        here.link(&format!("xove-dev://signed-in?code={CODE}")).await;
        picture(&line, 1, "null");
        pass(0).await;
        let me = here.core.now().borrow().me.clone().unwrap();
        assert_eq!((me.name.as_str(), me.confirm), ("Ana", false));
        assert_eq!(here.step(), Step::None, "it's them now");
    }

    #[tokio::test(start_paused = true)]
    async fn a_link_to_an_invite_or_a_room_is_only_shown() {
        let mut here = here().await;
        here.desk.start();
        pass(0).await;
        here.opened();
        for (link, invite) in [
            ("xove-dev://invite?code=K7Q2PX9M", true),
            ("xove-dev://room/?code=k7q2px9m", false),
        ] {
            here.link(link).await;
            let code = "K7Q2PX9M".into();
            assert_eq!(here.to_do.try_recv(), Ok(Do::Show(Sent { code, invite })));
            assert_eq!(here.step(), Step::Browser, "the sign-in goes on");
        }
    }

    #[tokio::test(start_paused = true)]
    async fn a_link_to_a_room_isnt_lost_while_a_sign_in_ends() {
        let mut here = here().await;
        here.desk.start();
        pass(0).await;
        here.opened();
        // Both wait at once: the second is there while the first is traded.
        here.desk.link(format!("xove-dev://signed-in?code={CODE}"));
        here.desk.link("xove-dev://room?code=K7Q2PX9M".into());
        pass(0).await;
        let sent = Sent {
            code: "K7Q2PX9M".into(),
            invite: false,
        };
        let mut shown = false;
        while let Ok(what) = here.to_do.try_recv() {
            shown |= what == Do::Show(sent.clone());
        }
        assert!(shown);
    }

    #[tokio::test(start_paused = true)]
    async fn any_other_link_changes_nothing() {
        let mut here = here().await;
        here.desk.start();
        pass(0).await;
        here.opened();
        for link in [
            "".into(),
            "xove-dev:".into(),
            "xove-dev://".into(),
            "xove-dev://signed-in".into(),
            "xove-dev://signed-in?code=".into(),
            "xove-dev://signed-in?code=short".into(),
            format!("xove-dev://signed-in?code={CODE}%0d%0aX"),
            format!("xove-dev://signed-in?code={CODE}&code={CODE}"),
            format!("xove-dev://signed-in?code={CODE}&error=x"),
            format!("xove-dev://signed-in/more?code={CODE}"),
            format!("xove-dev://signed-out?code={CODE}"),
            format!("xove-dev://invite?code={CODE}"),
            "xove-dev://open".into(),
            "xove-dev://invite?code=K7Q2-PX9M".into(),
            "xove-dev://invite?code=K7Q2PX9".into(),
            "xove-dev://invite?code=K7Q2PX9M&go=1".into(),
            "xove-dev://invite?go=K7Q2PX9M".into(),
            "xove-dev://invite/K7Q2PX9M".into(),
            "xove-dev://room?code=../../me".into(),
            "xove-dev://delete?code=K7Q2PX9M".into(),
            "xove://invite?code=K7Q2PX9M".into(),
            format!("xove-dev://me@signed-in?code={CODE}"),
            format!("xove://signed-in?code={CODE}"),
            format!("https://signed-in?code={CODE}"),
            format!("xove-dev://signed-in?code={}", "a".repeat(5000)),
        ] {
            here.link(&link).await;
            assert_eq!(here.step(), Step::Browser, "{link}");
        }
        assert!(here.door.traded.lock().unwrap().is_empty() && here.to_do.try_recv().is_err());
    }
}
