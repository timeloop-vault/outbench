//! The launcher behind its named pipe: one connection for as long as it works.
//!
//! A thread owns the connection, because blocking pipe I/O has no time limit of its own. A call
//! that takes too long cancels that thread's I/O, which closes the connection, and the launcher
//! then ends the job.

use std::fs::{File, OpenOptions};
use std::io::{self, BufReader, Write as _};
use std::os::windows::fs::OpenOptionsExt as _;
use std::sync::mpsc::{self, Receiver, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};

use proto::{JobId, Request, Response, ScriptName};
use windows_sys::Win32::Foundation::ERROR_PIPE_BUSY;
use windows_sys::Win32::Storage::FileSystem::SECURITY_IDENTIFICATION;

use super::handle;
use crate::launcher::{Launcher, LauncherError, Shot, Status, Stopped};
use crate::log::{Log, clip};

/// Read data, write data, read attributes, `READ_CONTROL` and `SYNCHRONIZE`. Not
/// `GENERIC_WRITE`: that includes create-instance, which the pipe's access list withholds.
const PIPE_ACCESS: u32 = 0x0012_0083;
const CONNECT_LIMIT: Duration = Duration::from_secs(30);
const CONNECT_PAUSE: Duration = Duration::from_millis(200);
const REQUEST_LIMIT: Duration = Duration::from_secs(30);
/// The launcher may wait for a logoff.
const STOP_LIMIT: Duration = Duration::from_secs(180);
/// How often, 10 ms apart, a cancel is tried before a stuck thread is given up.
const CANCEL_TRIES: u32 = 500;

type Reply = Result<Response, String>;

struct Connection {
    /// `None` only while dropping.
    requests: Option<Sender<Vec<u8>>>,
    replies: Receiver<Reply>,
    thread: JoinHandle<()>,
}

impl Drop for Connection {
    fn drop(&mut self) {
        // Ends a thread that waits for a request.
        self.requests = None;
        // A thread in I/O needs a cancel. One that had not reached the I/O yet needs another.
        for _ in 0..CANCEL_TRIES {
            if self.thread.is_finished() {
                return;
            }
            handle::cancel_io(&self.thread);
            thread::sleep(Duration::from_millis(10));
        }
    }
}

impl Connection {
    fn new(pipe: File) -> io::Result<Self> {
        let (requests, incoming) = mpsc::channel();
        let (outgoing, replies) = mpsc::channel();
        let thread = thread::Builder::new()
            .name("launcher-pipe".into())
            .spawn(move || carry(pipe, &incoming, &outgoing))?;
        Ok(Self {
            requests: Some(requests),
            replies,
            thread,
        })
    }

    fn exchange(&self, line: Vec<u8>, limit: Duration) -> Reply {
        let gone = || "the connection is closed".to_owned();
        self.requests
            .as_ref()
            .ok_or_else(gone)?
            .send(line)
            .map_err(|_| gone())?;
        self.replies
            .recv_timeout(limit)
            .map_err(|error| format!("no reply: {error}"))?
    }
}

/// The thread of one connection. It ends on the first failure, which closes the pipe.
fn carry(pipe: File, requests: &Receiver<Vec<u8>>, replies: &Sender<Reply>) {
    let mut pipe = BufReader::new(pipe);
    for line in requests {
        let reply = pipe
            .get_mut()
            .write_all(&line)
            .map_err(|error| format!("cannot send: {error}"))
            .and_then(|()| match proto::read::<Response>(&mut pipe) {
                Ok(Some(response)) => Ok(response),
                Ok(None) => Err("the launcher closed the pipe".into()),
                Err(error) => Err(format!("bad reply: {error}")),
            });
        let failed = reply.is_err();
        if replies.send(reply).is_err() || failed {
            break;
        }
    }
}

/// Opens the pipe, waiting a while for one that is busy or not there yet, and checks who owns it
/// before anything is sent: any program can create a pipe of this name before the launcher does.
fn connect() -> Result<Connection, String> {
    let deadline = Instant::now() + CONNECT_LIMIT;
    let pipe = loop {
        let opened = OpenOptions::new()
            .access_mode(PIPE_ACCESS)
            .share_mode(0)
            // The server may identify this process, not act as it. The standard library adds
            // `SECURITY_SQOS_PRESENT`.
            .security_qos_flags(SECURITY_IDENTIFICATION)
            .open(proto::PIPE_NAME);
        match opened {
            Ok(pipe) => break pipe,
            Err(error) => {
                let busy = error.raw_os_error() == Some(ERROR_PIPE_BUSY.cast_signed());
                if !(busy || error.kind() == io::ErrorKind::NotFound) || Instant::now() >= deadline
                {
                    return Err(format!("cannot open the pipe: {error}"));
                }
                thread::sleep(CONNECT_PAUSE);
            }
        }
    };
    match handle::owned_by_system(&pipe) {
        Ok(true) => {}
        Ok(false) => return Err("the pipe is not owned by LocalSystem; nothing was sent".into()),
        Err(error) => return Err(format!("cannot read the pipe's owner: {error}")),
    }
    Connection::new(pipe).map_err(|error| format!("cannot start the pipe thread: {error}"))
}

pub struct PipeLauncher {
    log: Arc<Log>,
    connection: Mutex<Option<Connection>>,
}

impl PipeLauncher {
    pub fn new(log: Arc<Log>) -> Self {
        Self {
            log,
            connection: Mutex::new(None),
        }
    }

    fn lost(&self, reason: String) -> LauncherError {
        self.log
            .line(format_args!("launcher lost: {}", clip(&reason)));
        LauncherError::Lost(reason)
    }

    /// One request and its reply. `expected` picks the value out of the right kind of reply; any
    /// other kind loses the connection.
    fn call<T>(
        &self,
        request: &Request,
        limit: Duration,
        expected: impl FnOnce(Response) -> Option<T>,
    ) -> Result<T, LauncherError> {
        let line = proto::encode(request)
            .map_err(|error| LauncherError::Refused(format!("cannot encode: {error}")))?;
        let mut slot = self
            .connection
            .lock()
            .unwrap_or_else(PoisonError::into_inner);
        // Taken out, so that every early return drops and so closes it.
        let connection = match slot.take() {
            Some(connection) => connection,
            None => connect().map_err(|reason| self.lost(reason))?,
        };
        match connection.exchange(line, limit) {
            Ok(Response::Error { message }) => {
                *slot = Some(connection);
                Err(LauncherError::Refused(clip(&message)))
            }
            Ok(response) => {
                let value = expected(response)
                    .ok_or_else(|| self.lost("a reply of the wrong kind".into()))?;
                *slot = Some(connection);
                Ok(value)
            }
            Err(reason) => Err(self.lost(reason)),
        }
    }
}

impl Launcher for PipeLauncher {
    fn start(&self, job_id: &JobId, script: &ScriptName) -> Result<u32, LauncherError> {
        let request = Request::Start {
            job_id: job_id.clone(),
            script: script.clone(),
        };
        self.call(&request, REQUEST_LIMIT, |response| match response {
            Response::Started { pid } => Some(pid),
            _ => None,
        })
    }

    fn stop(&self, job_id: &JobId) -> Result<Stopped, LauncherError> {
        let request = Request::Stop {
            job_id: job_id.clone(),
        };
        self.call(&request, STOP_LIMIT, |response| match response {
            Response::Stopped {
                exit_code,
                job_processes_ended,
                after_job,
            } => Some(Stopped {
                exit_code,
                job_processes_ended,
                after_job,
            }),
            _ => None,
        })
    }

    fn status(&self, job_id: &JobId) -> Result<Status, LauncherError> {
        let request = Request::Status {
            job_id: job_id.clone(),
        };
        self.call(&request, REQUEST_LIMIT, |response| match response {
            Response::Running { active_processes } => Some(Status::Running { active_processes }),
            Response::Exited { exit_code } => Some(Status::Exited { exit_code }),
            _ => None,
        })
    }

    fn screenshot(&self, job_id: &JobId) -> Result<Shot, LauncherError> {
        let request = Request::Screenshot {
            job_id: job_id.clone(),
        };
        self.call(&request, REQUEST_LIMIT, |response| match response {
            Response::Shot {
                file_name,
                width,
                height,
            } => Some(Shot {
                file_name,
                width,
                height,
            }),
            _ => None,
        })
    }
}
