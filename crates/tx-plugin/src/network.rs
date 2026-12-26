use std::{
    convert::Infallible,
    future::{Future, poll_fn},
    io,
    net::SocketAddr,
    pin::{Pin, pin},
    sync::{
        Arc, Mutex, PoisonError,
        atomic::{AtomicU32, Ordering},
        mpsc,
    },
    task::{Context, Poll},
    thread,
    time::Duration,
};

use hyper::{
    body::{Body, Incoming},
    server::conn::http1,
    service::service_fn,
};
use rustix::{io::Errno, net::sockopt::set_ipv6_v6only};
use serde_json::{Value, json};
use tokio::{
    net::{TcpListener, TcpSocket, TcpStream},
    runtime::{Builder, Handle},
    sync::{Semaphore, mpsc as heard, oneshot, watch},
    time::{Instant, Sleep, sleep, timeout},
};

use crate::{
    Listener,
    capability::Delivery,
    chunk::{Piece, Splitter},
    exchange::{Accepting, Fresh, Guest, HEAD_BOUND, HEADERS, Io, Place, Said, Wire},
    flow::{Arrival, Flow, ended},
    perform::{Post, Tap, reason},
    stop::{Stop, refused_while_stopping},
};

const HOST_IDS: u32 = 1 << 30;
const BACKLOG: u32 = 1024;
const RETRY: Duration = Duration::from_millis(100);
const UNREAD: &str = "the request's body was cut short or is malformed";
const TIMEOUT: &[u8] =
    b"HTTP/1.1 408 Request Timeout\r\nconnection: close\r\ncontent-length: 0\r\n\r\n";
const UNPARSED: &[u8] =
    b"HTTP/1.1 400 Bad Request\r\nconnection: close\r\ncontent-length: 0\r\n\r\n";

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Reception {
    pub listeners: usize,
    pub connections: usize,
    pub head: Duration,
    pub idle: Duration,
    pub linger: Duration,
    pub held: u64,
    pub unsent: usize,
}

impl Default for Reception {
    fn default() -> Self {
        Self {
            listeners: 16,
            connections: 256,
            head: Duration::from_secs(10),
            idle: Duration::from_secs(60),
            linger: Duration::from_secs(2),
            held: 256 * 1024,
            unsent: 256 * 1024,
        }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Phase {
    Open,
    Closed,
    Ended,
}

struct Running {
    handle: Handle,
    _stop: oneshot::Sender<()>,
}

pub(crate) struct Network {
    reception: Reception,
    places: Arc<Semaphore>,
    running: Mutex<Option<Running>>,
}

impl Network {
    pub(crate) fn new(reception: Reception) -> Self {
        Self {
            reception,
            places: Arc::new(Semaphore::new(reception.connections)),
            running: Mutex::default(),
        }
    }

    pub(crate) fn reception(&self) -> Reception {
        self.reception
    }

    fn handle(&self) -> io::Result<Handle> {
        let mut running = self.running.lock().unwrap_or_else(PoisonError::into_inner);
        if let Some(running) = running.as_ref() {
            return Ok(running.handle.clone());
        }
        let runtime = Builder::new_current_thread().enable_all().build()?;
        let handle = runtime.handle().clone();
        let (stop, stopped) = oneshot::channel::<()>();
        let serving = move || drop(runtime.block_on(stopped));
        thread::Builder::new()
            .name(String::from("tx-listen"))
            .spawn(serving)?;
        *running = Some(Running {
            handle: handle.clone(),
            _stop: stop,
        });
        Ok(handle)
    }
}

#[derive(Default)]
pub(crate) struct Guests {
    pub(crate) accepting: Accepting,
    next: AtomicU32,
}

impl Guests {
    pub(crate) fn clear(&self) {
        let mut accepting = self
            .accepting
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        accepting.clear();
    }

    fn id(&self) -> u32 {
        HOST_IDS | (self.next.fetch_add(1, Ordering::Relaxed) % HOST_IDS)
    }
}

pub(crate) struct Door {
    phase: watch::Sender<Phase>,
    bound: mpsc::Receiver<Infallible>,
    alive: mpsc::Receiver<Infallible>,
    _poke: Option<Listener>,
}

fn closer(phase: &watch::Sender<Phase>) -> impl Fn() + Send + Sync + use<> {
    let phase = phase.clone();
    move || {
        phase.send_if_modified(|phase| {
            let open = *phase == Phase::Open;
            if open {
                *phase = Phase::Closed;
            }
            open
        });
    }
}

fn poked(phase: &watch::Sender<Phase>, stop: &Stop) -> Listener {
    let close = closer(phase);
    let ending = stop.clone();
    let poke: Listener = Arc::new(move |_| {
        ending.ends().then(&close);
    });
    stop.stopping.listen(&poke);
    poke(Duration::ZERO);
    poke
}

impl Door {
    pub(crate) fn open(
        network: &Network,
        id: u32,
        address: SocketAddr,
        guests: Arc<Guests>,
        post: Post,
        stop: Option<&Stop>,
    ) -> Result<Self, String> {
        let handle = reason(network.handle(), "tx.listen failed")?;
        let (phase, watched) = watch::channel(Phase::Open);
        let poke = stop.map(|stop| poked(&phase, stop));
        let (binding, bound) = mpsc::channel();
        let (living, alive) = mpsc::channel();
        let porter = Porter {
            id,
            reception: network.reception,
            places: Arc::clone(&network.places),
            guests,
            post,
            phase: watched,
            _living: living,
        };
        handle.spawn(porter.listen(address, binding));
        Ok(Self {
            phase,
            bound,
            alive,
            _poke: poke,
        })
    }

    pub(crate) fn close(&self) {
        closer(&self.phase)();
        let _ = self.bound.recv();
    }

    pub(crate) fn end(&self) {
        self.phase.send_replace(Phase::Ended);
        let _ = self.alive.recv();
    }

    pub(crate) fn finished(&self) -> bool {
        self.alive.try_recv() == Err(mpsc::TryRecvError::Disconnected)
    }
}

fn bound(address: SocketAddr) -> io::Result<TcpListener> {
    let socket = if address.is_ipv6() {
        let socket = TcpSocket::new_v6()?;
        set_ipv6_v6only(&socket, true)?;
        socket
    } else {
        TcpSocket::new_v4()?
    };
    socket.set_reuseaddr(true)?;
    socket.bind(address)?;
    socket.listen(BACKLOG)
}

fn broken(error: &io::Error) -> bool {
    [Errno::BADF, Errno::INVAL, Errno::NOTSOCK]
        .iter()
        .any(|errno| error.raw_os_error() == Some(errno.raw_os_error()))
}

async fn admitted<T, F: Future<Output = io::Result<T>>>(accept: impl Fn() -> F) -> io::Result<T> {
    loop {
        match accept().await {
            Err(error) if !broken(&error) => sleep(RETRY).await,
            settled => return settled,
        }
    }
}

async fn until<T>(
    phase: &mut watch::Receiver<Phase>,
    past: Phase,
    future: impl Future<Output = T>,
) -> Option<T> {
    let mut left = pin!(async {
        let _ = phase
            .wait_for(|phase| *phase == Phase::Ended || *phase == past)
            .await;
    });
    let mut future = pin!(future);
    poll_fn(|context| {
        if left.as_mut().poll(context).is_ready() {
            return Poll::Ready(None);
        }
        future.as_mut().poll(context).map(Some)
    })
    .await
}

#[derive(Clone)]
struct Porter {
    id: u32,
    reception: Reception,
    places: Arc<Semaphore>,
    guests: Arc<Guests>,
    post: Post,
    phase: watch::Receiver<Phase>,
    _living: mpsc::Sender<Infallible>,
}

impl Porter {
    fn opened(&self, address: SocketAddr) -> Result<(TcpListener, SocketAddr), String> {
        let phase = self.phase.borrow();
        if *phase != Phase::Open {
            return Err(refused_while_stopping("tx.listen"));
        }
        let opened = bound(address).and_then(|listener| {
            let address = listener.local_addr()?;
            Ok((listener, address))
        });
        reason(
            opened,
            &format!("tx.listen failed: {address} cannot be used"),
        )
    }

    async fn listen(self, address: SocketAddr, binding: mpsc::Sender<Infallible>) {
        let listener = match self.opened(address) {
            Ok((listener, address)) => {
                let address = Delivery::value(json!([self.id, address.to_string()]));
                self.post
                    .post(Arrival::new(self.id, Flow::Bound, Ok(address)));
                listener
            }
            Err(message) => {
                self.post
                    .post(Arrival::new(self.id, Flow::Bound, Err(message)));
                return;
            }
        };
        let told = Delivery::value(self.admit(&listener).await);
        let _ = rustix::net::shutdown(&listener, rustix::net::Shutdown::Both);
        drop((listener, binding));
        self.post.post(Arrival::new(self.id, Flow::Door, Ok(told)));
    }

    async fn admit(&self, listener: &TcpListener) -> Value {
        let mut phase = self.phase.clone();
        loop {
            let next = admitted(|| listener.accept());
            let stream = match until(&mut phase, Phase::Closed, next).await {
                None => return json!(["closed"]),
                Some(Ok((stream, _))) => stream,
                Some(Err(error)) => {
                    return json!(["failed", format!("the listening socket failed: {error}")]);
                }
            };
            let place = Arc::clone(&self.places).acquire_owned();
            let Some(Ok(place)) = until(&mut phase, Phase::Closed, place).await else {
                return json!(["closed"]);
            };
            let porter = self.clone();
            tokio::spawn(async move {
                let mut phase = porter.phase.clone();
                let serving = porter.serve(stream, Arc::new(place));
                until(&mut phase, Phase::Ended, serving).await;
            });
        }
    }

    fn guest(&self) -> Guest {
        Guest {
            id: self.guests.id(),
            door: self.id,
            post: self.post.clone(),
            accepting: Arc::clone(&self.guests.accepting),
        }
    }

    async fn serve(&self, stream: TcpStream, place: Place) {
        let _ = stream.set_nodelay(true);
        let wire = Arc::new(Wire::new(stream, place));
        let _held = Held(Arc::clone(&wire));
        let reply = self.converse(&wire).await;
        if wire.abandon() {
            return;
        }
        let parting = async {
            written(wire.stream(), reply).await;
            let _ = rustix::net::shutdown(wire.stream(), rustix::net::Shutdown::Write);
            poll_fn(|context| wire.poll_drained(context)).await;
        };
        let _ = timeout(self.reception.linger, parting).await;
    }

    async fn converse(&self, wire: &Arc<Wire>) -> &'static [u8] {
        let service = service_fn(|request| {
            let mut refused = wire.arrived(request, self.guest());
            poll_fn(move |_| {
                refused
                    .take()
                    .map_or_else(|| wire.response(), Poll::Ready)
                    .map(Ok::<_, Infallible>)
            })
        });
        let mut connection = pin!(
            http1::Builder::new()
                .half_close(true)
                .max_buf_size(HEAD_BOUND)
                .max_headers(HEADERS)
                .serve_connection(Io(Arc::clone(wire)), service)
        );
        let mut phase = self.phase.clone();
        let mut closed = pin!(async {
            let _ = phase.wait_for(|phase| *phase != Phase::Open).await;
        });
        let mut shut = false;
        let mut timer = pin!(sleep(self.reception.idle));
        let mut talk: Option<Talk> = None;
        poll_fn(|context| {
            loop {
                if !shut && closed.as_mut().poll(context).is_ready() {
                    shut = true;
                    connection.as_mut().graceful_shutdown();
                }
                if let Poll::Ready(served) = connection.as_mut().poll(context) {
                    let unread = served.is_err_and(|error| error.is_parse()) && wire.unanswered();
                    return Poll::Ready(if unread { UNPARSED } else { b"" });
                }
                if let Some(fresh) = wire.fresh() {
                    talk = Some(Talk::new(fresh, self.post.clone(), self.reception.held));
                }
                if !wire.answering() && talk.take().is_some() {
                    continue;
                }
                if wire.closing() || (shut && talk.is_none()) {
                    return Poll::Ready(b"");
                }
                let heard = talk.as_mut().map(|talk| talk.poll(context, wire));
                match heard {
                    Some(Heard::Gone) => return Poll::Ready(b""),
                    Some(Heard::Something) => continue,
                    Some(Heard::Nothing) | None => {}
                }
                wire.ask(self.reception.unsent);
                return self
                    .late(context, wire, timer.as_mut())
                    .map(|begun| if begun { TIMEOUT } else { b"" });
            }
        })
        .await
    }

    fn late(
        &self,
        context: &mut Context<'_>,
        wire: &Wire,
        mut timer: Pin<&mut Sleep>,
    ) -> Poll<bool> {
        let Some((since, begun)) = wire.waiting() else {
            return Poll::Pending;
        };
        let bound = if begun {
            self.reception.head
        } else {
            self.reception.idle
        };
        let deadline: Instant = since + bound;
        if timer.deadline() != deadline {
            timer.as_mut().reset(deadline);
        }
        timer.poll(context).map(|()| begun)
    }
}

async fn written(stream: &TcpStream, mut rest: &[u8]) {
    while !rest.is_empty() && stream.writable().await.is_ok() {
        match stream.try_write(rest) {
            Err(error) if error.kind() == io::ErrorKind::WouldBlock => {}
            Err(_) | Ok(0) => return,
            Ok(length) => rest = rest.get(length..).unwrap_or_default(),
        }
    }
}

struct Held(Arc<Wire>);

impl Drop for Held {
    fn drop(&mut self) {
        self.0.abandon();
    }
}

enum Heard {
    Nothing,
    Something,
    Gone,
}

struct Talk {
    said: heard::UnboundedReceiver<Said>,
    pump: Option<Pin<Box<dyn Future<Output = bool> + Send>>>,
}

impl Talk {
    fn new(fresh: Fresh, post: Post, held: u64) -> Self {
        Self {
            said: fresh.said,
            pump: Some(Box::pin(pump(fresh.id, fresh.body, fresh.tap, post, held))),
        }
    }

    fn poll(&mut self, context: &mut Context<'_>, wire: &Arc<Wire>) -> Heard {
        let pumped = self.pump.as_mut().map(|pump| pump.as_mut().poll(context));
        if let Some(Poll::Ready(whole)) = pumped {
            self.pump = None;
            wire.received(whole);
        }
        if self.pump.is_none() && wire.poll_left(context).is_ready() {
            return Heard::Gone;
        }
        match self.said.poll_recv(context) {
            Poll::Ready(Some(said)) => {
                wire.hear(said);
                Heard::Something
            }
            Poll::Ready(None) => Heard::Gone,
            Poll::Pending if matches!(pumped, Some(Poll::Ready(_))) => Heard::Something,
            Poll::Pending => Heard::Nothing,
        }
    }
}

async fn frame(body: &mut Incoming) -> Option<Result<Vec<u8>, String>> {
    let read = poll_fn(|context| Pin::new(&mut *body).poll_frame(context)).await?;
    Some(
        read.map(|frame| {
            frame
                .into_data()
                .map_or_else(|_| Vec::new(), |data| data.to_vec())
        })
        .map_err(|_| String::from(UNREAD)),
    )
}

async fn pump(id: u32, mut body: Incoming, tap: Arc<Tap>, post: Post, held: u64) -> bool {
    let send = |flow, outcome| post.post(Arrival::new(id, flow, outcome));
    let part = |piece: Piece| {
        tap.queued();
        send(Flow::Part, Ok(piece.delivery()));
    };
    let mut splitter = Splitter::default();
    while let Some(read) = tap.until(frame(&mut body)).await {
        match read {
            Some(Ok(bytes)) => {
                if !bytes.is_empty() && tap.below(held).await.is_none() {
                    break;
                }
                tap.arrived(bytes.len());
                splitter.push(&bytes).into_iter().for_each(part);
            }
            Some(Err(message)) => {
                tap.fail();
                send(Flow::Ended, Err(message));
                return false;
            }
            None => {
                splitter.finish().into_iter().for_each(part);
                send(Flow::Ended, Ok(ended()));
                return true;
            }
        }
    }
    loop {
        match frame(&mut body).await {
            Some(Ok(_)) => {}
            Some(Err(_)) => return false,
            None => return true,
        }
    }
}

#[cfg(test)]
mod tests {
    use std::{
        cell::Cell,
        io::{self, Read, Write},
        net::{Shutdown, SocketAddr, TcpListener as Plain, TcpStream as Client},
        pin::{Pin, pin},
        sync::{Arc, Mutex, mpsc},
        task::Poll,
        thread,
        time::Duration,
    };

    use hyper::{StatusCode, header::HeaderMap, rt::Write as _};
    use rustix::{io::Errno, net::sockopt::set_socket_linger};
    use serde_json::{Value, json};
    use tokio::{
        net::{TcpListener, TcpStream},
        runtime::Builder,
        sync::{Semaphore, watch},
        task::{JoinHandle, yield_now},
        time::timeout,
    };

    use super::{
        Door, Io, Network, Phase, Porter, Reception, UNPARSED, UNREAD, Wire, admitted, ended,
        poll_fn, written,
    };
    use crate::{
        Clock, Delivery, Identity, Stopping,
        chunk::{CHUNK_BOUND, HELD_CHUNKS},
        exchange::{Accepted, Form, HEAD_BOUND, Opening, Place, Said},
        flow::{Arrival, Flow},
        gzip::{PRESSED_BOUND, noise},
        perform::Post,
        stop::{Stop, refused_while_stopping},
    };

    const PATIENCE: Duration = Duration::from_secs(60);

    struct Still;

    impl Clock for Still {
        fn now(&self) -> Duration {
            Duration::ZERO
        }
    }

    fn run<T>(future: impl Future<Output = T>) -> T {
        Builder::new_current_thread()
            .enable_all()
            .build()
            .expect("a runtime")
            .block_on(future)
    }

    fn told(arrivals: &mpsc::Receiver<Option<Arrival>>) -> Result<Value, String> {
        arrivals
            .recv_timeout(PATIENCE)
            .expect("an arrival")
            .expect("not the end")
            .completion
            .outcome
            .map(|delivery| delivery.value)
    }

    fn porter(post: Post, phase: watch::Receiver<Phase>) -> Porter {
        let (living, _) = mpsc::channel();
        Porter {
            id: 1,
            reception: Reception {
                held: 1,
                ..Reception::default()
            },
            places: Arc::new(Semaphore::new(1)),
            guests: Arc::default(),
            post,
            phase,
            _living: living,
        }
    }

    fn place() -> Place {
        let places = Arc::new(Semaphore::new(1));
        Arc::new(places.try_acquire_owned().expect("a place"))
    }

    async fn wired(bytes: impl AsRef<[u8]>) -> (Client, Arc<Wire>) {
        let listener = Plain::bind("127.0.0.1:0").expect("a listener");
        let address = listener.local_addr().expect("its address");
        let mut client = Client::connect(address).expect("a connection");
        client.write_all(bytes.as_ref()).expect("it is sent");
        let (stream, _) = listener.accept().expect("the other end");
        stream.set_nonblocking(true).expect("it does not block");
        let stream = TcpStream::from_std(stream).expect("a stream");
        stream.readable().await.expect("bytes are waiting");
        (client, Arc::new(Wire::new(stream, place())))
    }

    async fn asked(arrivals: &mpsc::Receiver<Option<Arrival>>, flow: Flow) -> Arrival {
        loop {
            if let Ok(Some(arrival)) = arrivals.try_recv()
                && arrival.flow == flow
            {
                return arrival;
            }
            yield_now().await;
        }
    }

    async fn settle() {
        for _ in 0..1000 {
            yield_now().await;
        }
    }

    fn accepted(porter: &Porter, id: u32) -> Accepted {
        let mut accepting = porter.guests.accepting.lock().expect("the guests");
        accepting.remove(&id).expect("the request")
    }

    async fn conversing(
        porter: &Porter,
        arrivals: &mpsc::Receiver<Option<Arrival>>,
        wire: Arc<Wire>,
    ) -> (JoinHandle<&'static [u8]>, Accepted) {
        let serving = porter.clone();
        let conversing = tokio::spawn(async move { serving.converse(&wire).await });
        let request = asked(arrivals, Flow::Request).await;
        (conversing, accepted(porter, request.completion.id))
    }

    fn whole(length: u64) -> Said {
        Said::Began(Opening {
            status: StatusCode::OK,
            headers: HeaderMap::new(),
            size: 0,
            form: Form::Whole(length),
            gzip: false,
        })
    }

    fn streamed() -> Said {
        Said::Began(Opening {
            status: StatusCode::OK,
            headers: HeaderMap::new(),
            size: 0,
            form: Form::Streamed,
            gzip: false,
        })
    }

    #[test]
    fn a_place_is_kept_while_the_plugin_has_yet_to_take_a_request_whose_client_left() {
        let (post, arrivals) = Post::detached();
        let (_phase, watched) = watch::channel(Phase::Open);
        let porter = porter(post, watched);
        let places = Arc::clone(&porter.places);
        run(async {
            let listener = Plain::bind("127.0.0.1:0").expect("a listener");
            let address = listener.local_addr().expect("its address");
            let mut client = Client::connect(address).expect("a connection");
            let (stream, _) = listener.accept().expect("the other end");
            stream.set_nonblocking(true).expect("it does not block");
            let stream = TcpStream::from_std(stream).expect("a stream");
            let place = Arc::new(places.clone().try_acquire_owned().expect("a place"));
            let serving = porter.clone();
            let serving = tokio::spawn(async move { serving.serve(stream, place).await });
            client
                .write_all(b"GET / HTTP/1.1\r\nhost: a\r\n\r\n")
                .expect("it is sent");
            let request = asked(&arrivals, Flow::Request).await;
            drop(client);
            serving.await.expect("the connection ends");
            assert_eq!(places.available_permits(), 0);
            drop(accepted(&porter, request.completion.id));
            assert_eq!(places.available_permits(), 1);
        });
    }

    #[test]
    fn a_chunk_is_asked_for_only_while_what_is_not_yet_sent_is_under_its_bound() {
        let (post, arrivals) = Post::detached();
        let (_phase, watched) = watch::channel(Phase::Open);
        let mut porter = porter(post, watched);
        let bound = 3 * CHUNK_BOUND;
        porter.reception.unsent = bound;
        run(async {
            let (mut client, wire) = wired("GET / HTTP/1.1\r\nhost: a\r\n\r\n").await;
            let seen = Arc::clone(&wire);
            let (conversing, accepted) = conversing(&porter, &arrivals, wire).await;
            accepted.said.send(streamed()).expect("it is answered");
            asked(&arrivals, Flow::Next).await;
            loop {
                let bytes = vec![0; CHUNK_BOUND];
                let part = Said::Part { bytes, more: false };
                accepted.said.send(part).expect("a chunk is given");
                settle().await;
                assert!(seen.unsent() <= bound);
                if arrivals.try_recv().is_err() {
                    break;
                }
            }
            assert!(seen.unsent() > bound - CHUNK_BOUND);
            client.set_nonblocking(true).expect("it does not block");
            let mut read = vec![0; 65536];
            while arrivals.try_recv().is_err() {
                let _ = client.read(&mut read);
                yield_now().await;
            }
            assert!(seen.unsent() <= bound - CHUNK_BOUND);
            conversing.abort();
        });
    }

    #[test]
    fn what_compressing_made_stays_within_the_bound_while_the_client_reads_nothing() {
        let (post, arrivals) = Post::detached();
        let (_phase, watched) = watch::channel(Phase::Open);
        let porter = porter(post, watched);
        let bound = porter.reception.unsent;
        run(async {
            let (mut client, wire) = wired("GET / HTTP/1.1\r\nhost: a\r\n\r\n").await;
            let seen = Arc::clone(&wire);
            let (conversing, accepted) = conversing(&porter, &arrivals, wire).await;
            let begun = Said::Began(Opening {
                status: StatusCode::OK,
                headers: HeaderMap::new(),
                size: 0,
                form: Form::Whole(1 << 40),
                gzip: true,
            });
            accepted.said.send(begun).expect("it is answered");
            asked(&arrivals, Flow::Take).await;
            let piece = noise(CHUNK_BOUND);
            loop {
                let bytes = piece.clone();
                let part = Said::Part { bytes, more: true };
                accepted.said.send(part).expect("a piece is given");
                settle().await;
                assert!(seen.unsent() <= bound);
                if arrivals.try_recv().is_err() {
                    break;
                }
            }
            assert!(seen.unsent() > bound - PRESSED_BOUND);
            client.set_nonblocking(true).expect("it does not block");
            let mut read = vec![0; 65536];
            while arrivals.try_recv().is_err() {
                let _ = client.read(&mut read);
                yield_now().await;
            }
            assert!(seen.unsent() <= bound - PRESSED_BOUND);
            conversing.abort();
        });
    }

    #[test]
    fn a_body_is_read_only_while_what_the_plugin_has_not_taken_is_under_its_bound() {
        let (post, arrivals) = Post::detached();
        let (_phase, watched) = watch::channel(Phase::Open);
        let mut porter = porter(post, watched);
        let bound = 3 * CHUNK_BOUND;
        porter.reception.held = u64::try_from(bound).expect("a length");
        run(async {
            let (mut client, wire) =
                wired("POST / HTTP/1.1\r\nhost: a\r\ncontent-length: 1000000000\r\n\r\n").await;
            let (conversing, accepted) = conversing(&porter, &arrivals, wire).await;
            client.set_nonblocking(true).expect("it does not block");
            let given = || -> usize {
                let parts = arrivals.try_iter().flatten();
                let parts = parts.filter_map(|arrival| arrival.completion.outcome.ok());
                parts
                    .filter_map(|part| part.bytes)
                    .map(|bytes| bytes.len())
                    .sum()
            };
            let block = vec![b'x'; 65536];
            let mut held = 0;
            loop {
                let mut wrote = false;
                while client.write(&block).is_ok() {
                    wrote = true;
                }
                settle().await;
                held += given();
                if !wrote {
                    break;
                }
            }
            assert!((bound..bound + CHUNK_BOUND).contains(&held), "{held}");
            assert_eq!(given(), 0);
            let tap = accepted.tap.as_ref().expect("a body");
            tap.taken(u64::try_from(held).expect("a length"));
            asked(&arrivals, Flow::Part).await;
            conversing.abort();
        });
    }

    #[test]
    fn what_does_not_fit_the_answer_s_framing_ends_its_connection() {
        let part = |length, more| Said::Part {
            bytes: vec![b'x'; length],
            more,
        };
        for (begun, wrong) in [
            (whole(4), part(5, false)),
            (whole(4), part(3, false)),
            (whole(4), part(4, true)),
            (whole(4), Said::Ended),
            (whole(4), whole(4)),
            (streamed(), Said::Failed),
        ] {
            let (post, arrivals) = Post::detached();
            let (_phase, watched) = watch::channel(Phase::Open);
            let porter = porter(post, watched);
            run(async {
                let (mut client, wire) = wired("GET / HTTP/1.1\r\nhost: a\r\n\r\n").await;
                let (conversing, accepted) = conversing(&porter, &arrivals, wire).await;
                let flow = match &begun {
                    Said::Began(Opening {
                        form: Form::Whole(_),
                        ..
                    }) => Flow::Take,
                    _ => Flow::Next,
                };
                accepted.said.send(begun).expect("it is answered");
                asked(&arrivals, flow).await;
                accepted.said.send(wrong).expect("it is told");
                assert_eq!(conversing.await.expect("the connection ends"), b"");
                let mut answer = String::new();
                client.read_to_string(&mut answer).expect("what was sent");
                assert!(answer.ends_with("\r\n\r\n"), "{answer}");
            });
        }
    }

    #[test]
    fn an_answer_s_chunks_are_sent_to_their_end() {
        let (post, arrivals) = Post::detached();
        let (_phase, watched) = watch::channel(Phase::Open);
        let porter = porter(post, watched);
        run(async {
            let request = "GET / HTTP/1.1\r\nhost: a\r\nconnection: close\r\n\r\n";
            let (mut client, wire) = wired(request).await;
            let (conversing, accepted) = conversing(&porter, &arrivals, wire).await;
            accepted.said.send(streamed()).expect("it is answered");
            asked(&arrivals, Flow::Next).await;
            for chunk in ["", "ok"] {
                let bytes = chunk.as_bytes().to_vec();
                let part = Said::Part { bytes, more: false };
                accepted.said.send(part).expect("a chunk is given");
                asked(&arrivals, Flow::Next).await;
            }
            accepted.said.send(Said::Ended).expect("it ends");
            assert_eq!(conversing.await.expect("the connection ends"), b"");
            let mut answer = String::new();
            client.read_to_string(&mut answer).expect("the answer");
            assert!(answer.ends_with("\r\n\r\n2\r\nok\r\n0\r\n\r\n"), "{answer}");
        });
    }

    #[test]
    fn a_whole_answer_ends_with_its_last_piece() {
        let (post, arrivals) = Post::detached();
        let (_phase, watched) = watch::channel(Phase::Open);
        let porter = porter(post, watched);
        run(async {
            let request = "GET / HTTP/1.1\r\nhost: a\r\nconnection: close\r\n\r\n";
            let (mut client, wire) = wired(request).await;
            let (conversing, accepted) = conversing(&porter, &arrivals, wire).await;
            accepted.said.send(whole(3)).expect("it is answered");
            for (chunk, more) in [("ab", true), ("c", false)] {
                asked(&arrivals, Flow::Take).await;
                let bytes = chunk.as_bytes().to_vec();
                let part = Said::Part { bytes, more };
                accepted.said.send(part).expect("a piece is given");
            }
            assert_eq!(conversing.await.expect("the connection ends"), b"");
            let mut answer = String::new();
            client.read_to_string(&mut answer).expect("the answer");
            assert!(answer.contains("content-length: 3\r\n"), "{answer}");
            assert!(answer.ends_with("\r\n\r\nabc"), "{answer}");
        });
    }

    #[test]
    fn a_piece_is_asked_for_once_whatever_else_the_client_sends_meanwhile() {
        let (post, arrivals) = Post::detached();
        let (_phase, watched) = watch::channel(Phase::Open);
        let porter = porter(post, watched);
        run(async {
            let (mut client, wire) = wired("GET / HTTP/1.1\r\nhost: a\r\n\r\n").await;
            let (conversing, accepted) = conversing(&porter, &arrivals, wire).await;
            accepted.said.send(whole(4)).expect("it is answered");
            asked(&arrivals, Flow::Take).await;
            client.write_all(b"GET /next").expect("it is sent");
            settle().await;
            assert!(arrivals.try_recv().is_err());
            conversing.abort();
        });
    }

    #[test]
    fn a_reply_to_a_client_that_reset_its_connection_is_given_up() {
        run(async {
            let (client, wire) = wired("nonsense").await;
            set_socket_linger(&client, Some(Duration::ZERO)).expect("it resets");
            drop(client);
            written(wire.stream(), UNPARSED).await;
            written(wire.stream(), UNPARSED).await;
        });
    }

    #[test]
    fn a_reply_waits_for_a_client_that_reads_it_late() {
        const SIZE: usize = 32 * 1024 * 1024;
        run(async {
            let (mut client, wire) = wired("nonsense").await;
            let (read, told) = mpsc::channel::<()>();
            let reading = thread::spawn(move || {
                told.recv_timeout(PATIENCE).expect("the reply is begun");
                let mut reply = vec![0; SIZE];
                client.read_exact(&mut reply).expect("the reply");
                reply
            });
            let reply = vec![b'x'; SIZE];
            let mut writing = pin!(written(wire.stream(), &reply));
            let begun = poll_fn(|context| Poll::Ready(writing.as_mut().poll(context))).await;
            assert!(begun.is_pending());
            read.send(()).expect("the client is told");
            writing.await;
            assert!(reading.join().expect("it is read") == reply);
        });
    }

    #[test]
    fn line_ends_in_a_body_do_not_cut_it_into_more_deliveries() {
        const SIZE: usize = 65536;
        let (post, arrivals) = Post::detached();
        let (_phase, watched) = watch::channel(Phase::Open);
        let mut porter = porter(post, watched);
        porter.reception.held = Reception::default().held;
        run(async {
            let head = "POST / HTTP/1.1\r\nhost: a\r\ntransfer-encoding: chunked\r\n\r\n10000\r\n";
            let body = "\r\n".repeat(SIZE / 2);
            let (_client, wire) = wired(format!("{head}{body}\r\n0\r\n\r\n")).await;
            let (conversing, _accepted) = conversing(&porter, &arrivals, wire).await;
            let (mut deliveries, mut length) = (0, 0);
            while length < SIZE {
                let part = asked(&arrivals, Flow::Part).await;
                let part = part.completion.outcome.expect("a part");
                length += part.bytes.map_or(0, |bytes| bytes.len());
                deliveries += 1;
            }
            assert_eq!(length, SIZE);
            assert!(deliveries <= 32, "{deliveries}");
            conversing.abort();
        });
    }

    #[test]
    fn an_unread_body_that_just_fills_a_bound_is_known_to_have_arrived_whole() {
        let sized = format!(
            "content-length: {CHUNK_BOUND}\r\n\r\n{}",
            "x".repeat(CHUNK_BOUND)
        );
        let chunked = format!(
            "transfer-encoding: chunked\r\n\r\n{}0\r\na: b\r\n\r\n",
            "1\r\nx\r\n".repeat(HELD_CHUNKS)
        );
        for body in [sized, chunked] {
            let (post, arrivals) = Post::detached();
            let (_phase, watched) = watch::channel(Phase::Open);
            let mut porter = porter(post, watched);
            porter.reception.held = u64::try_from(CHUNK_BOUND).expect("a length");
            run(async {
                let next = "GET /next HTTP/1.1\r\nhost: a\r\n\r\n";
                let head = "POST / HTTP/1.1\r\nhost: a\r\n";
                let (_client, wire) = wired(format!("{head}{body}{next}")).await;
                let (conversing, accepted) = conversing(&porter, &arrivals, wire).await;
                let ended = timeout(PATIENCE, asked(&arrivals, Flow::Ended)).await;
                assert!(ended.expect("the end").completion.outcome.is_ok());
                accepted.said.send(empty()).expect("it is answered");
                let next = timeout(PATIENCE, asked(&arrivals, Flow::Request)).await;
                assert!(next.is_ok());
                conversing.abort();
            });
        }
    }

    #[test]
    fn a_body_of_tiny_chunks_is_read_only_while_few_enough_wait_for_the_plugin() {
        let (post, arrivals) = Post::detached();
        let (_phase, watched) = watch::channel(Phase::Open);
        let mut porter = porter(post, watched);
        porter.reception.held = Reception::default().held;
        run(async {
            let head = "POST / HTTP/1.1\r\nhost: a\r\ntransfer-encoding: chunked\r\n\r\n";
            let body = "1\r\nx\r\n".repeat(4 * HELD_CHUNKS);
            let (_client, wire) = wired(format!("{head}{body}")).await;
            let (conversing, accepted) = conversing(&porter, &arrivals, wire).await;
            let tap = accepted.tap.as_ref().expect("a body");
            for _ in 0..3 {
                for _ in 0..HELD_CHUNKS {
                    asked(&arrivals, Flow::Part).await;
                }
                settle().await;
                assert!(arrivals.try_recv().is_err());
                for _ in 0..HELD_CHUNKS {
                    tap.taken(1);
                }
            }
            conversing.abort();
        });
    }

    #[test]
    fn a_failure_before_anything_was_sent_is_status_500() {
        let (post, arrivals) = Post::detached();
        let (_phase, watched) = watch::channel(Phase::Open);
        let porter = porter(post, watched);
        run(async {
            let request = "GET / HTTP/1.1\r\nhost: a\r\nconnection: close\r\n\r\n";
            let (mut client, wire) = wired(request).await;
            let (conversing, accepted) = conversing(&porter, &arrivals, wire).await;
            accepted.said.send(Said::Failed).expect("it is told");
            assert_eq!(conversing.await.expect("the connection ends"), b"");
            let mut answer = String::new();
            client.read_to_string(&mut answer).expect("the answer");
            assert!(answer.starts_with("HTTP/1.1 500 "), "{answer}");
        });
    }

    #[test]
    fn a_body_ends_with_what_its_last_character_lacked_or_with_what_is_wrong_with_it() {
        for (rest, outcome) in [
            (b"1\r\n\xc3\r\n0\r\n\r\n".as_slice(), Ok(ended())),
            (b"nope\r\n".as_slice(), Err(String::from(UNREAD))),
        ] {
            let (post, arrivals) = Post::detached();
            let (_phase, watched) = watch::channel(Phase::Open);
            let mut porter = porter(post, watched);
            porter.reception.held = Reception::default().held;
            run(async {
                let head = b"POST / HTTP/1.1\r\nhost: a\r\ntransfer-encoding: chunked\r\n\r\n";
                let (_client, wire) = wired([head.as_slice(), rest].concat()).await;
                let (conversing, _accepted) = conversing(&porter, &arrivals, wire).await;
                let told = asked(&arrivals, Flow::Ended).await;
                assert_eq!(told.completion.outcome, outcome);
                conversing.abort();
            });
        }
    }

    #[test]
    fn a_chunk_that_was_not_asked_for_ends_its_connection() {
        let (post, arrivals) = Post::detached();
        let (_phase, watched) = watch::channel(Phase::Open);
        let porter = porter(post, watched);
        run(async {
            let (_client, wire) = wired("GET / HTTP/1.1\r\nhost: a\r\n\r\n").await;
            let (conversing, accepted) = conversing(&porter, &arrivals, wire).await;
            accepted.said.send(streamed()).expect("it is answered");
            asked(&arrivals, Flow::Next).await;
            for _ in 0..2 {
                let bytes = vec![b'x'];
                let part = Said::Part { bytes, more: true };
                accepted.said.send(part).expect("it is told");
            }
            assert_eq!(conversing.await.expect("the connection ends"), b"");
        });
    }

    fn empty() -> Said {
        Said::Began(Opening {
            status: StatusCode::OK,
            headers: HeaderMap::new(),
            size: 0,
            form: Form::Empty(None),
            gzip: false,
        })
    }

    #[test]
    fn a_client_that_stopped_sending_is_sent_nothing_of_an_answer_given_once_its_body_ended() {
        let whole_body = ("0\r\n\r\n", Ok(ended()));
        let cut_body = ("", Err(String::from(UNREAD)));
        for (answer, (rest, outcome)) in [
            (empty(), cut_body.clone()),
            (whole(3), cut_body),
            (empty(), whole_body.clone()),
            (whole(3), whole_body),
        ] {
            let ready: Arc<Mutex<Option<(Accepted, Said)>>> = Arc::default();
            let given = Arc::clone(&ready);
            let (post, arrivals) = Post::notifying(Arc::new(move || {
                if let Some((accepted, answer)) = ready.lock().expect("the answer").take() {
                    accepted.said.send(answer).expect("it is answered");
                }
            }));
            let (_phase, watched) = watch::channel(Phase::Open);
            let mut porter = porter(post, watched);
            porter.reception.held = Reception::default().held;
            run(async {
                let head = "POST / HTTP/1.1\r\nhost: a\r\ntransfer-encoding: chunked\r\n\r\n";
                let (mut client, wire) = wired(format!("{head}3\r\nabc\r\n")).await;
                let (conversing, accepted) = conversing(&porter, &arrivals, wire).await;
                asked(&arrivals, Flow::Part).await;
                *given.lock().expect("the answer") = Some((accepted, answer));
                client.write_all(rest.as_bytes()).expect("it is sent");
                client.shutdown(Shutdown::Write).expect("it stops sending");
                let ended = asked(&arrivals, Flow::Ended).await;
                assert_eq!(ended.completion.outcome, outcome);
                assert!(given.lock().expect("the answer").is_none());
                assert_eq!(conversing.await.expect("the connection ends"), b"");
                let mut sent = String::new();
                client.read_to_string(&mut sent).expect("the end");
                let over = asked(&arrivals, Flow::Over).await;
                let how = over.completion.outcome.expect("how it ended").value;
                assert_eq!((sent.as_str(), how), ("", json!(["over", "left"])));
            });
        }
    }

    #[test]
    fn a_client_that_left_before_its_answer_was_taken_up_is_sent_nothing_of_it() {
        let bodied = "POST / HTTP/1.1\r\nhost: a\r\ncontent-length: 3\r\n\r\nabc";
        let bare = "POST / HTTP/1.1\r\nhost: a\r\ncontent-length: 0\r\n\r\n";
        for (request, last, answer) in [
            (bodied, Flow::Ended, empty()),
            (bodied, Flow::Ended, whole(3)),
            (bare, Flow::Request, empty()),
            (bare, Flow::Request, whole(3)),
        ] {
            let (post, arrivals) = Post::detached();
            let (_phase, watched) = watch::channel(Phase::Open);
            let mut porter = porter(post, watched);
            porter.reception.held = Reception::default().held;
            run(async {
                let (mut client, wire) = wired(request).await;
                let mut conversing = Box::pin(porter.converse(&wire));
                let mut told = pin!(asked(&arrivals, last));
                let told = poll_fn(|context| {
                    assert!(conversing.as_mut().poll(context).is_pending());
                    told.as_mut().poll(context)
                });
                let accepted = accepted(&porter, told.await.completion.id);
                client.shutdown(Shutdown::Write).expect("it stops sending");
                wire.stream().readable().await.expect("its end is noticed");
                accepted.said.send(answer).expect("it is answered");
                assert_eq!(conversing.await, b"");
                drop(wire);
                let mut sent = String::new();
                client.read_to_string(&mut sent).expect("the end");
                let over = asked(&arrivals, Flow::Over).await;
                let how = over.completion.outcome.expect("how it ended").value;
                assert_eq!((sent.as_str(), how), ("", json!(["over", "left"])));
            });
        }
    }

    #[test]
    fn a_client_that_left_after_a_whole_body_leaves_all_of_it_to_the_plugin() {
        let head = "POST / HTTP/1.1\r\nhost: a\r\n";
        let sized = "content-length: 9\r\n\r\nabcdefghi";
        let chunked =
            "transfer-encoding: chunked\r\n\r\n3\r\nabc\r\n3\r\ndef\r\n3\r\nghi\r\n0\r\n\r\n";
        for (body, parts) in [
            (sized, ["abcdefghi"].as_slice()),
            (chunked, ["abc", "def", "ghi"].as_slice()),
        ] {
            let (post, arrivals) = Post::detached();
            let (_phase, watched) = watch::channel(Phase::Open);
            let mut porter = porter(post, watched);
            porter.reception.held = Reception::default().held;
            run(async {
                let (client, wire) = wired(format!("{head}{body}")).await;
                client.shutdown(Shutdown::Write).expect("it stops sending");
                assert_eq!(porter.converse(&wire).await, b"");
            });
            let told: Vec<_> = arrivals
                .try_iter()
                .flatten()
                .map(|arrival| (arrival.flow, arrival.completion.outcome))
                .skip_while(|(flow, _)| *flow == Flow::Request)
                .collect();
            let mut expected: Vec<_> = parts
                .iter()
                .map(|part| {
                    let bytes = Some(part.as_bytes().to_vec());
                    let value = json!({ "text": part });
                    (Flow::Part, Ok(Delivery { value, bytes }))
                })
                .collect();
            expected.push((Flow::Ended, Ok(ended())));
            let left = Delivery::value(json!(["over", "left"]));
            expected.push((Flow::Over, Ok(left)));
            assert_eq!(told, expected);
        }
    }

    #[test]
    fn a_client_that_left_behind_as_much_as_is_read_ahead_is_sent_its_answer() {
        let (post, arrivals) = Post::detached();
        let (_phase, watched) = watch::channel(Phase::Open);
        let porter = porter(post, watched);
        run(async {
            let request = "GET / HTTP/1.1\r\nhost: a\r\nconnection: close\r\n\r\n";
            let further = "x".repeat(HEAD_BOUND);
            let (mut client, wire) = wired(format!("{request}{further}")).await;
            client.shutdown(Shutdown::Write).expect("it stops sending");
            let mut conversing = Box::pin(porter.converse(&wire));
            while wire.stream().peek(&mut [0]).await.expect("what is left") > 0 {
                let polled = poll_fn(|context| Poll::Ready(conversing.as_mut().poll(context)));
                assert!(polled.await.is_pending());
            }
            let request = asked(&arrivals, Flow::Request).await;
            let accepted = accepted(&porter, request.completion.id);
            accepted.said.send(empty()).expect("it is answered");
            assert_eq!(conversing.await, b"");
            drop(wire);
            let mut sent = String::new();
            client.read_to_string(&mut sent).expect("the answer");
            assert!(sent.starts_with("HTTP/1.1 200 OK\r\n"), "{sent}");
            let over = asked(&arrivals, Flow::Over).await;
            let how = over.completion.outcome.expect("how it ended").value;
            assert_eq!(how, json!(["over", "sent"]));
        });
    }

    #[test]
    fn a_connection_waiting_for_a_place_does_not_keep_its_listener_open() {
        let (post, arrivals) = Post::detached();
        let (phase, watched) = watch::channel(Phase::Open);
        let porter = porter(post, watched);
        let ended = run(async {
            let listener = TcpListener::bind("127.0.0.1:0").await.expect("a listener");
            let address = listener.local_addr().expect("its address");
            let mut client = Client::connect(address).expect("a connection");
            client
                .write_all(b"GET / HTTP/1.1\r\nhost: a\r\n\r\n")
                .expect("it is sent");
            let admitting = tokio::spawn(async move { porter.admit(&listener).await });
            asked(&arrivals, Flow::Request).await;
            let _waiting = Client::connect(address).expect("another connection");
            settle().await;
            phase.send_replace(Phase::Closed);
            admitting.await.expect("the listener ends")
        });
        assert_eq!(ended, json!(["closed"]));
    }

    #[test]
    fn a_connection_whose_request_the_plugin_may_not_have_is_closed() {
        let (post, arrivals) = Post::detached();
        let (_phase, watched) = watch::channel(Phase::Open);
        let porter = porter(post, watched);
        let reply = run(async {
            let (_client, wire) = wired("GET / HTTP/1.1\r\nhost: a\r\n\r\n").await;
            let serving = porter.clone();
            let conversing = tokio::spawn(async move { serving.converse(&wire).await });
            let request = asked(&arrivals, Flow::Request).await;
            drop(accepted(&porter, request.completion.id));
            conversing.await.expect("the connection ends")
        });
        assert_eq!(reply, b"");
    }

    #[test]
    fn a_body_the_plugin_left_is_read_to_its_end_before_the_next_request() {
        let next = "GET /next HTTP/1.1\r\nhost: a\r\n\r\n";
        let chunks = "2\r\nab\r\n".repeat(3);
        for (rest, whole) in [("0\r\n\r\n", true), ("nope\r\n", false)] {
            let (post, arrivals) = Post::detached();
            let (_phase, watched) = watch::channel(Phase::Open);
            let porter = porter(post, watched);
            run(async {
                let (mut client, wire) = wired(&format!(
                    "POST / HTTP/1.1\r\nhost: a\r\ntransfer-encoding: chunked\r\n\r\n{chunks}{rest}{next}"
                ))
                .await;
                let (conversing, accepted) = conversing(&porter, &arrivals, wire).await;
                asked(&arrivals, Flow::Part).await;
                accepted.tap.as_ref().expect("a body").cancel();
                settle().await;
                accepted.said.send(empty()).expect("it is answered");
                if whole {
                    asked(&arrivals, Flow::Request).await;
                    conversing.abort();
                } else {
                    assert_eq!(conversing.await.expect("the connection ends"), b"");
                    let mut answer = [0; 15];
                    client.read_exact(&mut answer).expect("the answer");
                    assert_eq!(&answer, b"HTTP/1.1 200 OK");
                }
            });
        }
    }

    #[test]
    fn bytes_are_written_with_or_without_gathering() {
        run(async {
            let (mut client, wire) = wired("x").await;
            let mut io = Io(wire);
            let written = poll_fn(|context| Pin::new(&mut io).poll_write(context, b"ok")).await;
            assert_eq!(written.expect("it is written"), 2);
            let mut read = [0; 2];
            client.read_exact(&mut read).expect("the bytes");
            assert_eq!(&read, b"ok");
        });
    }

    #[test]
    fn a_connection_that_could_not_be_accepted_does_not_end_the_listener() {
        let tries = Cell::new(0);
        let accepted = run(admitted(|| {
            tries.set(tries.get() + 1);
            let turn = tries.get();
            async move {
                match turn {
                    1 => Err(Errno::MFILE.into()),
                    2 => Err(Errno::CONNABORTED.into()),
                    _ => Ok(turn),
                }
            }
        }));
        assert_eq!(accepted.expect("accepted at last"), 3);
        let broken = run(admitted(|| async {
            Err::<(), io::Error>(Errno::BADF.into())
        }));
        assert_eq!(
            broken.expect_err("the socket is gone").raw_os_error(),
            Some(Errno::BADF.raw_os_error())
        );
    }

    #[test]
    fn a_listening_socket_that_fails_says_so() {
        let (post, _arrivals) = Post::detached();
        let (_phase, watched) = watch::channel(Phase::Open);
        let porter = porter(post, watched);
        let failed = run(async {
            let plain = Plain::bind("127.0.0.1:0").expect("a listener");
            plain.set_nonblocking(true).expect("it does not block");
            let shut = plain.try_clone().expect("a second handle");
            let listener = TcpListener::from_std(plain).expect("a listener");
            rustix::net::shutdown(&shut, rustix::net::Shutdown::Both).expect("it shuts down");
            porter.admit(&listener).await
        });
        assert_eq!(
            failed,
            json!([
                "failed",
                format!(
                    "the listening socket failed: {}",
                    io::Error::from(Errno::INVAL)
                )
            ])
        );
    }

    #[test]
    fn a_stop_asked_for_before_the_address_is_bound_leaves_it_unbound() {
        let network = Network::new(Reception::default());
        let stopping = Arc::new(Stopping::new(Arc::new(Still), Box::new(|_| ())));
        stopping.quit(None);
        let stop = Stop {
            stopping,
            identity: Identity::default(),
        };
        let (post, arrivals) = Post::detached();
        let address = "127.0.0.1:0".parse().expect("an address");
        let door =
            Door::open(&network, 7, address, Arc::default(), post, Some(&stop)).expect("a door");
        assert_eq!(told(&arrivals), Err(refused_while_stopping("tx.listen")));
        door.close();
    }

    #[test]
    fn an_address_is_free_once_its_door_is_closed_or_ended() {
        let network = Network::new(Reception::default());
        let open = |address| {
            let (post, arrivals) = Post::detached();
            let door =
                Door::open(&network, 7, address, Arc::default(), post, None).expect("a door");
            (door, arrivals)
        };
        let (door, arrivals) = open("127.0.0.1:0".parse().expect("an address"));
        let bound = told(&arrivals).expect("it is bound");
        assert_eq!(bound[0], json!(7));
        let address: SocketAddr = bound[1]
            .as_str()
            .and_then(|address| address.parse().ok())
            .expect("the address");
        let (_second, refused) = open(address);
        assert_eq!(
            told(&refused),
            Err(format!(
                "tx.listen failed: {address} cannot be used: {}",
                io::Error::from(Errno::ADDRINUSE)
            ))
        );
        assert!(!door.finished());
        door.close();
        let (again, arrivals) = open(address);
        assert_eq!(told(&arrivals), Ok(json!([7, address.to_string()])));
        again.end();
        assert!(again.finished());
        let (_last, arrivals) = open(address);
        assert_eq!(told(&arrivals), Ok(json!([7, address.to_string()])));
    }
}
