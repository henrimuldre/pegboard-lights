//! The window and service exchange one JSON object per line over a Unix socket.

use crate::color::Rgb;
use crate::config::{Config, Scene, Settings};
use serde::{Deserialize, Serialize};
use std::io::{self, BufRead, BufReader, Write};
use std::os::unix::net::{UnixListener, UnixStream};
use std::path::PathBuf;
use std::sync::Arc;
use std::thread;
use std::time::Duration;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Request {
    GetState,
    SetPower(bool),
    SetBrightness(u8),
    PlayScene(u32),
    SetColor(Rgb),
    /// Creates a scene if its ID is 0, otherwise replaces the matching scene.
    SaveScene(Scene),
    DeleteScene(u32),
    SetSettings(Settings),
    ReleaseToDock,
    Quit,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct DockInfo {
    pub model: String,
    pub firmware: String,
    pub zones: usize,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct State {
    pub connected: bool,
    pub dock: Option<DockInfo>,
    pub config: Config,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub enum Response {
    State(Box<State>),
    Err(String),
}

pub fn socket_path() -> PathBuf {
    let dir = std::env::var_os("XDG_RUNTIME_DIR").map(PathBuf::from).unwrap_or_else(std::env::temp_dir);
    dir.join("pegboard-lights.sock")
}

pub struct Client {
    reader: BufReader<UnixStream>,
    writer: UnixStream,
}

impl Client {
    pub fn connect() -> io::Result<Client> {
        Self::from_stream(UnixStream::connect(socket_path())?)
    }

    pub fn from_stream(stream: UnixStream) -> io::Result<Client> {
        stream.set_read_timeout(Some(Duration::from_secs(2)))?;
        Ok(Client { reader: BufReader::new(stream.try_clone()?), writer: stream })
    }

    pub fn call(&mut self, req: &Request) -> io::Result<Response> {
        let mut line = serde_json::to_string(req)?;
        line.push('\n');
        self.writer.write_all(line.as_bytes())?;
        let mut reply = String::new();
        if self.reader.read_line(&mut reply)? == 0 {
            return Err(io::Error::new(io::ErrorKind::UnexpectedEof, "service closed the connection"));
        }
        Ok(serde_json::from_str(&reply)?)
    }
}

pub type Handler = Arc<dyn Fn(Request) -> Response + Send + Sync>;

pub fn serve_connection(stream: UnixStream, handler: Handler) {
    let Ok(read_half) = stream.try_clone() else { return };
    let mut writer = stream;
    for line in BufReader::new(read_half).lines() {
        let Ok(line) = line else { return };
        let resp = match serde_json::from_str::<Request>(&line) {
            Ok(req) => handler(req),
            Err(e) => Response::Err(format!("bad request: {e}")),
        };
        let Ok(mut out) = serde_json::to_string(&resp) else { return };
        out.push('\n');
        if writer.write_all(out.as_bytes()).is_err() {
            return;
        }
    }
}

pub fn serve(listener: UnixListener, handler: Handler) {
    for stream in listener.incoming().flatten() {
        let h = handler.clone();
        thread::spawn(move || serve_connection(stream, h));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn round_trip_over_socketpair() {
        let (a, b) = UnixStream::pair().unwrap();
        let handler: Handler = Arc::new(|req| match req {
            Request::SetBrightness(v) => {
                let mut config = Config::default();
                config.brightness = v;
                Response::State(Box::new(State { connected: true, dock: None, config }))
            }
            other => Response::Err(format!("{other:?}")),
        });
        thread::spawn(move || serve_connection(b, handler));
        let mut c = Client::from_stream(a).unwrap();
        match c.call(&Request::SetBrightness(42)).unwrap() {
            Response::State(s) => assert_eq!(s.config.brightness, 42),
            r => panic!("{r:?}"),
        }
        assert_eq!(c.call(&Request::Quit).unwrap(), Response::Err("Quit".into()));
    }
}
