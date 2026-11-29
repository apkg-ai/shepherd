use super::*;

const STREAM: &str = ": heartbeat\n\nevent: change\nid: 7\ndata: {\"reason\":\"naïve 🦀\"}\n\
                      data:second\n\nevent: resync_required\ndata: {}\n\n";

fn expected() -> Vec<Frame> {
    vec![
        Frame::default(),
        Frame {
            event: Some("change".into()),
            id: Some("7".into()),
            data: vec!["{\"reason\":\"naïve 🦀\"}".into(), "second".into()],
        },
        Frame {
            event: Some("resync_required".into()),
            id: None,
            data: vec!["{}".into()],
        },
    ]
}

fn drain(decoder: &mut SseDecoder, frames: &mut Vec<Frame>) {
    while let Some(frame) = decoder.next_frame().unwrap() {
        frames.push(frame);
    }
}

#[test]
fn every_line_ending_and_split_offset_yields_the_same_frames() {
    for ending in ["\n", "\r\n", "\r"] {
        let stream = STREAM.replace('\n', ending).into_bytes();
        for split in 0..=stream.len() {
            let mut decoder = SseDecoder::default();
            let mut frames = Vec::new();
            decoder.push(&stream[..split]);
            drain(&mut decoder, &mut frames);
            decoder.push(&stream[split..]);
            drain(&mut decoder, &mut frames);
            assert_eq!(frames, expected(), "{ending:?} split at {split}");
        }
    }
}

#[test]
fn a_frame_ending_in_cr_dispatches_without_waiting_for_the_next_byte() {
    let mut decoder = SseDecoder::default();
    decoder.push(b"data: x\r\r");
    let frame = decoder.next_frame().unwrap().unwrap();
    assert_eq!(frame.data, vec!["x"]);
    decoder.push(b"\ndata: y\r\n\r\n");
    assert_eq!(decoder.next_frame().unwrap().unwrap().data, vec!["y"]);
    assert!(decoder.next_frame().unwrap().is_none());
}

// Quadratic rescanning would take minutes here; one pass takes milliseconds.
#[test]
fn a_frame_fed_byte_by_byte_is_scanned_once() {
    let stream = format!("data: {}\n\n", "y".repeat(512 * 1024));
    let mut decoder = SseDecoder::default();
    let mut frames = Vec::new();
    for byte in stream.as_bytes() {
        decoder.push(std::slice::from_ref(byte));
        drain(&mut decoder, &mut frames);
    }
    assert_eq!(frames.len(), 1);
    assert_eq!(frames[0].data[0].len(), 512 * 1024);
}

#[test]
fn only_an_unterminated_frame_counts_toward_the_size_cap() {
    let mut decoder = SseDecoder::default();
    let frame = format!("data: {}\n\n", "x".repeat(1024));
    decoder.push(frame.repeat(3 * 1024).as_bytes());
    let mut frames = Vec::new();
    drain(&mut decoder, &mut frames);
    assert_eq!(frames.len(), 3 * 1024);

    decoder.push(&vec![b'x'; MAX_FRAME_BYTES + 1]);
    let err = decoder.next_frame().unwrap_err();
    assert!(matches!(err, Error::Decode { ref message, .. } if message.contains("exceeds")));
}

#[test]
fn invalid_utf8_in_a_complete_line_is_a_decode_error() {
    let mut decoder = SseDecoder::default();
    decoder.push(b"data: \xff\n\n");
    let err = decoder.next_frame().unwrap_err();
    assert!(matches!(err, Error::Decode { ref message, .. } if message.contains("UTF-8")));
}
