//! The board's sensor geometry (Keyglass `fw_scanner.c`): sensors per row and which ADC slot
//! each one is. Indexed by layout ID: 0 is the ANSI fallback, then 1 ANSI, 2 ISO, 3 JIS.

pub const ROWS: usize = 6;
pub const MAX_COLS: usize = 17;
/// The ADC slots with sensors under keys; slots 112 to 159 are elsewhere on the board.
pub const KEY_SENSORS: usize = 112;
pub const SENSORS: usize = 160;
pub const ISO: u8 = 2;

const ROW_GAIN: [u16; ROWS] = [256, 253, 250, 246, 242, 234];
/// Keys whose wide cap puts the switch off center, by layout (ISO, other) and row: bit `i` is key `i`.
const WIDE: [[u16; ROWS]; 2] = [
    [0, 1 << 13, 1 | (1 << 13), 1 | (1 << 12), 1 | (1 << 11), 1],
    [0, 1 << 13, 1 | (1 << 13), 1 | (1 << 13), 1 | (1 << 12), 1],
];
const WIDE_KEY_GAIN_Q8: u32 = 224;

/// A key's Q8 gain for where it sits: its row's gain, reduced again for a wide off-center key.
pub fn position_gain(layout: u8, row: usize, col: usize) -> u16 {
    let gain = ROW_GAIN[row];
    if WIDE[(layout == ISO) as usize][row] & (1 << col) != 0 {
        ((gain as u32 * WIDE_KEY_GAIN_Q8) >> 8) as u16
    } else {
        gain
    }
}

/// Sensors in each row; a row has one key fewer.
pub const ROW_LEN: [[u8; ROWS]; 4] = [
    [17, 16, 16, 15, 15, 12],
    [17, 16, 16, 15, 15, 12],
    [17, 16, 16, 16, 16, 12],
    [17, 17, 16, 16, 16, 14],
];

/// The ADC slot of each sensor, by layout, row and column. Columns past a row's length are 0.
pub const SENSOR_MAP: [[[u8; MAX_COLS]; ROWS]; 4] = [
    [
        [
            6, 13, 22, 16, 26, 36, 44, 54, 48, 58, 67, 77, 73, 80, 88, 98, 105,
        ],
        [
            4, 14, 9, 17, 27, 35, 45, 40, 49, 59, 69, 78, 87, 81, 97, 107, 0,
        ],
        [
            3, 11, 19, 31, 37, 46, 42, 52, 63, 57, 66, 74, 84, 95, 99, 108, 0,
        ],
        [
            2, 10, 18, 28, 34, 47, 41, 51, 62, 70, 65, 75, 83, 100, 109, 0, 0,
        ],
        [
            1, 20, 30, 24, 32, 43, 53, 50, 60, 64, 76, 85, 91, 101, 110, 0, 0,
        ],
        [
            0, 15, 21, 29, 25, 68, 79, 86, 82, 92, 102, 111, 0, 0, 0, 0, 0,
        ],
    ],
    [
        [
            6, 13, 22, 16, 26, 36, 44, 54, 48, 58, 67, 77, 73, 80, 88, 98, 105,
        ],
        [
            4, 14, 9, 17, 27, 35, 45, 40, 49, 59, 69, 78, 87, 81, 97, 107, 0,
        ],
        [
            3, 11, 19, 31, 37, 46, 42, 52, 63, 57, 66, 74, 84, 95, 99, 108, 0,
        ],
        [
            2, 10, 18, 28, 34, 47, 41, 51, 62, 70, 65, 75, 83, 100, 109, 0, 0,
        ],
        [
            1, 20, 30, 24, 32, 43, 53, 50, 60, 64, 76, 85, 91, 101, 110, 0, 0,
        ],
        [
            0, 15, 21, 29, 25, 68, 79, 86, 82, 92, 102, 111, 0, 0, 0, 0, 0,
        ],
    ],
    [
        [
            6, 13, 22, 16, 26, 36, 44, 54, 48, 58, 67, 77, 73, 80, 88, 98, 105,
        ],
        [
            4, 14, 9, 17, 27, 35, 45, 40, 49, 59, 69, 78, 87, 81, 97, 107, 0,
        ],
        [
            3, 11, 19, 31, 37, 46, 42, 52, 63, 57, 66, 74, 84, 95, 99, 108, 0,
        ],
        [
            2, 10, 18, 28, 34, 47, 41, 51, 62, 70, 65, 75, 83, 94, 100, 109, 0,
        ],
        [
            1, 12, 20, 30, 24, 32, 43, 53, 50, 60, 64, 76, 85, 91, 101, 110, 0,
        ],
        [
            0, 15, 21, 29, 25, 68, 79, 86, 82, 92, 102, 111, 0, 0, 0, 0, 0,
        ],
    ],
    [
        [
            6, 13, 22, 16, 26, 36, 44, 54, 48, 58, 67, 77, 73, 80, 88, 98, 105,
        ],
        [
            4, 14, 9, 17, 27, 35, 45, 40, 49, 59, 69, 78, 87, 81, 90, 97, 107,
        ],
        [
            3, 11, 19, 31, 37, 46, 42, 52, 63, 57, 66, 74, 84, 95, 99, 108, 0,
        ],
        [
            2, 10, 18, 28, 34, 47, 41, 51, 62, 70, 65, 75, 83, 94, 100, 109, 0,
        ],
        [
            1, 20, 30, 24, 32, 43, 53, 50, 60, 64, 76, 85, 93, 91, 101, 110, 0,
        ],
        [
            0, 15, 21, 29, 25, 33, 61, 68, 79, 86, 82, 92, 102, 111, 0, 0, 0,
        ],
    ],
];
