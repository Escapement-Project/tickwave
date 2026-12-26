//! The question and the answer as they cross the socket: a line each, held to a size and a time.

use std::io::{self, Read, Write};
use std::time::{Duration, Instant};

use serde::{Deserialize, Serialize};

use crate::answer::{FORMAT, Reply};
use crate::ends::Stream;

/// The most bytes a question takes.
pub const MAX_QUESTION: usize = 4 << 10;
/// The most bytes an answer takes.
pub const MAX_ANSWER: usize = 1 << 20;
/// How long an asker waits for every viewer to answer.
pub const ASKED_WITHIN: Duration = Duration::from_secs(2);
/// How long a viewer's program has to say how things are once it's asked. An asker still hears that
/// it didn't.
pub const ANSWERED_WITHIN: Duration = Duration::from_millis(1500);
/// How long a viewer waits for a question, and for its answer to be taken.
pub(crate) const TAKEN_WITHIN: Duration = Duration::from_secs(1);

/// What an asker sends.
#[derive(Serialize, Deserialize)]
struct Question {
    /// The answer's format it reads.
    format: String,
}

/// Reads a question from `stream` and writes what `answer` gives to it.
pub(crate) fn serve(stream: &mut Stream, answer: &dyn Fn() -> Reply) -> io::Result<()> {
    let until = Instant::now() + TAKEN_WITHIN;
    let line = read_line(stream, MAX_QUESTION, until)?;
    let question: Question = serde_json::from_slice(&line)?;
    let reply = match question.format == FORMAT {
        true => answer(),
        false => Reply::nothing(format!(
            "It answers in {FORMAT}, and was asked for another format"
        )),
    };
    let mut line = serde_json::to_vec(&reply)?;
    if line.len() >= MAX_ANSWER {
        let reply = Reply::nothing(format!(
            "What it shows takes {} bytes to say, and an answer holds {MAX_ANSWER}",
            line.len()
        ));
        line = serde_json::to_vec(&reply)?;
    }
    line.push(b'\n');
    let until = Instant::now() + TAKEN_WITHIN;
    write_all(stream, &line, until)?;
    stream.taken(until);
    Ok(())
}

/// Asks at `stream`, and reads the answer.
pub(crate) fn ask(stream: &mut Stream, until: Instant) -> io::Result<Reply> {
    let question = Question {
        format: FORMAT.into(),
    };
    let mut line = serde_json::to_vec(&question)?;
    line.push(b'\n');
    write_all(stream, &line, until)?;
    let line = read_line(stream, MAX_ANSWER, until)?;
    let reply: Reply = serde_json::from_slice(&line)?;
    match reply.format == FORMAT {
        true => Ok(reply),
        false => Err(invalid(format!("it answered in {:?}", reply.format))),
    }
}

/// The bytes to the first newline, which must come within `most` bytes and before `until`.
pub(crate) fn read_line(stream: &mut Stream, most: usize, until: Instant) -> io::Result<Vec<u8>> {
    let mut line = Vec::new();
    let mut part = [0; 4096];
    loop {
        stream.wait_until(until)?;
        let read = match stream.read(&mut part) {
            Ok(0) => return Err(io::ErrorKind::UnexpectedEof.into()),
            Ok(n) => &part[..n],
            Err(e) if again(&e) => continue,
            Err(e) => return Err(e),
        };
        let end = read.iter().position(|&b| b == b'\n');
        line.extend_from_slice(&read[..end.unwrap_or(read.len())]);
        if line.len() > most {
            return Err(invalid(format!("more than {most} bytes")));
        }
        if end.is_some() {
            return Ok(line);
        }
    }
}

pub(crate) fn write_all(stream: &mut Stream, mut bytes: &[u8], until: Instant) -> io::Result<()> {
    while !bytes.is_empty() {
        stream.wait_until(until)?;
        match stream.write(bytes) {
            Ok(n) => bytes = &bytes[n..],
            Err(e) if again(&e) => {}
            Err(e) => return Err(e),
        }
    }
    Ok(())
}

/// Whether to go on after `error`: `wait_until` says when the time is up.
fn again(error: &io::Error) -> bool {
    use io::ErrorKind::{Interrupted, TimedOut, WouldBlock};
    matches!(error.kind(), Interrupted | TimedOut | WouldBlock)
}

pub(crate) fn invalid(why: String) -> io::Error {
    io::Error::new(io::ErrorKind::InvalidData, why)
}
