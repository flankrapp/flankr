//! Binary transfers, the client's half: moved to libflankr's `blob`
//! (docs/design/20261205_01_LIBFLANKR_EXTRACTION_PLAN.md, step 5). The
//! items public here before the move, and only those, are re-exported.
//!
//! libflankr's `Core` drives the transfers (step 6); `output` turns
//! their [`BlobOutput`]s into this crate's [`Event`]s, one for one
//! (decision 9).

use libflankr::blob::BlobOutput;

use crate::client::{Event, Output};

pub use libflankr::blob::{
    Attachment, PREVIEW_CACHE_FOLDER, PREVIEW_CACHE_MAX, PreviewCache, token,
};

/// libflankr's output as this crate's event.
pub(crate) fn output(o: BlobOutput) -> Output {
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
