//! One connection: read a request, check the caller once, answer, repeat.

use std::io::{BufReader, Read, Write};

use proto::{CodecError, Request, Response};

use crate::host::JobHost;
use crate::logging::{Log, untrusted};

/// Serves one connection until it ends, then tells the host that the caller is gone.
///
/// `authorize` runs once, after the first complete request has been read and before anything is
/// done with it. When it returns `false` nothing is answered. The caller of this function closes
/// the connection.
pub fn serve<S: Read + Write>(
    stream: &mut S,
    authorize: impl FnOnce(&S) -> bool,
    host: &mut dyn JobHost,
    log: &Log,
) {
    if let Err(error) = exchange(stream, authorize, host, log) {
        // A decode error quotes the text it refused.
        let detail = untrusted(&format!("{:#}", anyhow::Error::new(error)));
        log.line(&format!("connection ended on an error: {detail}"));
    }
    host.caller_gone();
}

fn exchange<S: Read + Write>(
    stream: &mut S,
    authorize: impl FnOnce(&S) -> bool,
    host: &mut dyn JobHost,
    log: &Log,
) -> Result<(), CodecError> {
    let mut reader = BufReader::new(stream);
    let mut authorize = Some(authorize);
    while let Some(request) = proto::read::<Request>(&mut reader)? {
        if let Some(authorize) = authorize.take()
            && !authorize(reader.get_ref())
        {
            return Ok(());
        }
        // The ids in a request have passed their checks in `proto`.
        log.line(&format!("request {}", untrusted(&format!("{request:?}"))));
        let response = dispatch(&request, host);
        let line = proto::encode(&response)?;
        let writer = reader.get_mut();
        writer.write_all(&line)?;
        writer.flush()?;
    }
    Ok(())
}

fn dispatch(request: &Request, host: &mut dyn JobHost) -> Response {
    match request {
        Request::Start { job_id, script } => host.start(job_id, script),
        Request::Stop { job_id } => host.stop(job_id),
        Request::Status { job_id } => host.status(job_id),
        Request::Screenshot { job_id } => host.screenshot(job_id),
    }
}

#[cfg(test)]
mod tests {
    use std::io::{self, Cursor};

    use proto::{JobId, MAX_LINE_LEN, ScriptName};

    use super::*;
    use crate::host::StubHost;

    struct Duplex {
        input: Cursor<Vec<u8>>,
        output: Vec<u8>,
    }

    impl Read for Duplex {
        fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
            self.input.read(buffer)
        }
    }

    impl Write for Duplex {
        fn write(&mut self, buffer: &[u8]) -> io::Result<usize> {
            self.output.write(buffer)
        }

        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }

    #[derive(Default)]
    struct Counting {
        inner: StubHost,
        requests: usize,
        gone: usize,
    }

    impl JobHost for Counting {
        fn start(&mut self, job_id: &JobId, script: &ScriptName) -> Response {
            self.requests += 1;
            self.inner.start(job_id, script)
        }

        fn stop(&mut self, job_id: &JobId) -> Response {
            self.requests += 1;
            self.inner.stop(job_id)
        }

        fn status(&mut self, job_id: &JobId) -> Response {
            self.requests += 1;
            self.inner.status(job_id)
        }

        fn screenshot(&mut self, job_id: &JobId) -> Response {
            self.requests += 1;
            self.inner.screenshot(job_id)
        }

        fn caller_gone(&mut self) {
            self.gone += 1;
        }
    }

    const STATUS: &str = "{\"type\":\"status\",\"job_id\":\"abcd1234\"}\n";

    fn run(input: impl Into<Vec<u8>>, allowed: bool) -> (Counting, Vec<u8>, usize) {
        let mut stream = Duplex {
            input: Cursor::new(input.into()),
            output: Vec::new(),
        };
        let mut host = Counting::default();
        let mut checks = 0;
        let authorize = |_: &Duplex| {
            checks += 1;
            allowed
        };
        serve(&mut stream, authorize, &mut host, &Log::discard());
        (host, stream.output, checks)
    }

    fn answers(output: &[u8]) -> Vec<Response> {
        let mut reader = output;
        std::iter::from_fn(|| proto::read(&mut reader).unwrap()).collect()
    }

    #[test]
    fn every_request_gets_one_answer_and_one_check_is_made() {
        let input = concat!(
            "{\"type\":\"start\",\"job_id\":\"abcd1234\",\"script\":\"a.txt\"}\n",
            "{\"type\":\"stop\",\"job_id\":\"abcd1234\"}\n",
            "{\"type\":\"status\",\"job_id\":\"abcd1234\"}\n",
            "{\"type\":\"screenshot\",\"job_id\":\"abcd1234\"}\n",
        );
        let (host, output, checks) = run(input, true);
        assert_eq!((host.requests, host.gone, checks), (4, 1, 1));
        let not_built = Response::Error {
            message: "not built".to_owned(),
        };
        assert_eq!(answers(&output), vec![not_built; 4]);
    }

    #[test]
    fn a_refused_caller_gets_nothing() {
        let (host, output, checks) = run(STATUS.repeat(2), false);
        assert_eq!((host.requests, host.gone, checks), (0, 1, 1));
        assert_eq!(output, b"");
    }

    #[test]
    fn bad_input_ends_the_connection() {
        let long = vec![b'a'; MAX_LINE_LEN * 3];
        for bad in [long, b"garbage\n".to_vec(), b"{\"type\"".to_vec()] {
            let mut input = bad;
            input.extend_from_slice(STATUS.as_bytes());
            let (host, output, checks) = run(input, true);
            assert_eq!((host.requests, host.gone, checks), (0, 1, 0));
            assert_eq!(output, b"");
        }
        let (host, output, _) = run(format!("{STATUS}garbage\n{STATUS}"), true);
        assert_eq!((host.requests, host.gone), (1, 1));
        assert_eq!(answers(&output).len(), 1);
    }

    #[test]
    fn an_empty_connection_still_reports_the_caller_gone() {
        let (host, output, checks) = run("", true);
        assert_eq!((host.requests, host.gone, checks), (0, 1, 0));
        assert_eq!(output, b"");
    }
}
