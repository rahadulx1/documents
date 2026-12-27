# Where this engine comes from

[Darkline](https://github.com/anomalyco/darkline), commit
`6ae2f616f738efb615de1249ef1c7eb4cd5a2ab9`, MIT OR Apache-2.0. Brought in as
plain files, without its history. Only the parts that work on PDFs are here:
`crates/{core,ops,sign,ocr,js,export,scan,pdf3d}`, the vendored crates they
use, the OCR model list, and the sample files their tests read.

## Our changes

| File | Change | Why |
|---|---|---|
| `crates/ops/src/pdf/durable.rs`, `doc.rs` | On macOS, files over 64 MB are cloned, not copied, for an added update | A note in a 1.19 GB scan took 4.5 s to save |
- `crates/ops/src/pdf/source.rs`: `Source::engine_pdf`, for showing a recovered document.

Lines we change carry a comment starting `AxPDF:`.

## Taking a newer version

Copy the same folders from the new commit, apply the changes above again, run
`cargo test --workspace`, and update the commit named here.
