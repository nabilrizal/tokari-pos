//! Plain ESC/POS that any common thermal printer understands.

use crate::Line;

const RESET: &[u8] = &[0x1B, 0x40];
const BOLD_ON: &[u8] = &[0x1B, 0x45, 0x01];
const BOLD_OFF: &[u8] = &[0x1B, 0x45, 0x00];
const FEED_AND_CUT: &[u8] = &[0x1D, 0x56, 0x42, 0x00];

/// Opens a cash drawer plugged into the printer.
pub const OPEN_DRAWER: &[u8] = &[0x1B, 0x70, 0x00, 0x19, 0xFA];

pub fn escpos(lines: &[Line]) -> Vec<u8> {
    let mut out = RESET.to_vec();
    for line in lines {
        if line.bold {
            out.extend_from_slice(BOLD_ON);
        }
        out.extend_from_slice(line.text.as_bytes());
        out.push(b'\n');
        if line.bold {
            out.extend_from_slice(BOLD_OFF);
        }
    }
    out.extend_from_slice(FEED_AND_CUT);
    out
}
