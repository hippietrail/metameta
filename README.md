# metameta

![metameta: Recursive Media Metadata & Embedded-Container Inspector](assets/banner.jpg)

Recursive, streaming forensic media metadata and embedded-container inspector written in Rust.

`metameta` treats every media file as a potential container tree rather than a flat bag of tags—recursively unwrapping embedded thumbnails, cover art, encapsulated attachments, and trailing EOF payloads across nested formats without unpacking files to disk.

## Workspace Crates

* **`crates/metameta-core`**: Zero-copy (`&[u8]`) and forward-only streaming (`Spream`) format sniffers, container walkers, recursive metadata extractors, and streaming scan engine (`ScanEvent`).
* **`crates/mdmd`**: Command-line scanner with macOS APFS firmlink-aware directory walking (`McWalk`), transparent archive traversal (`nakla` for `.zip`, `.tar`, `.gz`, `.tgz`, `.jar`, `.apk`), cross-layer forensic auditing, and live color-coded progress stats.
* **`crates/tools/mdmd-kit`**: Self-contained micro-asset synthesizer (`8×8` PNGs, `0.5s` WAV beeps) and bottom-up "Matryoshka" onion packager for generating multi-layer test parcels.

## Supported Formats & Embedding Vectors

| Container | Metadata Extracted | Recursive Child Vectors |
| :--- | :--- | :--- |
| **JPEG** | EXIF (`IFD0`, `ExifSubIFD`, `GPS`), XMP (`APP1`), marker presence (`APP1..APP15`, `COM`) | `ExifIfd1` thumbnails, `XmpBase64` (`xmpGImg:image`), `TrailingEof` payloads |
| **PNG** | `tIME`, `eXIf`, `iTXt` XMP, `tEXt`/`zTXt` presence | Embedded EXIF `IFD1` & XMP base64 streams |
| **MP3** | ID3v2 (`TDRC`, `TDOR`, `TDEN`, `TDRL`, `TYER`) | `Id3Apic` cover art, `Id3Geob` encapsulated objects, `Id3Priv` binary blobs |
| **MP4 / MOV** | ISO BMFF `mvhd`/`tkhd`/`mdhd` timestamps, QuickTime `©xyz` GPS, `uuid` XMP, `stsd` timed tracks (`gpmd`, `camm`, `djmd`, `tx3g`) | `Mp4Covr` cover art, `Mp4Thmb` thumbnails |
| **MKV / WebM** | EBML `Info/DateUTC` | `MkvAttachment` (`Attachments/AttachedFile/FileData`) |
| **RIFF (WAV / AVI)** | `LIST INFO` (`ICRD`, `IDIT`) | `RiffChunk("id3")` embedded ID3v2 tags |
| **TIFF / RAW** | `IFD0`, `ExifSubIFD`, `GPS` (NEF, CR2, DNG, IIQ) | `ExifIfd1` JPEG or uncompressed `RawBitmap` thumbnails |

## Usage

```sh
# Build the workspace
cargo build --release

# Scan files, directories, or archives (dives into .zip/.tar/.gz automatically)
mdmd path/to/media_or_dir

# Only print files that contain timestamps, GPS, nested media, or anomalies
mdmd -H ~/Pictures ~/Podcasts

# Forensic audit mode: flag stripped-GPS leaks, cross-layer time inversions, and anomalies
mdmd -F /Volumes/ExternalDrive

# Verbose mode (also reports whether stripped files still retain attachable metadata blocks)
mdmd -v photo.jpg

# Stream from stdin
cat parcel.mp4 | mdmd -v -
```

### Generating Multi-Layer Test Parcels (`mdmd-kit`)

```sh
# Generate a 4-deep Matryoshka test suite (MP4 -> MP3 -> PNG -> PNG) + forensic trap
cargo run --bin mdmd-kit -- demo /tmp/mdmd_test

# Pack a custom nested `embed@<vector>` directory hierarchy bottom-up
cargo run --bin mdmd-kit -- pack ./my_onion_tree /tmp/mdmd_out
```

## License

MIT OR Apache-2.0
