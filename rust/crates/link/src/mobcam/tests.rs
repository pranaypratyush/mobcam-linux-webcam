use super::*;
use std::io::Cursor;
use std::sync::mpsc;
use telescope_core::media::{DecodeOptions, FrameReader, Media};
use telescope_media::FfmpegMedia;

const HELLO: &[u8] = &[2, 0, 0, 0, 7, 1, 0, 0, 0, 2, b'{', b'}'];
const SPS: &[u8] = &[0x67, 66, 0, 30, 0x80];
const PPS: &[u8] = &[0x68, 0x80];
const IDR: &[u8] = &[0x65, 0xb8];
const DELTA: &[u8] = &[0x41, 0xe0];

struct Duplex {
    input: Cursor<Vec<u8>>,
    chunk: usize,
    more: Option<mpsc::Receiver<Vec<u8>>>,
    written: Vec<u8>,
}

impl Duplex {
    fn new(input: Vec<u8>) -> Self {
        Self { input: Cursor::new(input), chunk: 1, more: None, written: vec![] }
    }
}

impl Read for Duplex {
    fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
        if self.input.position() == self.input.get_ref().len() as u64 {
            if let Some(more) = &self.more {
                match more.recv_timeout(std::time::Duration::from_secs(3)) {
                    Ok(packet) => self.input = Cursor::new(packet),
                    Err(mpsc::RecvTimeoutError::Disconnected) => return Ok(0),
                    Err(mpsc::RecvTimeoutError::Timeout) => return Err(io::Error::other("Still waiting for the previous picture")),
                }
            }
        }
        let n = buf.len().min(self.chunk);
        self.chunk = (self.chunk * 3).min(8192);
        self.input.read(&mut buf[..n])
    }
}

impl Write for Duplex {
    fn write(&mut self, data: &[u8]) -> io::Result<usize> {
        self.written.extend_from_slice(data);
        Ok(data.len())
    }
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

fn open(input: Vec<u8>) -> Mobcam<Duplex> {
    let (codec, feed) = Mobcam::open(Duplex::new(input), OpenStop::default()).unwrap();
    assert_eq!(codec, Codec::H264);
    assert_eq!(feed.stream.get_ref().written, [1, 0, 0, 0, 1, 1]);
    feed
}

fn message(kind: u8, data: &[u8]) -> Vec<u8> {
    [&[kind][..], &(data.len() as u32).to_be_bytes(), data].concat()
}

fn config(length: u8, sps: &[u8], pps: &[u8]) -> Vec<u8> {
    let mut record = vec![1, 66, 0, 30, 0xfc | (length - 1), 0xe1];
    record.extend((sps.len() as u16).to_be_bytes());
    record.extend(sps);
    record.push(1);
    record.extend((pps.len() as u16).to_be_bytes());
    record.extend(pps);
    let mut body = vec![0, 0, 64, 0, 48];
    body.extend((record.len() as u32).to_be_bytes());
    body.extend(record);
    message(3, &body)
}

fn video(pts: u64, sync: bool, length: usize, units: &[&[u8]]) -> Vec<u8> {
    let mut body = pts.to_be_bytes().to_vec();
    body.push(sync as u8);
    for unit in units {
        body.extend(&((unit.len() as u32).to_be_bytes())[4 - length..]);
        body.extend(*unit);
    }
    message(4, &body)
}

#[test]
fn header_splits_coalescing_and_audio_between_pictures() {
    let mut input = HELLO.to_vec();
    input.extend(config(4, SPS, PPS));
    for codec in [0, 1] {
        input.extend(message(5, &[codec, 0, 0, 0xbb, 0x80, 2, 0, 0, 0, 2, 0x11, 0x90]));
        input.extend(message(6, &[0xaa; 31]));
        input.extend(video(codec as u64, false, 4, &[IDR]));
    }
    for chunk in [1, 2, 3, 4, 8192] {
        let mut stream = Duplex::new(input.clone());
        stream.chunk = chunk;
        let (_, mut feed) = Mobcam::open(stream, OpenStop::default()).unwrap();
        for _ in 0..2 {
            let packet = feed.read().unwrap();
            assert!(feed.is_keyframe(&packet.data));
            assert_eq!(feed.show_at_ns(), Some(packet.time_ns));
        }
        assert_eq!(feed.read().unwrap_err(), FeedEnd::Closed);
    }
}

#[test]
fn malformed_headers_hello_and_truncated_payloads_fail() {
    for bytes in [
        vec![2, 0, 0],
        vec![2, 255, 255, 255, 255],
        message(2, &[2, 0, 0, 0, 2, b'{', b'}']),
        message(2, &[1, 0, 0, 0, 1, b'{', b'}']),
        message(2, &[1, 0, 0, 0, 2, b'[', b']']),
        HELLO[..HELLO.len() - 1].to_vec(),
        config(4, SPS, PPS),
    ] {
        assert!(matches!(Mobcam::open(Duplex::new(bytes), OpenStop::default()), Err(FeedEnd::Error(_))));
    }
    let mut frame = video(0, true, 4, &[IDR]);
    frame.pop();
    for bad in [frame, vec![4, 0xff, 0xff, 0xff, 0xff], message(4, &[0; 9]), HELLO.to_vec()] {
        let mut feed = open([HELLO, &config(4, SPS, PPS), &bad].concat());
        assert!(matches!(feed.read(), Err(FeedEnd::Error(_))));
    }
}

#[test]
fn bad_configuration_and_unsupported_codecs() {
    for (index, value) in [(5, 2), (7, 0), (9, 0), (13, 1), (14, 0), (18, 0xfe), (19, 0xe0), (21, 255), (22, 0x68)] {
        let mut bad = config(4, SPS, PPS);
        bad[index] = value;
        assert!(matches!(open([HELLO, &bad].concat()).read(), Err(FeedEnd::Error(_))), "{index}");
    }
    let mut hevc = config(4, SPS, PPS);
    hevc[5] = 1;
    assert_eq!(open([HELLO, &hevc].concat()).read().unwrap_err(), FeedEnd::Error("HEVC is unsupported. Choose H.264 in Moblin".into()));
}

#[test]
fn nal_lengths_order_and_recovery_without_the_sync_flag() {
    for length in [1, 2, 4] {
        let cfg = config(length, SPS, PPS);
        let frame = |sync, units: &[&[u8]]| video(0, sync, length as usize, units);
        let bytes = [
            HELLO, &frame(true, &[IDR]), &cfg, &frame(true, &[DELTA]), &frame(true, &[SPS]),
            &frame(false, &[SPS, PPS, PPS, &[6, 1], IDR, &[0x65, 2]]), &cfg, &frame(true, &[DELTA]),
            &frame(false, &[PPS, IDR]),
        ].concat();
        let mut feed = open(bytes);
        assert!(!feed.request_keyframe());
        assert!(!feed.is_keyframe(&[0, 0, 1, 0x67]));
        let annex = |units: &[&[u8]]| {
            let mut data = vec![];
            for unit in units {
                data.extend([0, 0, 0, 1]);
                data.extend(*unit);
            }
            data.extend([0, 0, 0, 1, 9, 0xf0]);
            data
        };
        assert_eq!(feed.read().unwrap().data, annex(&[SPS, PPS, &[6, 1], IDR, &[0x65, 2]]));
        let delta = feed.read().unwrap();
        assert!(!feed.is_keyframe(&delta.data));
        assert_eq!(delta.data, annex(&[DELTA]));
        assert_eq!(feed.read().unwrap().data, annex(&[SPS, PPS, IDR]));
        assert_eq!(feed.read().unwrap_err(), FeedEnd::Closed);
        for bad in [frame(true, &[&[]]), frame(true, &[&[5, 1]]), frame(true, &[IDR, &[]]), video(u64::MAX, true, length as usize, &[IDR]), message(4, &[255; 14])] {
            assert!(matches!(open([HELLO, &cfg, &bad].concat()).read(), Err(FeedEnd::Error(_))));
        }
    }
}

#[test]
fn all_parameter_sets_are_carried_once_and_truncation_is_rejected() {
    let record = [
        1, 100, 0, 31, 0xfd, 0xe2, 0, 5, 0x67, 100, 0, 31, 0x80, 0, 5, 0x67, 100, 0, 31, 0x40,
        3, 0, 2, 0x68, 1, 0, 2, 0x68, 1, 0, 2, 0x68, 2,
    ];
    for end in 0..record.len() {
        assert!(Avc::parse(&record[..end]).is_err());
    }
    let avc = Avc::parse(&[&record[..], &[0xfd, 0xf8, 0xf8, 0]].concat()).unwrap();
    let data = [0, 2, 0x68, 2, 0, 2, 0x65, 0xb8];
    assert_eq!(avc.picture(&data, true).unwrap().unwrap(), [
        0, 0, 0, 1, 0x67, 100, 0, 31, 0x80, 0, 0, 0, 1, 0x67, 100, 0, 31, 0x40,
        0, 0, 0, 1, 0x68, 2, 0, 0, 0, 1, 0x68, 1, 0, 0, 0, 1, 0x65, 0xb8, 0, 0, 0, 1, 9, 0xf0,
    ]);
    for end in [1, 2, 3, 5, 6, 7] {
        assert!(avc.picture(&data[..end], true).is_err());
    }
}

#[test]
fn a_format_change_ends_the_feed_and_a_fresh_one_waits_for_an_idr() {
    let cfg = config(4, SPS, PPS);
    let key = video(0, true, 4, &[IDR]);
    let delta = video(1, false, 4, &[DELTA]);
    for index in [7, 15, 24] {
        let mut changed = cfg.clone();
        changed[index] += 1;
        let mut feed = open([HELLO, &cfg, &key, &changed, &delta].concat());
        feed.read().unwrap();
        assert!(matches!(feed.read(), Err(FeedEnd::Error(e)) if e.contains("Restart")));
        let mut fresh = open([HELLO, &changed, &delta, &key].concat());
        let first = fresh.read().unwrap();
        assert!(fresh.is_keyframe(&first.data));
        assert_eq!(fresh.read().unwrap_err(), FeedEnd::Closed);
    }
}

#[test]
fn in_band_parameter_changes_require_restart() {
    let mut start = [HELLO, &config(4, SPS, PPS), &video(0, true, 4, &[IDR])].concat();
    for set in [SPS, PPS] {
        let mut changed = set.to_vec();
        changed[1] ^= 1;
        let mut feed = open([&start[..], &video(1, true, 4, &[&changed, IDR])].concat());
        feed.read().unwrap();
        assert!(matches!(feed.read(), Err(FeedEnd::Error(e)) if e.contains("Restart")));
    }
    for units in [vec![SPS, PPS], vec![&[6, 1][..]]] {
        start.extend(video(1, true, 4, &units));
    }
    let mut feed = open(start);
    feed.read().unwrap();
    assert_eq!(feed.read().unwrap_err(), FeedEnd::Closed);
}

#[test]
fn timestamps_must_fit_signed_nanoseconds_after_conversion_from_microseconds() {
    let limit_us = i64::MAX as u64 / 1000;
    let mut feed = open([
        HELLO, &config(4, SPS, PPS), &video(limit_us, true, 4, &[IDR]), &video(limit_us + 1, false, 4, &[DELTA]),
    ].concat());
    feed.read().unwrap();
    assert_eq!(feed.read().unwrap_err(), FeedEnd::Error("Invalid Mobcam timestamp".into()));
}

#[test]
fn reject_invalid_nal_headers_and_excessive_unit_counts() {
    let cfg = config(1, SPS, PPS);
    for bad in [0xe5, 0x60] {
        let mut feed = open([HELLO, &cfg, &video(0, true, 1, &[&[bad, 1], IDR])].concat());
        assert_eq!(feed.read().unwrap_err(), FeedEnd::Error("Invalid AVC NAL unit".into()));
    }
    let mut units = vec![&[6, 1][..]; 4095];
    units.push(IDR);
    open([HELLO, &cfg, &video(0, true, 1, &units)].concat()).read().unwrap();
    units.push(IDR);
    let mut feed = open([HELLO, &cfg, &video(0, true, 1, &units)].concat());
    assert_eq!(feed.read().unwrap_err(), FeedEnd::Error("Too many AVC NAL units".into()));
}

#[test]
fn check_video_budget_before_reading_and_bound_both_dimensions() {
    let size = (4 * 1024 * 1024 + 1_u32).to_be_bytes();
    let mut feed = open([HELLO, &[4], &size].concat());
    assert_eq!(feed.read().unwrap_err(), FeedEnd::Error("Invalid Mobcam message length".into()));
    assert!(feed.body.capacity() < u32::from_be_bytes(size) as usize);
    for offset in [6, 8] {
        let mut cfg = config(4, SPS, PPS);
        cfg[offset..offset + 2].copy_from_slice(&4097_u16.to_be_bytes());
        let mut feed = open([HELLO, &cfg].concat());
        assert_eq!(feed.read().unwrap_err(), FeedEnd::Error("Invalid Mobcam video dimensions".into()));
    }
}

#[test]
fn reject_invalid_device_details_and_truncated_audio_config() {
    for json in [br#"{"name":42}"#.as_slice(), br#"{"version":false}"#] {
        let hello = message(2, &message(1, json));
        assert!(matches!(Mobcam::open(Duplex::new(hello), OpenStop::default()), Err(FeedEnd::Error(e)) if e.contains("device details")));
    }
    let mut feed = open([HELLO, &message(5, &[0, 0, 0, 0xbb, 0x80, 2, 0, 0, 0, 2, 0x11])].concat());
    assert_eq!(feed.read().unwrap_err(), FeedEnd::Error("Wrong Mobcam field length".into()));
}

#[test]
fn skip_bounded_unknown_messages_between_records() {
    let mut feed = open([HELLO, &message(99, &[1; 32]), &config(4, SPS, PPS), &message(7, &[]), &video(0, true, 4, &[IDR])].concat());
    feed.read().unwrap();
    assert_eq!(feed.read().unwrap_err(), FeedEnd::Closed);
    let mut large = open([HELLO, &[99, 0, 1, 0, 1]].concat());
    assert_eq!(large.read().unwrap_err(), FeedEnd::Error("Invalid Mobcam message length".into()));
    assert!(matches!(open([HELLO, &[99, 0, 0, 0, 2, 0]].concat()).read(), Err(FeedEnd::Error(_))));
}

#[test]
fn ignore_extensions_after_counted_fields() {
    let extended = |record: &[u8]| message(record[0], &[&record[5..], &[0xfa, 0xfb]].concat());
    let mut feed = open([
        extended(HELLO), extended(&config(4, SPS, PPS)),
        extended(&message(5, &[0, 0, 0, 0xbb, 0x80, 2, 0, 0, 0, 0])), video(0, true, 4, &[IDR]),
    ].concat());
    feed.read().unwrap();
    assert_eq!(feed.read().unwrap_err(), FeedEnd::Closed);
}

#[test]
fn timestamp_only_audio_is_skipped() {
    let mut feed = open([HELLO, &message(6, &[0; 8]), &config(4, SPS, PPS), &video(0, true, 4, &[IDR])].concat());
    feed.read().unwrap();
    assert_eq!(feed.read().unwrap_err(), FeedEnd::Closed);
    assert!(matches!(open([HELLO, &message(6, &[0; 7])].concat()).read(), Err(FeedEnd::Error(_))));
}

#[test]
fn ignore_reserved_bits_in_avcc() {
    let mut cfg = config(4, SPS, PPS);
    cfg[18] = 3;
    cfg[19] = 1;
    open([HELLO, &cfg, &video(0, true, 4, &[IDR])].concat()).read().unwrap();
    let mut high = cfg[14..].to_vec();
    high[1] = 100;
    high.extend([1, 0, 0, 0]);
    Avc::parse(&high).unwrap();
    *high.last_mut().unwrap() = 1;
    assert!(Avc::parse(&high).is_err());
}

#[test]
fn drop_one_byte_end_markers_only() {
    let cfg = config(4, SPS, PPS);
    let mut feed = open([HELLO, &cfg, &video(0, true, 4, &[IDR, &[10], &[11]]), &video(1, false, 4, &[&[11]])].concat());
    let plain = open([HELLO, &cfg, &video(0, true, 4, &[IDR])].concat()).read().unwrap();
    assert_eq!(feed.read().unwrap().data, plain.data);
    assert_eq!(feed.read().unwrap_err(), FeedEnd::Closed);
    for bad in [0x65, 0x67, 0x68, 0x8a] {
        let mut feed = open([HELLO, &cfg, &video(0, true, 4, &[&[bad]])].concat());
        assert!(matches!(feed.read(), Err(FeedEnd::Error(_))));
    }
}

#[test]
fn accept_up_to_1080p_in_either_orientation() {
    for (w, h) in [(1920_u16, 1080_u16), (1080, 1920), (1921, 1080), (1080, 1921), (1081, 1081)] {
        let mut cfg = config(4, SPS, PPS);
        cfg[6..8].copy_from_slice(&w.to_be_bytes());
        cfg[8..10].copy_from_slice(&h.to_be_bytes());
        let mut feed = open([HELLO, &cfg, &video(0, true, 4, &[IDR])].concat());
        if matches!((w, h), (1920, 1080) | (1080, 1920)) {
            feed.read().unwrap();
        } else {
            assert_eq!(feed.read().unwrap_err(), FeedEnd::Error("Invalid Mobcam video dimensions".into()));
        }
    }
}

#[test]
fn stop_interrupts_open_and_live_reads() {
    struct Blocked {
        input: Cursor<Vec<u8>>,
        blocked: mpsc::Sender<()>,
        resume: mpsc::Receiver<()>,
    }
    impl Read for Blocked {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let n = self.input.read(buf)?;
            if n == 0 {
                self.blocked.send(()).unwrap();
                self.resume.recv_timeout(std::time::Duration::from_secs(3)).unwrap();
            }
            Ok(n)
        }
    }
    impl Write for Blocked {
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> { Ok(bytes.len()) }
        fn flush(&mut self) -> io::Result<()> { Ok(()) }
    }
    for opening in [true, false] {
        let stop = OpenStop::default();
        let (blocked, wait) = mpsc::channel();
        let (wake, resume) = mpsc::channel();
        stop.watch(move || wake.send(()).unwrap());
        let input = Cursor::new(if opening { vec![] } else { HELLO.to_vec() });
        let stream = Blocked { input, blocked, resume };
        let (send, receive) = mpsc::channel();
        let cancel = stop.clone();
        let task = std::thread::spawn(move || {
            let (_, mut feed) = Mobcam::open(stream, stop)?;
            send.send(feed.stopper()).unwrap();
            feed.read()
        });
        wait.recv_timeout(std::time::Duration::from_secs(3)).unwrap();
        if opening {
            cancel.stop();
        } else {
            receive.recv().unwrap().stop();
        }
        assert_eq!(task.join().unwrap().unwrap_err(), FeedEnd::Stopped);
    }
}

fn reader(feed: Mobcam<Duplex>) -> Box<dyn FrameReader> {
    let decoder = FfmpegMedia.decoder(Codec::H264, &DecodeOptions::default()).unwrap();
    FfmpegMedia.frame_reader(Box::new(feed), decoder).unwrap()
}

#[test]
fn real_reader_recovers_at_second_idr_and_decodes_before_the_next_packet() {
    let greys = [40, 65, 90, 115, 140, 165, 190, 215];
    let Some(packets) = telescope_media::test_h264(&greys, 64, 48, 4, false) else {
        eprintln!("SKIPPED Mobcam reader test: FFmpeg or its libx264 encoder is unavailable");
        return;
    };
    let mut bytes = HELLO.to_vec();
    let mut frames = vec![];
    for (i, packet) in packets.iter().enumerate() {
        let starts: Vec<_> = packet.windows(3).enumerate().filter(|(_, w)| *w == [0, 0, 1]).map(|(i, _)| i).collect();
        let mut units = Vec::new();
        // The encoder appends a delimiter after every picture.
        for pair in starts.windows(2) {
            let end = pair[1] - usize::from(packet[pair[1] - 1] == 0);
            units.push(&packet[pair[0] + 3..end]);
        }
        if i == 0 {
            let set = |kind| *units.iter().find(|u| u[0] & 31 == kind).unwrap();
            bytes.extend(config(4, set(7), set(8)));
            continue; // Lost the first IDR. No delta before the second can decode.
        }
        units.retain(|u| !matches!(u[0] & 31, 7 | 8));
        frames.push(video(i as u64 * 33_333, i == 1, 4, &units));
    }
    let (send, more) = mpsc::channel();
    let mut stream = Duplex::new(bytes);
    stream.more = Some(more);
    let mut reader = reader(Mobcam::open(stream, OpenStop::default()).unwrap().1);
    for (i, packet) in (1..).zip(frames) {
        send.send(packet).unwrap();
        if i < 4 {
            continue;
        }
        let grey = &greys[i];
        let frame = reader.read().unwrap().frame;
        assert_eq!((frame.width, frame.height), (64, 48));
        let y = frame.data[..64 * 48].iter().map(|&v| v as f64).sum::<f64>() / (64.0 * 48.0);
        assert!((y - (16.0 + *grey as f64 * 219.0 / 255.0)).abs() < 3.0, "{y} for {grey}");
    }
    drop(send);
    assert!(matches!(reader.read(), Err(FeedEnd::Closed)));
}

/// External two-GOP fixture. reference.yuv is the independent I420 decode of reference.h264.
#[test]
#[ignore = "requires MOBCAM_FIXTURE with generated video and reference pixels"]
fn offline_fixture() {
    use std::fs;
    use std::path::PathBuf;
    let dir = PathBuf::from(std::env::var_os("MOBCAM_FIXTURE").unwrap());
    let input = fs::read(dir.join("device.bin")).unwrap();
    let expected: serde_json::Value = serde_json::from_slice(&fs::read(dir.join("expected.json")).unwrap()).unwrap();
    let times = expected["pts_us"].as_array().unwrap();
    let keys = expected["keyframe_indices"].as_array().unwrap();
    let mut stream = &input[..];
    let mut body = vec![];
    let mut pts = vec![];
    let mut audio = 0;
    while let Some(record) = wire::next(&mut stream, &mut body).unwrap() {
        if let Message::Video { pts_us, .. } = record {
            pts.push(pts_us);
        } else if matches!(record, Message::Audio) {
            audio += 1;
        }
    }
    assert_eq!(expected["audio_frames"].as_u64().unwrap() + 1, audio);
    assert_eq!(expected["pts_us"], serde_json::json!(pts));
    let mut feed = open(input.clone());
    assert_eq!(feed.stream.get_ref().written, fs::read(dir.join("host-hello.bin")).unwrap());
    let mut dump = fs::File::create(dir.join("adapter.h264")).unwrap();
    let mut timing = EvenTiming::new();
    for (i, made) in pts.into_iter().enumerate() {
        let before = monotonic_ns();
        let packet = feed.read().unwrap();
        assert!((before..=monotonic_ns()).contains(&packet.time_ns));
        assert_eq!(feed.show_at_ns(), Some(timing.due(made * 1000, packet.time_ns)));
        assert_eq!(feed.is_keyframe(&packet.data), keys.iter().any(|k| k == i));
        // A final AUD at EOF would announce an empty next picture to strict file decoders.
        let data = if i + 1 == times.len() { packet.data.strip_suffix(&[0, 0, 0, 1, 9, 0xf0]).unwrap() } else { &packet.data };
        dump.write_all(data).unwrap();
    }
    assert_eq!(feed.read().unwrap_err(), FeedEnd::Closed);

    let width = expected["width"].as_u64().unwrap() as u32;
    let height = expected["height"].as_u64().unwrap() as u32;
    let mut pixels = vec![0; (width * height * 3 / 2) as usize];
    for stall in [false, true] {
        let mut reference = fs::File::open(dir.join("reference.yuv")).unwrap();
        let mut frames = reader(open(input.clone()));
        for i in 0..times.len() {
            reference.read_exact(&mut pixels).unwrap();
            if stall && i > 0 && i < keys[1].as_u64().unwrap() as usize {
                continue;
            }
            let frame = frames.read().unwrap().frame;
            assert_eq!((frame.width, frame.height), (width, height));
            assert_eq!(frame.format, telescope_core::frame::PixelFormat::I420);
            assert!(frame.data.as_slice() == pixels, "wrong picture {i}, stall={stall}");
            if stall && i == 0 {
                // Exceed the real reader's 600 ms queue budget. It must skip to the second IDR.
                std::thread::sleep(std::time::Duration::from_millis(800));
            }
        }
        assert!(matches!(frames.read(), Err(FeedEnd::Closed)));
    }
}
