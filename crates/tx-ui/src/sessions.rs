use std::{path::Path, rc::Rc, time::Duration};

use tx_plugin::{Engine, Failure, Plugin};

use crate::{
    Clock, Frame, Launch, Node, Press, Reserved, Session, Size, Theme, diagnostic, layout,
};

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Home {
    Claimed(Launch),
    Refused { name: String, failure: Failure },
    Unclaimed,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum First<I> {
    Home,
    Plugin(Launch),
    Refused { name: String, failure: Failure },
    Running { launch: Launch, isolate: I },
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Start<I> {
    pub home: Home,
    pub first: First<I>,
}

enum Showing {
    Session(usize),
    Refused { name: String, failure: Failure },
    Unclaimed,
}

#[cfg(not(target_family = "wasm"))]
fn unclaimed() -> Node {
    crate::unclaimed()
}

#[cfg(target_family = "wasm")]
fn unclaimed() -> Node {
    crate::unclaimed_on_the_web()
}

pub struct Sessions<E: Engine> {
    engine: E,
    clock: Rc<dyn Clock>,
    home: Home,
    opened: Vec<Session<E>>,
    showing: Showing,
    size: Size,
    notice: Frame,
}

impl<E: Engine + Clone> Sessions<E> {
    pub async fn start(
        engine: E,
        start: Start<E::Isolate>,
        clock: Rc<dyn Clock>,
        size: Size,
    ) -> Self {
        let mut sessions = Self {
            engine,
            clock,
            home: start.home,
            opened: Vec::new(),
            showing: Showing::Unclaimed,
            size,
            notice: layout(&Node::col(Vec::new()), size, &Theme::DEFAULT),
        };
        match start.first {
            First::Home => sessions.home().await,
            First::Plugin(launch) => sessions.open(launch).await,
            First::Refused { name, failure } => {
                sessions.show(Showing::Refused { name, failure }).await;
            }
            First::Running { launch, isolate } => {
                let session = Session::adopt(
                    sessions.engine.clone(),
                    launch,
                    isolate,
                    Rc::clone(&sessions.clock),
                    size,
                )
                .await;
                sessions.opened.push(session);
                sessions.show(Showing::Session(0)).await;
            }
        }
        sessions
    }

    #[must_use]
    pub fn frame(&self) -> &Frame {
        self.current()
            .map_or(&self.notice, |session| session.frame())
    }

    #[must_use]
    pub fn plugin(&self) -> Option<&Plugin> {
        self.current().map(|session| &session.launch().plugin)
    }

    pub async fn press(&mut self, press: &Press) {
        match press {
            Press::Reserved(Reserved::Home) => self.home().await,
            Press::Reserved(Reserved::Quit) => {}
            other => {
                if let Some(session) = self.current_mut() {
                    session.press(other).await;
                }
            }
        }
    }

    pub async fn resize(&mut self, size: Size) {
        self.size = size;
        if let Some(session) = self.current_mut() {
            session.resize(size).await;
        }
        self.render();
    }

    pub async fn image_arrived(&mut self) {
        if let Some(session) = self.current_mut() {
            session.image_arrived().await;
        }
    }

    #[must_use]
    pub fn until(&self) -> Option<Duration> {
        self.current().and_then(Session::until)
    }

    #[must_use]
    pub fn overdue(&self) -> bool {
        self.current().is_some_and(Session::overdue)
    }

    pub async fn tick(&mut self) {
        if let Some(session) = self.current_mut() {
            session.tick().await;
        }
    }

    pub async fn open(&mut self, launch: Launch) {
        let size = self.size;
        let kept = self
            .opened
            .iter()
            .position(|session| session.launch().name == launch.name);
        let index = if let Some(index) = kept {
            if self.index() != Some(index) {
                self.opened[index].shown(true).await;
            }
            self.opened[index].resize(size).await;
            index
        } else {
            let clock = Rc::clone(&self.clock);
            let session = Session::open(self.engine.clone(), launch, clock, size).await;
            self.opened.push(session);
            self.opened.len() - 1
        };
        self.show(Showing::Session(index)).await;
    }

    pub async fn home(&mut self) {
        match &self.home {
            Home::Claimed(launch) => self.open(launch.clone()).await,
            Home::Refused { name, failure } => {
                let showing = Showing::Refused {
                    name: name.clone(),
                    failure: failure.clone(),
                };
                self.show(showing).await;
            }
            Home::Unclaimed => self.show(Showing::Unclaimed).await,
        }
    }

    fn index(&self) -> Option<usize> {
        match self.showing {
            Showing::Session(index) => Some(index),
            _ => None,
        }
    }

    fn current(&self) -> Option<&Session<E>> {
        self.index().and_then(|index| self.opened.get(index))
    }

    fn current_mut(&mut self) -> Option<&mut Session<E>> {
        self.index().and_then(|index| self.opened.get_mut(index))
    }

    async fn show(&mut self, showing: Showing) {
        let entered = match showing {
            Showing::Session(index) => Some(index),
            _ => None,
        };
        if let Some(left) = self.index().filter(|left| Some(*left) != entered)
            && let Some(session) = self.opened.get_mut(left)
        {
            session.shown(false).await;
        }
        self.showing = showing;
        self.render();
    }

    fn render(&mut self) {
        let shown = match &self.showing {
            Showing::Session(_) => return,
            Showing::Refused { name, failure } => {
                diagnostic(name, failure, Path::new(""), self.size)
            }
            Showing::Unclaimed => unclaimed(),
        };
        self.notice = layout(&shown, self.size, &Theme::DEFAULT);
    }
}
