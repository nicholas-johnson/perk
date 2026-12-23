# P32 · Streaming native uploads

[Roadmap](README.md) · Fictionite · [Released in 0.16.0](../site/src/routes/docs/native-screens.md#streaming-uploads) · [Native file picker](../site/src/routes/docs/native-screens.md#search-pagination-and-uploads)

`FilePicker stream` sends a multipart upload to [`App::stream_upload`](../crates/perk/src/app.rs) with progress and cancellation. Android reads the file provider in chunks. iOS stages a temporary file for URLSession. The [example](../examples/native-controls/perk.toml) allows 50 MiB per document and 51 MiB for the entire request.

The buffered picker still defaults to 1 MiB with a 16 MiB maximum. The server’s default request limit stays at 8 MiB. Each streaming handler enforces its own file limit and handles partial writes.

## Acceptance checks

- On both phones upload a synthetic 50 MiB document with appropriate file and body limits. Check the received bytes, progress and peak memory on the client and server. Reject a file one byte over the configured cap and test a lower server limit separately.
- Cancel mid-transfer, interrupt the connection and switch profiles during an upload. Release resources, clean up partial files and ignore late callbacks. Check that the original picker still posts small files with their accompanying fields.

Revisit share sheets, clipboard and calendar actions after the first migration shows which platform code still repeats.
