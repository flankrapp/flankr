//! An image upload and a file download through libflankr's `Blobs` alone,
//! with this test as the daemon's half
//! (docs/design/20261205_01_LIBFLANKR_EXTRACTION_PLAN.md, step 5).

use std::time::Duration;

use libflankr::blob::{Attachment, BlobOutput, Blobs, PreviewCache};
use libflankr::libflankr_blob::{
    BlobMessage, Body, CHUNK_MAX, FILE_MAX, GIT_MAX, IMAGE_MAX, NS_FILES, Offer, sha256,
};
use libflankr::libflankr_proto::common::SendPart;
use libflankr::libflankr_proto::companion::BlobInfo;

const T: Duration = Duration::ZERO;

fn info() -> BlobInfo {
    BlobInfo {
        version: 1,
        namespaces: vec!["images".into(), "files".into()],
        read: vec!["docs/**/*.md".into()],
        image_max: IMAGE_MAX,
        file_max: FILE_MAX,
        git_max: GIT_MAX,
        chunk_max: CHUNK_MAX,
        images_per_send: 4,
    }
}

/// The daemon's answer to `msg`, on its transfer and namespace.
fn reply(msg: &[u8], body: Body) -> Vec<u8> {
    let m = BlobMessage::decode(msg).unwrap();
    BlobMessage::new(m.transfer, m.ns, body).encode()
}

fn online() -> Blobs {
    let mut b = Blobs::new();
    let mut out = Vec::new();
    b.connected();
    b.hello(Some(info()), T, &mut out);
    assert_eq!(out, [BlobOutput::Blob(Some(info()))]);
    b
}

#[test]
fn an_image_is_uploaded_and_named_in_the_message() {
    let mut b = online();
    let mut out = Vec::new();
    let mut png = vec![0x89, b'P', b'N', b'G', 0x0d, 0x0a, 0x1a, 0x0a];
    png.resize(300 << 10, 1);
    b.attach("w1:1", png.clone(), "image/png", T, &mut out);
    assert_eq!(
        out,
        [
            BlobOutput::Started {
                id: 1,
                ns: "images".into(),
                session: "w1:1".into(),
                request: "image 1".into(),
            },
            BlobOutput::Progress {
                id: 1,
                done: 0,
                size: 300 << 10,
            },
            BlobOutput::Attachments(vec![Attachment {
                n: 1,
                session: "w1:1".into(),
                mime: "image/png".into(),
                size: 300 << 10,
                transfer: 1,
                ready: false,
                failed: None,
            }]),
        ]
    );
    let sent = b.take();
    let offer = sent[0].0.clone();
    let Body::Offer(o) = BlobMessage::decode(&offer).unwrap().body else {
        panic!("an OFFER first");
    };
    assert_eq!(o.sha256, sha256(&png));

    // The daemon accepts; the CHUNKs go as the writer takes them, then END.
    out.clear();
    b.on_binary(
        &reply(
            &offer,
            Body::Accept {
                chunk_max: CHUNK_MAX,
            },
        ),
        T,
        &mut out,
    )
    .unwrap();
    let mut received = Vec::new();
    loop {
        let sent = b.take();
        if sent.is_empty() {
            break;
        }
        let mut end = false;
        for (msg, transfer) in sent {
            match BlobMessage::decode(&msg).unwrap().body {
                Body::Chunk { offset, data } => {
                    assert_eq!(offset as usize, received.len());
                    assert_eq!(transfer, Some(1));
                    received.extend_from_slice(&data);
                    b.written(1, T, &mut out);
                }
                Body::End { size } => {
                    assert_eq!(size, 300 << 10);
                    end = true;
                }
                other => panic!("{other:?}"),
            }
        }
        if end {
            break;
        }
    }
    assert_eq!(received, png);
    assert!(out.contains(&BlobOutput::Progress {
        id: 1,
        done: 300 << 10,
        size: 300 << 10,
    }));

    // DONE with the reference: ready, and the message names it.
    out.clear();
    b.on_binary(
        &reply(
            &offer,
            Body::Done {
                body: vec![0xab; 8],
            },
        ),
        T,
        &mut out,
    )
    .unwrap();
    assert_eq!(out[0], BlobOutput::ImageReady { n: 1 });
    assert_eq!(
        b.parts("see [image 1]", "w1:1"),
        Some(Ok(vec![
            SendPart::Text("see".into()),
            SendPart::Image("abababababababab".into()),
        ]))
    );
    assert_eq!(
        b.references(&[1], "w1:1"),
        Ok(vec!["abababababababab".to_string()])
    );
}

#[test]
fn a_file_is_downloaded_into_the_preview_cache() {
    let dir = tempfile::tempdir().unwrap();
    let mut b = online();
    b.set_cache(PreviewCache::new(dir.path()));
    let mut out = Vec::new();
    b.request(NS_FILES, "w1:1", "docs/a.md", T, &mut out);
    assert_eq!(
        out,
        [BlobOutput::Started {
            id: 1,
            ns: "files".into(),
            session: "w1:1".into(),
            request: "docs/a.md".into(),
        }]
    );
    let request = b.take().remove(0).0;
    assert!(matches!(
        BlobMessage::decode(&request).unwrap().body,
        Body::Request { .. }
    ));

    // The daemon offers it; the client accepts.
    let text = b"# A\n\nThe file.\n".to_vec();
    let offer = Offer::for_bytes("w1:1", "docs/a.md", "text/markdown", &text, 0);
    out.clear();
    b.on_binary(&reply(&request, Body::Offer(offer)), T, &mut out)
        .unwrap();
    assert_eq!(
        out,
        [BlobOutput::Progress {
            id: 1,
            done: 0,
            size: text.len() as u64,
        }]
    );
    assert!(matches!(
        BlobMessage::decode(&b.take()[0].0).unwrap().body,
        Body::Accept { .. }
    ));

    // One CHUNK and END: the file is in the cache, and DONE goes.
    out.clear();
    let chunk = Body::Chunk {
        offset: 0,
        data: text.clone(),
    };
    b.on_binary(&reply(&request, chunk), T, &mut out).unwrap();
    b.on_binary(
        &reply(
            &request,
            Body::End {
                size: text.len() as u64,
            },
        ),
        T,
        &mut out,
    )
    .unwrap();
    let Some(BlobOutput::FileReady {
        id,
        path,
        mime,
        name,
        size,
    }) = out.last().cloned()
    else {
        panic!("{out:?}");
    };
    assert_eq!(
        (id, mime.as_str(), name.as_str()),
        (1, "text/markdown", "docs/a.md")
    );
    assert_eq!(size, text.len() as u64);
    assert!(path.starts_with(dir.path().join("libmobile-share")));
    assert_eq!(std::fs::read(&path).unwrap(), text);
    assert!(matches!(
        BlobMessage::decode(&b.take()[0].0).unwrap().body,
        Body::Done { .. }
    ));
}
