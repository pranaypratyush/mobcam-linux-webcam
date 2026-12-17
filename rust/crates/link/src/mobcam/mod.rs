//! One Mobcam v1 session on an already connected stream. No discovery or retry here.

mod avc;
mod wire;

use avc::Avc;
use std::io::{self, BufReader, Read, Write};
use telescope_core::media::{Codec, FeedEnd, FeedStopper, OpenStop, Packet, VideoFeed};
use telescope_core::pace::EvenTiming;
use telescope_core::time::monotonic_ns;
use wire::Message;

struct Config {
    size: (u16, u16),
    record: Vec<u8>,
    avc: Avc,
}

pub struct Mobcam<S> {
    stream: BufReader<S>,
    body: Vec<u8>,
    config: Option<Config>,
    stop: OpenStop,
    timing: EvenTiming,
    due: Option<u64>,
}

struct Stop(OpenStop);

impl FeedStopper for Stop {
    fn stop(&self) {
        self.0.stop();
    }
}

impl<S: Read + Write> Mobcam<S> {
    /// For a blocking stream, register its shutdown with stop.watch before opening.
    pub fn open(mut stream: S, stop: OpenStop) -> Result<(Codec, Self), FeedEnd> {
        if stop.stopped() {
            return Err(FeedEnd::Stopped);
        }
        let mut body = Vec::new();
        let hello = wire::greet(&mut stream);
        let mut stream = BufReader::new(stream);
        let reply = hello.and_then(|()| wire::next(&mut stream, &mut body));
        if stop.stopped() {
            return Err(FeedEnd::Stopped);
        }
        if !matches!(reply.map_err(error)?, Some(Message::Hello)) {
            return Err(FeedEnd::Error("Expected Mobcam device hello".into()));
        }
        Ok((Codec::H264, Self { stream, body, config: None, stop, timing: EvenTiming::new(), due: None }))
    }
}

fn error(e: io::Error) -> FeedEnd {
    FeedEnd::Error(e.to_string())
}

impl<S: Read + Send> VideoFeed for Mobcam<S> {
    fn read(&mut self) -> Result<Packet, FeedEnd> {
        while !self.stop.stopped() {
            let message = wire::next(&mut self.stream, &mut self.body);
            if self.stop.stopped() {
                break;
            }
            match message.map_err(error)?.ok_or(FeedEnd::Closed)? {
                Message::Hello => return Err(FeedEnd::Error("Unexpected Mobcam hello".into())),
                Message::Audio | Message::Unknown => continue,
                Message::Config { width, height, avcc } => {
                    let size = (width, height);
                    if let Some(config) = &self.config {
                        if config.size != size || config.record != avcc {
                            return Err(FeedEnd::Error("Mobcam video format changed. Restart the stream".into()));
                        }
                    } else {
                        self.config = Some(Config { size, record: avcc.to_vec(), avc: Avc::parse(avcc).map_err(error)? });
                    }
                }
                Message::Video { pts_us, data } => {
                    let time_ns = monotonic_ns();
                    let Some(config) = &self.config else { continue };
                    let Some(data) = config.avc.picture(data, self.due.is_none()).map_err(error)? else { continue };
                    // EvenTiming compares signed offsets and starts over on a clock jump.
                    let made_ns = pts_us.checked_mul(1000).filter(|&n| n <= i64::MAX as u64)
                        .ok_or_else(|| FeedEnd::Error("Invalid Mobcam timestamp".into()))?;
                    self.due = Some(self.timing.due(made_ns, time_ns));
                    return Ok(Packet { data, time_ns });
                }
            }
        }
        Err(FeedEnd::Stopped)
    }

    fn stopper(&self) -> Box<dyn FeedStopper> {
        Box::new(Stop(self.stop.clone()))
    }

    fn is_keyframe(&self, data: &[u8]) -> bool {
        data.windows(4).any(|w| w[..3] == [0, 0, 1] && w[3] & 31 == 5)
    }

    fn show_at_ns(&mut self) -> Option<u64> {
        self.due
    }
}

#[cfg(test)]
mod tests;
