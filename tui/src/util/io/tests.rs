
use super::*;
use tokio::io::AsyncWriteExt;

#[tokio::test]
async fn reads_a_line_including_newline() {
    let mut src = &b"hello\nworld\n"[..];
    let mut line = Vec::new();
    assert_eq!(
        read_bounded_line(&mut src, &mut line, 64).await.unwrap(),
        BoundedLine::Line
    );
    assert_eq!(line, b"hello\n");
}

#[tokio::test]
async fn flags_oversized_line_without_unbounded_growth() {
    let mut src = &b"xxxxxxxxxx"[..]; // 10 bytes, no newline
    let mut line = Vec::new();
    assert_eq!(
        read_bounded_line(&mut src, &mut line, 4).await.unwrap(),
        BoundedLine::TooLarge
    );
    // Stopped one byte past the cap, never buffered the whole stream.
    assert_eq!(line.len(), 5);
}

#[tokio::test]
async fn reports_eof_as_outcome_not_error() {
    let mut src = &b"partial"[..]; // no trailing newline
    let mut line = Vec::new();
    assert_eq!(
        read_bounded_line(&mut src, &mut line, 64).await.unwrap(),
        BoundedLine::Eof
    );
    assert_eq!(line, b"partial");
}

#[tokio::test]
async fn caller_can_resume_a_partially_read_line_after_select_cancellation() {
    let (mut peer, mut reader) = tokio::io::duplex(64);
    peer.write_all(b"partial").await.unwrap();
    let mut line = Vec::new();

    tokio::select! {
        result = read_bounded_line(&mut reader, &mut line, 64) => {
            panic!("unterminated line unexpectedly completed: {result:?}");
        }
        () = tokio::time::sleep(std::time::Duration::from_millis(10)) => {}
    }
    assert_eq!(line, b"partial");

    peer.write_all(b"-tail\n").await.unwrap();
    assert_eq!(
        read_bounded_line(&mut reader, &mut line, 64).await.unwrap(),
        BoundedLine::Line
    );
    assert_eq!(line, b"partial-tail\n");
}
