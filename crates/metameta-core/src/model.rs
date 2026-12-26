#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum MediaFormat {
    Jpeg,
    Png,
    Mp3,
    Mp4,
    Mov,
    Mkv,
    WebM,
    RiffAvi,
    RiffWav,
    Tiff,
    RawBitmap,
    Unknown,
}

impl MediaFormat {
    pub fn label(&self) -> &'static str {
        match self {
            Self::Jpeg => "JPEG",
            Self::Png => "PNG",
            Self::Mp3 => "MP3",
            Self::Mp4 => "MP4",
            Self::Mov => "MOV",
            Self::Mkv => "MKV",
            Self::WebM => "WebM",
            Self::RiffAvi => "AVI",
            Self::RiffWav => "WAV",
            Self::Tiff => "TIFF",
            Self::RawBitmap => "RAW-BITMAP",
            Self::Unknown => "UNKNOWN",
        }
    }
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum EmbedVector {
    Root,
    ArchiveMember(String),
    ExifIfd1,
    ExifSubIfd,
    MakerNote,
    App2Audio,
    Id3Apic,
    Id3Geob,
    Id3Priv,
    Mp4Covr,
    Mp4Thmb,
    MkvAttachment,
    XmpBase64,
    RiffChunk(String),
    TrailingEof,
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct TimestampRecord {
    pub source_tag: String,
    pub raw: String,
    pub normalized_utc: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub struct GpsFix {
    pub lat: f64,
    pub lon: f64,
    pub alt_m: Option<f64>,
    pub speed_mps: Option<f64>,
    pub timestamp: Option<String>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum GpsData {
    Point(GpsFix),
    Track(Vec<GpsFix>),
}

#[derive(Debug, Clone, PartialEq, Eq)]
pub enum Anomaly {
    OffsetLoop { offset: u64, length: u64 },
    ExcessiveDepth { max_depth: usize },
    TrailingData { offset: u64, length: u64 },
    MimeMismatch { declared: String, detected: MediaFormat },
    TruncatedPayload { expected: u64, actual: u64 },
}

#[derive(Debug, Clone, PartialEq)]
pub struct MetaNode {
    pub format: MediaFormat,
    pub vector: EmbedVector,
    pub offset: u64,
    pub length: Option<u64>,
    pub depth: usize,
    pub has_attachable_meta: bool,
    pub timestamps: Vec<TimestampRecord>,
    pub gps: Vec<GpsData>,
    pub anomalies: Vec<Anomaly>,
    pub children: Vec<MetaNode>,
}

impl MetaNode {
    pub fn new(format: MediaFormat, vector: EmbedVector, offset: u64, depth: usize) -> Self {
        Self {
            format,
            vector,
            offset,
            length: None,
            depth,
            has_attachable_meta: false,
            timestamps: Vec::new(),
            gps: Vec::new(),
            anomalies: Vec::new(),
            children: Vec::new(),
        }
    }
}
