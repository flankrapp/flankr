//! Binary transfers, the client's half: moved to libflankr's `blob`
//! (docs/design/20261205_01_LIBFLANKR_EXTRACTION_PLAN.md, step 5). The
//! items public here before the move, and only those, are re-exported.
//!
//! [`Blobs`] here is the state's handle on libflankr's, with the same
//! methods as before: each turns libflankr's [`BlobOutput`]s into this
//! crate's [`Event`]s, one for one (decision 9).

use std::time::Duration;

use libflankr::blob::BlobOutput;
use libflankr_proto::common::SendPart;
use libflankr_proto::companion::BlobInfo;

use crate::client::{Event, Output};

pub use libflankr::blob::{
    Attachment, PREVIEW_CACHE_FOLDER, PREVIEW_CACHE_MAX, PreviewCache, token,
};

/// libflankr's output as this crate's event.
fn output(o: BlobOutput) -> Output {
    Output::Event(match o {
        BlobOutput::Started {
            id,
            ns,
            session,
            request,
        } => Event::TransferStarted {
            id,
            ns,
            session,
            request,
        },
        BlobOutput::Progress { id, done, size } => Event::TransferProgress { id, done, size },
        BlobOutput::ImageReady { n } => Event::ImageReady { n },
        BlobOutput::FileReady {
            id,
            path,
            mime,
            name,
            size,
        } => Event::FileReady {
            id,
            path,
            mime,
            name,
            size,
        },
        BlobOutput::Failed { id, code, line } => Event::TransferFailed { id, code, line },
        BlobOutput::Attachments(a) => Event::Attachments(a),
        BlobOutput::Blob(info) => Event::Blob(info),
        BlobOutput::Error(why) => Event::Error(why),
    })
}

/// Runs `f` with an output list of libflankr's, then adds what it gave to
/// `out` as this crate's.
fn mapped<R>(out: &mut Vec<Output>, f: impl FnOnce(&mut Vec<BlobOutput>) -> R) -> R {
    let mut blob = Vec::new();
    let r = f(&mut blob);
    out.extend(blob.into_iter().map(output));
    r
}

/// The client's transfers on one daemon's link: libflankr's `Blobs`.
#[derive(Debug)]
pub(crate) struct Blobs(libflankr::blob::Blobs);

impl Blobs {
    pub(crate) fn new() -> Blobs {
        Blobs(libflankr::blob::Blobs::new())
    }

    pub(crate) fn set_cache(&mut self, cache: PreviewCache) {
        self.0.set_cache(cache);
    }

    pub(crate) fn info(&self) -> Option<&BlobInfo> {
        self.0.info()
    }

    pub(crate) fn take(&mut self) -> Vec<(Vec<u8>, Option<u32>)> {
        self.0.take()
    }

    pub(crate) fn attachments(&self) -> Vec<Attachment> {
        self.0.attachments()
    }

    pub(crate) fn connected(&mut self) {
        self.0.connected();
    }

    pub(crate) fn hello(&mut self, info: Option<BlobInfo>, now: Duration, out: &mut Vec<Output>) {
        mapped(out, |o| self.0.hello(info, now, o));
    }

    pub(crate) fn capabilities(&mut self, info: BlobInfo, now: Duration, out: &mut Vec<Output>) {
        mapped(out, |o| self.0.capabilities(info, now, o));
    }

    pub(crate) fn disconnected(&mut self, out: &mut Vec<Output>) {
        mapped(out, |o| self.0.disconnected(o));
    }

    pub(crate) fn attach(
        &mut self,
        session: &str,
        bytes: Vec<u8>,
        mime: &str,
        now: Duration,
        out: &mut Vec<Output>,
    ) {
        mapped(out, |o| self.0.attach(session, bytes, mime, now, o));
    }

    pub(crate) fn detach(&mut self, n: u8, out: &mut Vec<Output>) -> bool {
        mapped(out, |o| self.0.detach(n, o))
    }

    pub(crate) fn clear(&mut self, out: &mut Vec<Output>) {
        mapped(out, |o| self.0.clear(o));
    }

    pub(crate) fn retry(&mut self, n: u8, now: Duration, out: &mut Vec<Output>) {
        mapped(out, |o| self.0.retry(n, now, o));
    }

    pub(crate) fn text_changed(&mut self, text: &str, out: &mut Vec<Output>) {
        mapped(out, |o| self.0.text_changed(text, o));
    }

    pub(crate) fn parts(&self, text: &str, pane: &str) -> Option<Result<Vec<SendPart>, String>> {
        self.0.parts(text, pane)
    }

    pub(crate) fn references(&self, ns: &[u8], pane: &str) -> Result<Vec<String>, String> {
        self.0.references(ns, pane)
    }

    pub(crate) fn used(&mut self, ns: &[u8], out: &mut Vec<Output>) {
        mapped(out, |o| self.0.used(ns, o));
    }

    pub(crate) fn written(&mut self, transfer: u32, now: Duration, out: &mut Vec<Output>) {
        mapped(out, |o| self.0.written(transfer, now, o));
    }

    pub(crate) fn request(
        &mut self,
        ns: &str,
        session: &str,
        request: &str,
        now: Duration,
        out: &mut Vec<Output>,
    ) {
        mapped(out, |o| self.0.request(ns, session, request, now, o));
    }

    pub(crate) fn cancel(&mut self, id: u32, out: &mut Vec<Output>) {
        mapped(out, |o| self.0.cancel(id, o));
    }

    pub(crate) fn on_binary(
        &mut self,
        bytes: &[u8],
        now: Duration,
        out: &mut Vec<Output>,
    ) -> Result<(), String> {
        mapped(out, |o| self.0.on_binary(bytes, now, o))
    }

    pub(crate) fn tick(&mut self, now: Duration, out: &mut Vec<Output>) {
        mapped(out, |o| self.0.tick(now, o));
    }
}
