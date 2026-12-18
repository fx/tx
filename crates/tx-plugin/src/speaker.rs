use std::{sync::mpsc, thread};

use rodio::DeviceSinkBuilder;

use crate::audio::{Opened, Speaker};

pub(crate) struct System;

impl Speaker for System {
    fn open(&self) -> Result<Opened, String> {
        let (opened, opening) = mpsc::channel();
        let (held, released) = mpsc::channel::<()>();
        thread::spawn(move || match DeviceSinkBuilder::open_default_sink() {
            Ok(mut sink) => {
                sink.log_on_drop(false);
                drop(opened.send(Ok(sink.mixer().clone())));
                let _ = released.recv();
            }
            Err(error) => drop(opened.send(Err(error.to_string()))),
        });
        let mixer = opening
            .recv()
            .map_err(|_| String::from("the device could not be opened"))??;
        Ok(Opened {
            mixer,
            held: Box::new(held),
        })
    }
}
