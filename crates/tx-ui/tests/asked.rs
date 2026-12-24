use std::{cell::RefCell, future, path::PathBuf, rc::Rc};

use serde_json::{Value, json};
use tx_plugin::{
    Effect, Engine, Failure, HostRequest, Isolate, Offer, Offered, Plugin, Reply, Settlement,
    block_on,
};
use tx_ui::{Launch, Session, Size, Steady};

type Settled = Rc<RefCell<Vec<(u64, Settlement)>>>;

struct Twice {
    settled: Settled,
}

struct Asking {
    asked: bool,
    settled: Settled,
}

fn request(id: u64, member: &str, argument: Value) -> HostRequest {
    HostRequest {
        id,
        member: member.to_owned(),
        argument,
    }
}

impl Engine for Twice {
    type Isolate = Asking;

    fn start(&self, _: &Plugin) -> impl Future<Output = Result<Asking, Failure>> {
        future::ready(Ok(Asking {
            asked: false,
            settled: Rc::clone(&self.settled),
        }))
    }
}

impl Isolate for Asking {
    fn offered(&self) -> Offered {
        Offered {
            screen: true,
            command: false,
            provider: false,
            stopping: false,
        }
    }

    fn call(
        &mut self,
        _: Offer,
        _: &str,
        _: &[Value],
    ) -> impl Future<Output = Result<Reply, Failure>> {
        future::ready(Ok(Reply::Value(
            json!({ "type": "text", "text": "screen" }),
        )))
    }

    fn requests(&mut self) -> impl Future<Output = Result<Vec<HostRequest>, Failure>> {
        let asked = std::mem::replace(&mut self.asked, true);
        future::ready(Ok(if asked {
            Vec::new()
        } else {
            vec![
                request(1, "input", json!({ "message": "First" })),
                request(2, "input", json!({ "message": "Second" })),
            ]
        }))
    }

    fn settle(
        &mut self,
        id: u64,
        settlement: Settlement,
    ) -> impl Future<Output = Result<(), Failure>> {
        self.settled.borrow_mut().push((id, settlement));
        future::ready(Ok(()))
    }

    fn show(&mut self, _: bool) -> impl Future<Output = Result<(), Failure>> {
        future::ready(Ok(()))
    }

    fn resume(&mut self) -> impl Future<Output = Result<bool, Failure>> {
        future::ready(Ok(false))
    }

    fn effects(&mut self) -> Vec<Effect> {
        Vec::new()
    }
}

#[test]
fn a_second_dialog_asked_for_while_one_is_open_is_refused_never_dropped() {
    let settled = Settled::default();
    let session = block_on(Session::open(
        Twice {
            settled: Rc::clone(&settled),
        },
        Launch {
            plugin: Plugin {
                marketplace: PathBuf::new(),
                entry: Some(String::from("index.ts")),
                grant: tx_plugin::Grant::default(),
                ..Plugin::default()
            },
            name: String::from("twice"),
            args: Vec::new(),
        },
        Rc::new(Steady::started()),
        Size {
            columns: 40,
            rows: 8,
        },
    ));
    assert_eq!(
        *settled.borrow(),
        [(
            2,
            Settlement::Reject(String::from(
                "tx.input was refused: a dialog is already open"
            ))
        )]
    );
    assert!(
        session
            .frame()
            .text()
            .iter()
            .any(|row| row.contains("First")),
        "the first dialog stays open: {:?}",
        session.frame().text()
    );
}
