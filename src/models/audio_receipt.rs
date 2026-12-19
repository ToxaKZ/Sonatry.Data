use serde::Serialize;

#[derive(Clone, Debug, Serialize)]
#[serde(rename_all = "camelCase")]
pub struct AudioReceipt {
    pub sample_rate: u32,
    pub channels: u16,
    pub start_frame: u64,
    pub frame_count: u64,
    pub byte_length: usize,
}
