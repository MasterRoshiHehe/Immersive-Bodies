//! Tops keep the round shape of the skin under them when the breasts go past the game's own range.
//!
//! Tops hang on a few `GM_*` clothing bones over the chest. The game places them with a shape rig per kind of
//! garment, made for sliders from 0 to 100%. Past 100% those rigs run on in a straight line: the bones end up
//! about 7 cm too low and too far in, and the cloth becomes a cone. Here each of these bones gets the place, turn
//! and size that lay the cloth over the skin, from the same sliders that shape the skin.
//!
//! Up to 100% nothing changes. From 100% to 130% the game's pose blends into this one.
//!
//! While a jacket is worn over a top, `layers` has the numbers: both hang on the same bones, and the top must stay
//! behind the jacket.

use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};

use body_core::{BodyPreset, GarmentRefitConfig};

use crate::bones::joaat32;

mod layers;

/// Breast slider past 100% over which the fit takes over from the game's rig.
const RAMP: f32 = 0.30;
/// Smallest size a clothing bone gets.
const MIN_SCALE: f32 = 0.30;

/// Place, turn (quaternion x y z w) and size of a clothing bone in the space of its spine bone
/// (x up the spine, y forward, z to her left).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BonePose {
    pub place: [f32; 3],
    pub turn: [f32; 4],
    pub size: [f32; 3],
}

/// Place in metres, size and turn (rotation vector in radians) that 100% of a slider adds.
pub type Step = ([f32; 3], [f32; 3], [f32; 3]);

struct ChestBone<const N: usize> {
    tag: u32,
    /// The same bone on her right, 0 for a bone on the middle line.
    mirror: u32,
    rest: ([f32; 3], [f32; 4]),
    /// In the order of `STEPS`.
    per: [Step; N],
}

/// What two layers over the chest add to the game's pose of a bone beside the chest. Steps as in `layers::CHEST`.
struct Nudge {
    tag: u32,
    mirror: u32,
    per: [Step; LAYER_STEPS],
}

/// `STEPS` and one that always counts in full.
const LAYER_STEPS: usize = STEPS.len() + 1;

/// Slider and the side of zero it counts for.
const STEPS: [(&str, f32); 7] = [
    ("gcbreasts", 1.0),
    ("gcbreastheight", 1.0),
    ("gcbreastheight", -1.0),
    ("gcplasticbreasts", 1.0),
    ("gcweightchest", 1.0),
    ("gcbreastspacing", 1.0),
    ("gcbreastspacing", -1.0),
];

/// Sliders that grow the breasts. The fit starts when one of them is past 100%.
pub const GROWTH: [&str; 3] = ["gcbreasts", "gcplasticbreasts", "gcweightchest"];

/// Fitted offline to the game's own files: 338 women's garments that hang on these bones, laid over Lucia's skin at
/// 14 slider mixes, with 3 mm of room and more weight on places where the skin would show through. The skin is the one
/// that `skin_room` leaves under clothes, and the cloth fills up to 24 mm more around the foremost point than at it:
/// that makes the front round instead of pointed.
///
/// Up to 100% the game keeps the cloth of a shirt straight from breast to breast. The `GM_U01_*` bones do the same here:
/// they are fitted to the line over the gap, not to the skin in it. Bras and swimwear hang on the other bones and on the
/// body's own, and follow the skin as they do in the game.
const CHEST: [ChestBone<{ STEPS.len() }>; 19] = [
    ChestBone {
        tag: joaat32("GM_U01_C_Spine3_CF"),
        mirror: 0,
        rest: ([-0.04592, 0.12936, 0.00000], [-0.00001, 0.00000, 0.16354, 0.98654]),
        per: [
            ([0.0033, 0.0023, 0.0000], [-0.078, -0.418, -0.032], [0.000, 0.000, 0.246]),
            ([-0.0022, 0.0020, 0.0000], [0.082, -0.242, -0.069], [0.000, 0.000, -0.034]),
            ([0.0010, 0.0076, 0.0000], [-0.113, 0.033, 0.032], [0.000, 0.000, 0.164]),
            ([0.0130, 0.0085, 0.0000], [0.029, -0.397, 0.010], [0.000, 0.000, 0.591]),
            ([0.0060, 0.0126, 0.0000], [-0.106, -0.138, 0.127], [0.000, 0.000, 0.434]),
            ([0.0003, 0.0010, 0.0000], [-0.024, -0.034, -0.160], [0.000, 0.000, 0.042]),
            ([0.0000, 0.0040, 0.0000], [-0.106, 0.131, 0.037], [0.000, 0.000, 0.080]),
        ],
    },
    ChestBone {
        tag: joaat32("GM_U01_C_Spine3_LF"),
        mirror: joaat32("GM_U01_C_Spine3_RF"),
        rest: ([-0.04302, 0.10867, 0.08821], [0.33101, -0.04453, 0.12567, 0.93416]),
        per: [
            ([0.0029, -0.0022, 0.0004], [-0.022, -0.073, -0.001], [0.021, 0.025, -0.030]),
            ([-0.0007, 0.0025, 0.0028], [0.042, -0.085, -0.030], [0.004, -0.016, -0.017]),
            ([0.0071, 0.0096, 0.0062], [0.006, 0.053, 0.095], [0.015, -0.027, 0.063]),
            ([0.0069, -0.0020, -0.0004], [0.028, -0.035, 0.023], [0.042, -0.019, 0.055]),
            ([0.0021, 0.0047, -0.0051], [-0.129, 0.039, -0.007], [0.054, -0.031, 0.125]),
            ([-0.0005, 0.0010, 0.0000], [-0.008, -0.018, -0.011], [-0.018, 0.043, -0.002]),
            ([-0.0016, 0.0032, -0.0019], [-0.024, 0.011, 0.007], [0.041, 0.013, 0.054]),
        ],
    },
    ChestBone {
        tag: joaat32("GM_U01_C_Spine3_L"),
        mirror: joaat32("GM_U01_C_Spine3_R"),
        rest: ([0.01012, 0.01341, 0.13374], [0.74892, -0.06927, 0.06070, 0.65623]),
        per: [
            ([0.0013, 0.0021, 0.0028], [-0.050, -0.153, 0.016], [0.039, -0.017, 0.004]),
            ([-0.0054, -0.0038, -0.0005], [-0.141, -0.002, 0.121], [0.005, 0.017, -0.059]),
            ([0.0067, -0.0029, -0.0018], [0.094, 0.007, -0.083], [-0.006, 0.006, -0.005]),
            ([0.0066, -0.0007, 0.0005], [0.125, -0.121, -0.036], [0.044, 0.024, -0.055]),
            ([0.0075, 0.0036, 0.0040], [0.110, -0.194, -0.143], [0.052, 0.005, 0.016]),
            ([-0.0003, -0.0010, 0.0018], [-0.013, 0.009, 0.010], [-0.011, -0.016, -0.008]),
            ([0.0040, 0.0028, 0.0046], [0.068, -0.043, -0.094], [0.005, -0.039, -0.004]),
        ],
    },
    ChestBone {
        tag: joaat32("GM_U01_C_Spine4_CF"),
        mirror: 0,
        rest: ([0.02317, 0.14630, 0.00000], [-0.00001, 0.00000, -0.02701, 0.99964]),
        per: [
            ([-0.0125, 0.0492, 0.0000], [0.216, -0.153, 0.087], [0.000, 0.000, -0.453]),
            ([-0.0028, 0.0283, 0.0000], [0.071, -0.040, -0.057], [0.000, 0.000, 0.100]),
            ([0.0002, -0.0053, 0.0000], [0.001, 0.162, -0.081], [0.000, 0.000, -0.334]),
            ([-0.0078, 0.0725, 0.0000], [0.049, -0.356, 0.058], [0.000, 0.000, -0.666]),
            ([0.0017, 0.0328, 0.0000], [-0.063, -0.423, 0.226], [0.000, 0.000, -0.310]),
            ([-0.0091, -0.0001, 0.0000], [0.025, 0.100, -0.105], [0.000, 0.000, 0.000]),
            ([-0.0038, -0.0195, 0.0000], [-0.118, -0.055, -0.172], [0.000, 0.000, 0.025]),
        ],
    },
    ChestBone {
        tag: joaat32("GM_U01_C_Spine4_LF"),
        mirror: joaat32("GM_U01_C_Spine4_RF"),
        rest: ([0.02710, 0.16495, 0.08670], [0.08494, 0.01308, -0.15158, 0.98470]),
        per: [
            ([-0.0070, 0.0347, 0.0046], [0.280, 0.370, 0.223], [-0.012, 0.044, 0.039]),
            ([0.0244, 0.0151, -0.0013], [0.077, 0.176, 0.091], [0.004, -0.033, 0.071]),
            ([-0.0427, -0.0065, -0.0039], [0.274, -0.117, 0.018], [0.007, 0.126, -0.056]),
            ([-0.0123, 0.0556, 0.0054], [0.357, 0.451, 0.258], [0.036, 0.100, -0.102]),
            ([-0.0190, 0.0309, 0.0206], [0.391, 0.320, 0.255], [0.073, 0.049, -0.174]),
            ([0.0048, 0.0022, -0.0165], [-0.021, -0.006, 0.016], [0.020, -0.012, -0.002]),
            ([-0.0059, -0.0053, 0.0058], [0.080, 0.135, 0.127], [0.194, 0.164, -0.069]),
        ],
    },
    ChestBone {
        tag: joaat32("GM_U01_C_Spine5_CF"),
        mirror: 0,
        rest: ([0.07733, 0.10977, 0.00000], [0.00000, 0.00000, -0.31973, 0.94751]),
        per: [
            ([0.0017, 0.0061, 0.0000], [0.170, -0.311, -0.071], [0.000, 0.000, 0.025]),
            ([-0.0014, -0.0039, 0.0000], [0.009, -0.052, -0.009], [0.000, 0.000, 0.031]),
            ([0.0030, -0.0033, 0.0000], [-0.021, 0.036, -0.010], [0.000, 0.000, 0.226]),
            ([0.0037, 0.0076, 0.0000], [0.176, -0.435, -0.059], [0.000, 0.000, -0.086]),
            ([0.0109, 0.0060, 0.0000], [0.003, 0.138, -0.022], [0.000, 0.000, 0.001]),
            ([0.0007, -0.0015, 0.0000], [-0.050, -0.007, -0.064], [0.000, 0.000, 0.026]),
            ([0.0063, -0.0020, 0.0000], [-0.256, 0.131, 0.065], [0.000, 0.000, 0.156]),
        ],
    },
    ChestBone {
        tag: joaat32("GM_U01_C_Spine5_LF"),
        mirror: joaat32("GM_U01_C_Spine5_RF"),
        rest: ([0.07875, 0.08557, 0.09360], [0.22520, 0.08771, -0.35215, 0.90420]),
        per: [
            ([-0.0025, 0.0013, -0.0047], [-0.126, -0.122, -0.081], [-0.052, -0.027, 0.004]),
            ([-0.0047, -0.0011, -0.0014], [-0.097, -0.030, -0.016], [0.005, 0.004, -0.083]),
            ([0.0079, -0.0036, 0.0050], [-0.082, 0.052, -0.019], [0.028, 0.012, 0.066]),
            ([-0.0015, -0.0006, -0.0050], [-0.113, -0.152, -0.119], [-0.059, -0.089, 0.042]),
            ([0.0082, 0.0067, 0.0095], [0.024, -0.155, 0.129], [-0.019, 0.029, 0.086]),
            ([-0.0019, -0.0004, -0.0013], [0.021, 0.004, 0.004], [0.004, 0.002, 0.008]),
            ([0.0008, 0.0034, 0.0111], [0.069, -0.009, -0.024], [-0.023, 0.025, 0.061]),
        ],
    },
    ChestBone {
        tag: 0x0808_83DC,
        mirror: 0,
        rest: ([0.06271, 0.14333, 0.00000], [0.06649, 0.99779, -0.00005, 0.00003]),
        per: [
            ([-0.0025, 0.0014, 0.0000], [0.078, 0.096, -0.151], [0.000, 0.000, -0.079]),
            ([0.0023, 0.0036, 0.0000], [-0.030, 0.028, -0.052], [0.000, 0.000, -0.026]),
            ([-0.0076, 0.0030, 0.0000], [0.035, 0.003, 0.006], [0.000, 0.000, -0.018]),
            ([-0.0003, 0.0050, 0.0000], [0.009, 0.023, -0.066], [0.000, 0.000, -0.023]),
            ([0.0016, 0.0169, 0.0000], [0.084, 0.013, 0.008], [0.000, 0.000, -0.009]),
            ([-0.0013, 0.0012, 0.0000], [-0.005, 0.004, -0.023], [0.000, 0.000, 0.000]),
            ([-0.0019, 0.0022, 0.0000], [0.025, 0.004, 0.003], [0.000, 0.000, -0.006]),
        ],
    },
    ChestBone {
        tag: 0xF3B0_FE98,
        mirror: 0xEB83_B360,
        rest: ([0.05026, 0.02066, 0.14973], [0.64145, -0.04138, 0.04931, 0.76446]),
        per: [
            ([-0.0078, 0.0125, 0.0064], [-0.185, -0.322, -0.175], [-0.028, -0.045, 0.050]),
            ([-0.0073, -0.0041, -0.0014], [-0.079, -0.078, 0.023], [-0.025, 0.026, -0.033]),
            ([0.0061, -0.0053, -0.0007], [0.007, -0.006, -0.047], [-0.017, 0.005, 0.009]),
            ([0.0029, -0.0018, -0.0025], [-0.109, -0.148, -0.080], [-0.107, 0.013, 0.016]),
            ([0.0031, 0.0126, 0.0124], [-0.050, -0.027, -0.241], [0.093, -0.138, 0.074]),
            ([-0.0018, -0.0002, 0.0018], [-0.004, -0.013, 0.006], [-0.006, -0.005, -0.006]),
            ([0.0056, 0.0056, 0.0086], [-0.001, -0.014, -0.044], [0.007, -0.007, 0.000]),
        ],
    },
    ChestBone {
        tag: joaat32("GM_BRA_L_Breast01_C"),
        mirror: joaat32("GM_BRA_R_Breast01_C"),
        rest: ([-0.04260, 0.13790, 0.08788], [0.45740, -0.87594, -0.15315, 0.00735]),
        per: [
            ([-0.0202, 0.0131, 0.0079], [-0.012, -0.137, 0.098], [-0.017, -0.126, 0.215]),
            ([0.0122, 0.0014, -0.0004], [0.010, -0.016, 0.010], [-0.013, -0.012, 0.032]),
            ([-0.0219, 0.0130, 0.0094], [-0.014, -0.009, 0.016], [0.001, -0.011, 0.009]),
            ([-0.0230, 0.0236, 0.0083], [0.022, -0.042, 0.047], [-0.022, -0.047, 0.052]),
            ([-0.0313, 0.0257, 0.0135], [-0.002, -0.030, 0.021], [0.009, -0.046, 0.033]),
            ([0.0053, -0.0027, -0.0056], [0.001, -0.001, -0.002], [-0.002, 0.001, 0.005]),
            ([-0.0060, 0.0031, 0.0041], [0.004, -0.009, 0.009], [0.007, -0.006, 0.012]),
        ],
    },
    ChestBone {
        tag: joaat32("GM_BRA_L_Breast02_C"),
        mirror: joaat32("GM_BRA_R_Breast02_C"),
        rest: ([-0.00971, 0.15927, 0.10485], [-0.12607, 0.95955, 0.22756, 0.10765]),
        per: [
            ([-0.0202, 0.0379, 0.0116], [0.203, 0.035, 0.364], [-0.144, 0.039, -0.180]),
            ([0.0206, 0.0107, -0.0013], [0.024, 0.021, 0.059], [-0.034, 0.005, -0.038]),
            ([-0.0321, -0.0007, 0.0003], [0.001, -0.010, 0.015], [-0.002, 0.011, -0.008]),
            ([-0.0195, 0.0606, 0.0129], [0.057, -0.009, 0.161], [-0.033, -0.004, 0.015]),
            ([-0.0253, 0.0411, 0.0288], [0.065, -0.033, 0.094], [0.002, -0.027, 0.017]),
            ([0.0033, 0.0010, -0.0098], [0.001, 0.005, 0.014], [-0.004, 0.006, -0.006]),
            ([-0.0051, 0.0085, 0.0098], [0.016, -0.007, 0.021], [0.007, 0.003, 0.003]),
        ],
    },
    ChestBone {
        tag: joaat32("GM_BRA_L_Breast02_I"),
        mirror: joaat32("GM_BRA_R_Breast02_I"),
        rest: ([-0.01009, 0.15534, 0.02973], [0.12812, -0.96711, 0.21971, 0.00359]),
        per: [
            ([-0.0093, 0.0119, 0.0005], [-0.098, -0.146, -0.258], [-0.276, -0.061, 0.040]),
            ([0.0086, 0.0077, 0.0029], [0.012, -0.021, -0.081], [-0.032, 0.004, 0.005]),
            ([-0.0161, 0.0132, -0.0019], [-0.033, 0.001, 0.006], [-0.017, -0.007, -0.006]),
            ([-0.0010, 0.0119, 0.0000], [-0.024, -0.047, -0.138], [-0.057, -0.013, 0.033]),
            ([-0.0096, 0.0256, 0.0048], [-0.002, -0.013, -0.005], [-0.039, -0.017, 0.040]),
            ([-0.0002, 0.0003, -0.0036], [0.001, -0.003, -0.029], [-0.004, 0.003, 0.001]),
            ([-0.0112, 0.0167, 0.0046], [-0.006, 0.003, -0.001], [-0.011, -0.003, 0.004]),
        ],
    },
    ChestBone {
        tag: joaat32("GM_BRA_L_Breast02_O"),
        mirror: joaat32("GM_BRA_R_Breast02_O"),
        rest: ([-0.00067, 0.08806, 0.13693], [0.19952, -0.68102, -0.70447, 0.01118]),
        per: [
            ([-0.0050, 0.0025, 0.0131], [0.056, -0.010, 0.061], [0.077, 0.068, 0.021]),
            ([0.0103, 0.0038, 0.0001], [-0.002, 0.000, 0.011], [0.011, 0.013, -0.013]),
            ([-0.0113, 0.0009, 0.0053], [0.005, -0.003, 0.011], [0.010, 0.010, 0.008]),
            ([-0.0111, 0.0070, 0.0192], [0.014, -0.014, 0.061], [0.038, 0.037, 0.005]),
            ([-0.0208, 0.0017, 0.0194], [0.026, -0.009, 0.033], [0.021, 0.002, 0.017]),
            ([0.0031, 0.0004, -0.0041], [-0.002, 0.001, -0.002], [-0.001, 0.000, -0.002]),
            ([-0.0018, -0.0068, 0.0021], [0.007, -0.002, 0.002], [0.003, 0.004, 0.004]),
        ],
    },
    ChestBone {
        tag: joaat32("GM_BRA_L_Breast03_C"),
        mirror: joaat32("GM_BRA_R_Breast03_C"),
        rest: ([0.03125, 0.16026, 0.10009], [-0.18327, -0.96266, -0.17582, 0.09370]),
        per: [
            ([0.0042, 0.0399, 0.0042], [0.280, -0.044, 0.169], [-0.194, 0.105, -0.086]),
            ([0.0358, 0.0250, -0.0017], [0.067, -0.011, 0.053], [-0.041, 0.008, 0.029]),
            ([-0.0356, -0.0077, 0.0002], [-0.002, 0.002, -0.003], [-0.009, 0.011, -0.022]),
            ([-0.0050, 0.0540, 0.0075], [0.107, -0.012, 0.073], [-0.036, 0.032, -0.052]),
            ([-0.0137, 0.0275, 0.0223], [0.059, -0.015, 0.005], [-0.003, 0.016, -0.068]),
            ([0.0035, 0.0027, -0.0140], [0.007, -0.001, 0.009], [-0.002, 0.008, 0.005]),
            ([-0.0080, -0.0085, 0.0060], [0.012, 0.000, 0.008], [0.000, 0.010, -0.023]),
        ],
    },
    ChestBone {
        tag: joaat32("GM_BRA_L_Breast03_I"),
        mirror: joaat32("GM_BRA_R_Breast03_I"),
        rest: ([0.02156, 0.16743, 0.05255], [0.04771, 0.93550, -0.09273, 0.33758]),
        per: [
            ([-0.0060, 0.0151, -0.0116], [-0.046, -0.038, 0.143], [-0.188, 0.072, -0.021]),
            ([0.0164, 0.0103, -0.0063], [0.018, -0.008, 0.016], [-0.019, 0.034, 0.007]),
            ([-0.0200, 0.0089, 0.0014], [-0.023, -0.003, 0.006], [-0.002, -0.013, -0.016]),
            ([-0.0008, 0.0138, -0.0129], [-0.040, -0.010, 0.041], [-0.074, 0.014, 0.010]),
            ([-0.0073, 0.0205, 0.0066], [-0.004, 0.002, 0.041], [-0.052, 0.003, 0.023]),
            ([-0.0004, 0.0008, -0.0118], [0.000, -0.001, 0.003], [-0.002, 0.007, 0.001]),
            ([-0.0126, 0.0128, 0.0049], [-0.001, 0.000, 0.010], [-0.005, 0.005, -0.010]),
        ],
    },
    ChestBone {
        tag: joaat32("GM_BRA_L_Breast03_O"),
        mirror: joaat32("GM_BRA_R_Breast03_O"),
        rest: ([0.03353, 0.12830, 0.13317], [0.14368, -0.72896, -0.52081, 0.42040]),
        per: [
            ([-0.0043, 0.0161, 0.0216], [0.188, 0.077, 0.225], [0.220, 0.123, -0.099]),
            ([0.0150, 0.0080, 0.0060], [0.056, 0.009, 0.020], [0.051, 0.003, -0.032]),
            ([-0.0143, -0.0038, -0.0016], [-0.005, 0.008, 0.022], [0.006, 0.020, -0.001]),
            ([-0.0049, 0.0181, 0.0118], [0.055, -0.002, 0.099], [0.059, 0.032, -0.026]),
            ([-0.0129, 0.0017, 0.0211], [0.026, -0.006, 0.088], [0.011, 0.021, -0.002]),
            ([0.0020, 0.0005, -0.0057], [0.008, 0.004, -0.001], [0.006, 0.002, -0.005]),
            ([-0.0013, -0.0129, -0.0013], [-0.001, 0.003, 0.020], [0.004, 0.008, -0.003]),
        ],
    },
    ChestBone {
        tag: joaat32("GM_BRA_L_Breast04_C"),
        mirror: joaat32("GM_BRA_R_Breast04_C"),
        rest: ([0.07714, 0.13384, 0.09870], [0.23227, 0.95399, 0.18513, 0.04102]),
        per: [
            ([0.0076, 0.0156, -0.0138], [0.092, 0.062, 0.145], [-0.051, 0.027, -0.205]),
            ([0.0267, 0.0218, 0.0021], [-0.010, 0.016, 0.038], [-0.004, 0.006, -0.068]),
            ([-0.0152, -0.0148, -0.0055], [0.025, 0.002, -0.008], [-0.003, 0.002, 0.005]),
            ([0.0104, 0.0113, -0.0130], [0.006, 0.003, 0.053], [-0.025, -0.010, -0.035]),
            ([0.0008, -0.0061, 0.0107], [0.030, -0.005, 0.055], [-0.005, -0.007, 0.007]),
            ([0.0007, 0.0029, -0.0097], [0.000, 0.003, 0.007], [-0.002, -0.001, -0.009]),
            ([-0.0045, -0.0120, 0.0003], [0.006, 0.001, 0.006], [-0.001, 0.000, 0.006]),
        ],
    },
    ChestBone {
        tag: joaat32("GM_BRA_L_Breast04_I"),
        mirror: joaat32("GM_BRA_R_Breast04_I"),
        rest: ([0.07493, 0.14752, 0.05071], [-0.19833, -0.97981, -0.02166, 0.01289]),
        per: [
            ([0.0000, 0.0126, -0.0049], [0.067, -0.014, 0.024], [-0.068, 0.032, -0.032]),
            ([0.0129, 0.0139, -0.0035], [0.004, -0.002, 0.004], [-0.015, 0.010, -0.017]),
            ([-0.0077, -0.0063, 0.0017], [0.010, -0.001, 0.000], [0.000, 0.001, 0.003]),
            ([0.0050, 0.0076, -0.0133], [0.003, -0.005, -0.010], [-0.012, 0.000, -0.004]),
            ([-0.0020, 0.0116, -0.0013], [0.017, -0.003, 0.010], [-0.001, -0.001, -0.001]),
            ([-0.0002, 0.0017, -0.0048], [0.002, 0.000, -0.002], [-0.003, -0.001, -0.002]),
            ([-0.0036, -0.0014, 0.0002], [0.005, -0.001, 0.001], [-0.001, -0.001, 0.001]),
        ],
    },
    ChestBone {
        tag: joaat32("GM_BRA_L_Strap01_C"),
        mirror: joaat32("GM_BRA_R_Strap01_C"),
        rest: ([0.14251, 0.10573, 0.09360], [-0.23050, -0.95599, -0.18152, 0.00343]),
        per: [
            ([0.0026, 0.0037, 0.0001], [0.016, 0.021, -0.001], [-0.025, 0.013, 0.003]),
            ([0.0005, -0.0029, -0.0015], [-0.015, 0.004, 0.002], [-0.003, -0.002, -0.010]),
            ([0.0025, -0.0031, -0.0005], [0.001, 0.002, -0.006], [-0.003, -0.001, 0.015]),
            ([0.0019, 0.0081, -0.0009], [0.007, -0.002, 0.012], [-0.014, -0.008, -0.026]),
            ([0.0066, 0.0068, 0.0119], [-0.003, -0.004, 0.030], [0.011, 0.026, -0.016]),
            ([-0.0013, -0.0005, -0.0044], [0.001, 0.001, 0.001], [-0.004, -0.007, 0.000]),
            ([0.0006, -0.0010, 0.0031], [0.000, 0.000, 0.001], [0.001, 0.005, 0.005]),
        ],
    },
];

/// Number of clothing bones the fit places.
pub const BONES: usize = 34;
/// Number of bones beside the chest that move under two layers.
pub const AROUND: usize = 15;

fn mirrored(p: BonePose) -> BonePose {
    let ([x, y, z], [a, b, c, w]) = (p.place, p.turn);
    BonePose { place: [x, y, -z], turn: [-a, -b, c, w], size: p.size }
}

fn turned(by: [f32; 3], q: [f32; 4]) -> [f32; 4] {
    let angle = by.iter().map(|v| v * v).sum::<f32>().sqrt();
    if angle < 1e-6 {
        return q;
    }
    let (s, w) = (angle * 0.5).sin_cos();
    let [x, y, z] = by.map(|v| v / angle * s);
    let [bx, by, bz, bw] = q;
    [
        w * bx + x * bw + y * bz - z * by,
        w * by - x * bz + y * bw + z * bx,
        w * bz + x * by - y * bx + z * bw,
        w * bw - x * bx - y * by - z * bz,
    ]
}

/// The game's shape rig has moved this bone: the pose at hand is the finished one, the one the fit replaces.
/// If no bone has moved, the rig comes later (or no worn piece uses these bones), and the fit would come twice.
pub fn moved_by_the_game(tag: u32, place: [f32; 3], size: [f32; 3]) -> bool {
    let Some((b, side)) = CHEST.iter().find_map(|b| match tag {
        t if t == b.tag => Some((b, 1.0)),
        t if t == b.mirror => Some((b, -1.0)),
        _ => None,
    }) else {
        return false;
    };
    if place.iter().map(|v| v * v).sum::<f32>() < 0.015 * 0.015 {
        return false; // holds no place yet
    }
    let ([x, y, z], _) = b.rest;
    let off = [place[0] - x, place[1] - y, place[2] - z * side];
    off.iter().any(|v| v.abs() > 0.001) || size.iter().any(|v| (v - 1.0).abs() > 0.01)
}

/// How much of the fit counts for this body: 0 = the game's own pose, 1 = only the fit.
pub fn share(is_male: bool, preset: &BodyPreset, refit: &GarmentRefitConfig) -> f32 {
    if is_male || !preset.uncapped || !refit.enabled || !refit.chest_shape {
        return 0.0;
    }
    let past = GROWTH.iter().map(|id| preset.get_morph(id) - 1.0).fold(0.0, f32::max);
    (past / RAMP).clamp(0.0, 1.0)
}

/// Moves of one bone for these amounts of the steps: place, size and turn (rotation vector).
fn moves(per: &[Step], amount: &[f32]) -> Step {
    let mut out = ([0.0f32; 3], [0.0f32; 3], [0.0f32; 3]);
    for (a, (place, size, turn)) in amount.iter().zip(per) {
        for i in 0..3 {
            out.0[i] += a * place[i];
            out.1[i] += a * size[i];
            out.2[i] += a * turn[i];
        }
    }
    out
}

fn amounts(preset: &BodyPreset) -> [f32; LAYER_STEPS] {
    let mut out = [1.0; LAYER_STEPS];
    for (o, (id, side)) in out.iter_mut().zip(STEPS) {
        *o = (preset.get_morph(id) * side).clamp(0.0, 3.0);
    }
    out
}

fn fitted<const N: usize>(bones: &[ChestBone<N>], amount: &[f32]) -> [(u32, BonePose); BONES] {
    let mut out = [(0, BonePose { place: [0.0; 3], turn: [0.0, 0.0, 0.0, 1.0], size: [1.0; 3] }); BONES];
    let mut n = 0;
    for b in bones {
        let (place, size, turn) = moves(&b.per, amount);
        let pose = BonePose {
            place: std::array::from_fn(|i| b.rest.0[i] + place[i]),
            turn: turned(turn, b.rest.1),
            size: size.map(|v| (1.0 + v).max(MIN_SCALE)),
        };
        out[n] = (b.tag, pose);
        n += 1;
        if b.mirror != 0 {
            out[n] = (b.mirror, mirrored(pose));
            n += 1;
        }
    }
    out
}

/// Tag and pose of every clothing bone over the chest for this body. `layered`: a jacket over a top.
pub fn poses(preset: &BodyPreset, layered: bool) -> [(u32, BonePose); BONES] {
    let amount = amounts(preset);
    if layered { fitted(&layers::CHEST, &amount) } else { fitted(&CHEST, &amount) }
}

/// Tag and move of the bones beside the chest while a jacket is worn over a top. `nudged` puts it on the game's pose.
pub fn around(preset: &BodyPreset, share: f32) -> [(u32, Step); AROUND] {
    let amount = amounts(preset).map(|v| v * share);
    let mut out = [(0, ([0.0; 3], [0.0; 3], [0.0; 3])); AROUND];
    let mut n = 0;
    for b in &layers::AROUND {
        let (place, size, [x, y, z]) = moves(&b.per, &amount);
        out[n] = (b.tag, (place, size, [x, y, z]));
        n += 1;
        if b.mirror != 0 {
            out[n] = (b.mirror, ([place[0], place[1], -place[2]], size, [-x, -y, z]));
            n += 1;
        }
    }
    out
}

pub fn nudged(game: BonePose, (place, size, turn): Step) -> BonePose {
    BonePose {
        place: std::array::from_fn(|i| game.place[i] + place[i]),
        turn: turned(turn, game.turn),
        size: std::array::from_fn(|i| game.size[i] * (1.0 + size[i]).max(MIN_SCALE)),
    }
}

/// From the game's pose of a bone to the fitted one.
pub fn blend(game: BonePose, fit: BonePose, share: f32) -> BonePose {
    let mix = |a: f32, b: f32| a + (b - a) * share;
    let same_side = game.turn.iter().zip(&fit.turn).map(|(a, b)| a * b).sum::<f32>() >= 0.0;
    let sign = if same_side { 1.0 } else { -1.0 };
    let turn: [f32; 4] = std::array::from_fn(|i| mix(game.turn[i] * sign, fit.turn[i]));
    let len = turn.iter().map(|v| v * v).sum::<f32>().sqrt().max(1e-6);
    BonePose {
        place: std::array::from_fn(|i| mix(game.place[i], fit.place[i])),
        turn: turn.map(|v| v / len),
        size: std::array::from_fn(|i| mix(game.size[i], fit.size[i])),
    }
}

// One line in the log per body, with what the game's own rig had made of a bone: the only way to see from outside
// whether the pose here is what the offline check assumed.
const WATCHED: u32 = joaat32("GM_U01_C_Spine4_LF");
static WANT_SAMPLE: AtomicBool = AtomicBool::new(false);
/// The game's pose and ours, or `None` for ours when the fit stayed away.
static SAMPLE: Mutex<Option<(BonePose, Option<BonePose>)>> = Mutex::new(None);
static LOGGED: Mutex<Option<([i32; STEPS.len()], bool)>> = Mutex::new(None);

/// Pose hook: keeps one sample when `log_once` asked for it.
pub fn sample(tag: u32, game: BonePose, placed: Option<BonePose>) {
    if tag == WATCHED && WANT_SAMPLE.load(Ordering::Relaxed) && let Ok(mut s) = SAMPLE.try_lock() {
        *s = Some((game, placed));
        WANT_SAMPLE.store(false, Ordering::Relaxed);
    }
}

/// Script thread: logs the sample for this body, once for each new mix of sliders and change of layers.
pub fn log_once(preset: &BodyPreset, share: f32, layered: bool) {
    let sliders = STEPS.map(|(id, side)| (preset.get_morph(id) * side * 100.0) as i32);
    let key = (sliders, layered);
    let Ok(mut logged) = LOGGED.lock() else { return };
    if *logged == Some(key) {
        return;
    }
    let Some((game, placed)) = SAMPLE.lock().ok().and_then(|mut s| s.take()) else {
        WANT_SAMPLE.store(true, Ordering::Relaxed);
        return;
    };
    *logged = Some(key);
    match placed {
        Some(p) => tracing::info!("vi_body [chest fit]: share={share:.2} jacket over top={layered} sliders%={sliders:?} left front bone: game {game:?} -> placed {p:?}"),
        None => tracing::info!("vi_body [chest fit]: left alone, the game has not moved the clothing bones here: {game:?} sliders%={sliders:?}"),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn body(sliders: &[(&str, f32)]) -> BodyPreset {
        let mut p = BodyPreset::stock("x", body_core::BodyGender::Female);
        p.uncapped = true;
        for (id, v) in sliders {
            p.set_morph(id, *v);
        }
        p
    }

    #[test]
    fn starts_only_past_100_percent() {
        let on = GarmentRefitConfig::default();
        assert!(on.enabled && on.chest_shape);
        let at = |v: f32| share(false, &body(&[("gcbreasts", v), ("gcbreastheight", 0.9)]), &on);
        assert_eq!((at(0.4), at(1.0), at(1.4), at(2.2)), (0.0, 0.0, 1.0, 1.0));
        assert!((at(1.15) - 0.5).abs() < 1e-3);
        assert_eq!(share(false, &body(&[("gcweightchest", 1.4)]), &on), 1.0);
        assert_eq!(share(false, &body(&[("gcbreastheight", 1.6)]), &on), 0.0);
        let big = body(&[("gcbreasts", 2.2)]);
        assert_eq!(share(true, &big, &on), 0.0, "never for him");
        assert_eq!(share(false, &big, &GarmentRefitConfig { enabled: false, ..on }), 0.0);
        assert_eq!(share(false, &big, &GarmentRefitConfig { chest_shape: false, ..on }), 0.0);
        let capped = BodyPreset { uncapped: false, ..big };
        assert_eq!(share(false, &capped, &on), 0.0);
        let old: GarmentRefitConfig = serde_json::from_str(r#"{"schema_version":1,"enabled":true}"#).unwrap();
        assert!(old.chest_shape, "a file from before this switch has it on");
    }

    #[test]
    fn every_bone_once_and_the_same_left_and_right() {
        let all = poses(&body(&[("gcbreasts", 2.2), ("gcbreastheight", 0.9), ("gcbreastspacing", -0.4)]), false);
        let mut tags: Vec<u32> = all.iter().map(|b| b.0).collect();
        tags.sort_unstable();
        tags.dedup();
        assert_eq!(tags.len(), BONES);
        assert!(!tags.contains(&0));
        let find = |name: &str| all.iter().find(|b| b.0 == joaat32(name)).unwrap().1;
        for (l, r) in [("GM_U01_C_Spine4_LF", "GM_U01_C_Spine4_RF"), ("GM_BRA_L_Breast02_C", "GM_BRA_R_Breast02_C")] {
            assert_eq!(mirrored(find(l)), find(r));
        }
        for (_, p) in all {
            let len = p.turn.iter().map(|v| v * v).sum::<f32>();
            assert!((len - 1.0).abs() < 1e-3, "{p:?}");
            assert!(p.place.iter().all(|v| v.abs() < 0.35) && p.size.iter().all(|v| (MIN_SCALE..3.0).contains(v)), "{p:?}");
        }
    }

    #[test]
    fn two_layers_have_their_own_shape_on_the_same_bones() {
        let big = body(&[("gcbreasts", 2.2), ("gcbreastheight", 0.9)]);
        let (one, two) = (poses(&big, false), poses(&big, true));
        assert!(one.iter().zip(&two).all(|(a, b)| a.0 == b.0), "same bones, same order");
        let find = |name: &str| two.iter().find(|b| b.0 == joaat32(name)).unwrap().1;
        assert_eq!(mirrored(find("GM_U01_C_Spine4_LF")), find("GM_U01_C_Spine4_RF"));
        let near = |a: &[f32], b: &[f32], by: f32| a.iter().zip(b).all(|(a, b)| (a - b).abs() < by);
        // Numbers of the offline check.
        for (name, place, turn, size) in [
            ("GM_U01_C_Spine4_LF", [0.0304, 0.2225, 0.0866], [-0.0242, 0.0767, -0.2175, 0.9727], [1.2581, 1.9940, 1.2271]),
            ("GM_U01_C_Spine3_CF", [-0.0346, 0.1334, 0.0000], [0.0000, 0.0000, 0.2742, 0.9617], [0.8469, 1.4783, 0.8237]),
        ] {
            let p = find(name);
            assert!(near(&p.place, &place, 3e-4) && near(&p.turn, &turn, 4e-3) && near(&p.size, &size, 4e-3), "{name} {p:?}");
        }
        let moved = around(&big, 1.0);
        let mut tags: Vec<u32> = moved.iter().map(|b| b.0).chain(two.iter().map(|b| b.0)).collect();
        tags.sort_unstable();
        tags.dedup();
        assert_eq!(tags.len(), AROUND + BONES);
        let (_, (place, size, turn)) = moved.iter().find(|b| b.0 == 0xA634_E6A0).unwrap();
        assert!(near(place, &[0.0140, 0.0002, 0.0061], 3e-4) && near(size, &[-0.0265, 0.0009, -0.2447], 4e-3), "{place:?} {size:?}");
        assert!(near(turn, &[0.0078, -0.1643, 0.0214], 4e-3), "{turn:?}");
        // Whatever the sliders say, the bones beside the chest move a little only.
        for (_, (place, size, turn)) in around(&body(&[("gcbreasts", 3.0), ("gcbreastheight", 1.5), ("gcweightchest", 1.5)]), 1.0) {
            assert!(place.iter().all(|v| v.abs() < 0.06) && size.iter().chain(&turn).all(|v| v.abs() < 0.7), "{place:?} {size:?} {turn:?}");
        }
    }

    #[test]
    fn a_nudge_comes_on_top_of_the_games_pose() {
        let game = BonePose { place: [0.1, 0.2, 0.3], turn: [0.0, 0.0, 0.0, 1.0], size: [1.0, 2.0, 1.0] };
        assert_eq!(nudged(game, ([0.0; 3], [0.0; 3], [0.0; 3])), game);
        let p = nudged(game, ([0.01, 0.0, -0.01], [0.0, 0.1, -0.9], [0.0, 0.0, std::f32::consts::FRAC_PI_2]));
        let near = |a: &[f32], b: &[f32]| a.iter().zip(b).all(|(a, b)| (a - b).abs() < 1e-5);
        let q = std::f32::consts::FRAC_1_SQRT_2;
        assert!(near(&p.place, &[0.11, 0.2, 0.29]) && near(&p.size, &[1.0, 2.2, MIN_SCALE]) && near(&p.turn, &[0.0, 0.0, q, q]), "{p:?}");
    }

    #[test]
    fn knows_a_bone_the_game_has_moved() {
        for (tag, p) in poses(&body(&[]), false) {
            assert!(!moved_by_the_game(tag, p.place, p.size));
            assert!(moved_by_the_game(tag, [p.place[0], p.place[1] + 0.004, p.place[2]], p.size));
            assert!(moved_by_the_game(tag, p.place, [1.0, 1.0, 1.2]));
            assert!(!moved_by_the_game(tag, [0.0; 3], [0.0; 3]));
        }
        assert!(!moved_by_the_game(1, [1.0; 3], [2.0; 3]));
    }

    #[test]
    fn same_numbers_as_the_offline_check() {
        let all = poses(&body(&[("gcbreasts", 2.2), ("gcbreastheight", 0.9)]), false);
        for (name, place, turn, size) in [
            ("GM_U01_C_Spine4_LF", [0.0337, 0.2549, 0.0955], [0.0681, 0.0502, -0.0807, 0.9931], [1.6856, 1.9732, 1.5732]),
            ("GM_U01_C_Spine4_RF", [0.0337, 0.2549, -0.0955], [-0.0681, -0.0502, -0.0807, 0.9931], [1.6856, 1.9732, 1.5732]),
            ("GM_U01_C_Spine3_CF", [-0.0407, 0.1363, 0.0000], [0.0000, 0.0000, 0.4072, 0.9133], [0.9011, MIN_SCALE, 0.8668]),
            // Between the breasts: as far forward as the bones on them, so that the cloth spans the gap.
            ("GM_U01_C_Spine4_CF", [-0.0069, 0.2799, 0.0000], [0.0000, 0.0000, -0.4621, 0.8868], [1.5397, 0.6273, 1.1410]),
        ] {
            let p = all.iter().find(|b| b.0 == joaat32(name)).unwrap().1;
            let near = |a: &[f32], b: &[f32], by: f32| a.iter().zip(b).all(|(a, b)| (a - b).abs() < by);
            assert!(near(&p.place, &place, 3e-4) && near(&p.turn, &turn, 4e-3) && near(&p.size, &size, 4e-3), "{name} {p:?}");
        }
    }

    #[test]
    fn a_stock_body_rests_and_the_blend_goes_from_one_to_the_other() {
        let (_, rest) = poses(&body(&[]), false)[1];
        assert_eq!((rest.place, rest.size), (CHEST[1].rest.0, [1.0; 3]));
        let (_, fit) = poses(&body(&[("gcbreasts", 2.0)]), false)[1];
        let close = |a: BonePose, b: BonePose| {
            let d = |x: &[f32], y: &[f32]| x.iter().zip(y).all(|(a, b)| (a - b).abs() < 1e-3);
            assert!(d(&a.place, &b.place) && d(&a.turn, &b.turn) && d(&a.size, &b.size), "{a:?} {b:?}");
        };
        close(blend(rest, fit, 0.0), rest);
        close(blend(rest, fit, 1.0), fit);
        let other_sign = BonePose { turn: rest.turn.map(|v| -v), ..rest };
        close(blend(other_sign, fit, 0.4), blend(rest, fit, 0.4));
    }
}
