//! For the tests: my controls with nothing behind them, how each stands, and what was asked of it.
use super::*;
use xove_core::sharing::Choice;
use xove_share::testing::camera::MadeUp as Cameras;

pub struct MadeUp {
    pub controls: Controls,
    films: watch::Sender<Stand>,
    shares: watch::Sender<Stand>,
    speaks: watch::Sender<voice::Stand>,
    spoke: mpsc::UnboundedReceiver<voice::Ask>,
    filmed: mpsc::UnboundedReceiver<Ask>,
    shared: mpsc::UnboundedReceiver<Ask>,
    _kept: Box<dyn std::any::Any>,
}

impl MadeUp {
    /// In this window, as `connect` does it.
    pub fn new(window: &AppWindow, work: &Handle) -> Self {
        let gate = Rc::new(Gate::of_a_test());
        let voice::MadeUp {
            buttons,
            stands: speaks,
            asked: spoke,
            kept,
        } = voice::MadeUp::new(work, gate.clone());
        let (films, filming) = watch::channel(Stand::Not);
        let (shares, sharing) = watch::channel(Stand::Not);
        let (joins, joined) = watch::channel(None);
        let (asks, filmed) = mpsc::unbounded_channel();
        let (news, heard) = watch::channel(Now::default());
        let camera = Rc::new(camera::Desk {
            gate: gate.clone(),
            news: heard.clone(),
            asks,
            file: None,
            cameras: Cameras::with(&["Desk camera"]),
            work: work.clone(),
            on: Cell::default(),
            sends: watch::channel(Sending::default()).0,
        });
        let (asks, shared) = mpsc::unbounded_channel();
        let screen = Rc::new(Desk::new(gate, heard, asks, None, Arc::new(|| None)));
        buttons.are_also_in(window);
        camera.listen(window);
        screen.listen(window);
        let controls = Controls {
            preview: super::Preview::kept_in(None),
            window: window.as_weak(),
            voice: buttons,
            camera,
            films: filming,
            screen,
            shares: sharing,
            joined,
        };
        Self {
            controls,
            films,
            shares,
            speaks,
            spoke,
            filmed,
            shared,
            _kept: Box::new((kept, joins, news)),
        }
    }

    /// What goes out of this PC from now on.
    pub fn sends(
        &self,
        Sends {
            microphone,
            screen,
            camera,
        }: Sends,
    ) {
        let live = |source, on| {
            if on {
                Stand::Live(source, Choice::default(), Sound::off())
            } else {
                Stand::Not
            }
        };
        self.shares
            .send_replace(live(Source::Window(WindowId(1)), screen));
        self.films.send_replace(live(Source::Camera(CameraId(1)), camera));
        self.speaks.send_replace(if microphone {
            voice::Stand::On
        } else {
            voice::Stand::Off
        });
    }

    /// What was asked since the last time, in words.
    pub fn asked(&mut self) -> Vec<&'static str> {
        let mut asked = Vec::new();
        while let Ok(ask) = self.spoke.try_recv() {
            asked.push(match ask {
                voice::Ask::On(_) => "microphone on",
                voice::Ask::Off => "microphone off",
            });
        }
        let does = |ask, [on, off]: [&'static str; 2]| if matches!(ask, Ask::Stop) { off } else { on };
        while let Ok(ask) = self.filmed.try_recv() {
            asked.push(does(ask, ["camera on", "camera off"]));
        }
        while let Ok(ask) = self.shared.try_recv() {
            asked.push(does(ask, ["share", "stop"]));
        }
        asked
    }
}
