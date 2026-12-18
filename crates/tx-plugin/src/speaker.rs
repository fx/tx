use std::{sync::mpsc, thread};

use rodio::{CpalError, DeviceSinkBuilder};

use crate::audio::{Lost, Opened, Speaker};

pub(crate) struct System;

impl Speaker for System {
    fn open(&self, lost: Lost) -> Result<Opened, String> {
        let (opened, opening) = mpsc::channel();
        let (held, released) = mpsc::channel::<()>();
        thread::Builder::new()
            .spawn(move || {
                let sink = DeviceSinkBuilder::from_default_device().and_then(|builder| {
                    builder
                        .with_error_callback(move |error: CpalError| lost.failed(error.kind()))
                        .open_sink_or_fallback()
                });
                match sink {
                    Ok(mut sink) => {
                        sink.log_on_drop(false);
                        let mixer = sink.mixer().clone();
                        drop(opened.send(Ok((mixer, sink.config().sample_rate()))));
                        let _ = released.recv();
                    }
                    Err(error) => drop(opened.send(Err(error.to_string()))),
                }
            })
            .map_err(|error| error.to_string())?;
        let (mixer, rate) = opening
            .recv()
            .map_err(|_| String::from("the device could not be opened"))??;
        Ok(Opened {
            mixer,
            rate,
            held: Box::new(held),
        })
    }
}
