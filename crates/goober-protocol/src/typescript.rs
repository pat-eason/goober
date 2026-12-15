//! Constants for TypeScript clients. `ts-rs` writes types only.
//!
//! The test is named like the ones `ts-rs` generates, so one filter runs all.

use std::fs;

use ts_rs::Config;

use crate::frame::{Credit, FrameKind, HEADER_LEN, MAX_CONTROL, MAX_TERMINAL};
use crate::handshake::PROTOCOL_VERSION;

#[test]
fn export_bindings_constants() {
    let version = PROTOCOL_VERSION;
    let constants = format!(
        "// This file was generated from the Rust crate goober-protocol. Do not edit it.\n\
         import type {{ ProtocolVersion }} from \"./handshake.js\";\n\n\
         export const PROTOCOL_VERSION: ProtocolVersion = {{ major: {}, minor: {} }};\n\n\
         /** The byte after a frame's length. */\n\
         export const FRAME_TYPE = {{ control: {}, output: {}, credit: {} }} as const;\n\n\
         /** Bytes before a frame's payload. */\n\
         export const FRAME_HEADER_LENGTH = {HEADER_LEN};\n\n\
         /** Largest payload of each frame type, in bytes. */\n\
         export const MAX_PAYLOAD = {{ control: {MAX_CONTROL}, output: {MAX_TERMINAL}, credit: {} }} as const;\n",
        version.major,
        version.minor,
        FrameKind::Control as u8,
        FrameKind::Output as u8,
        FrameKind::Credit as u8,
        Credit::LEN,
    );
    let config = Config::from_env();
    fs::create_dir_all(config.out_dir()).expect("create the output directory");
    fs::write(config.out_dir().join("constants.ts"), constants).expect("write constants.ts");
}
